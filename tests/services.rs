//! Acceptance (V5): services for checks. The rules declare the services a project's
//! checks need, from images pinned by digest. Verification starts them beside its sandbox
//! on a network that reaches nothing else, with credentials made for that run, and
//! removes them after. Where the rules allow it, the agent gets its own copies, never
//! verification's. Nothing about services is read from the repository, and a sandbox
//! that can't keep them apart refuses the run.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::process::Command;

use app::actions::rules;
use app::actions::runs::{self, Machine, NewRun};
use app::models::{AgentRun, CheckSpec, Organization, Project, Role, RuleDocument, RunMode, RunStatus, ServiceSpec};
use app::workers::{JobResult, Work, coordinator, runner};
use laravel::model::update;
use laravel::task;
use laravel::testing::prelude::*;
use serde_json::json;
use tollgate_core::rules::DataClass;
use tollgate_core::sandbox::{DockerSandbox, Image, Sandbox, Service, Services, Stop};

use common::spans::Spans;
use common::{IMAGE, Scratch, active_rules, demo_repo, docker_ready, member, org_rules, project, unique_dir};

const POSTGRES: &str = "postgres@sha256:84962f84a57fd2e6333de040999ad81cb6497e10bbf428579955fec06c5db325";
const FIX: &str = "printf 'pub fn add(a: i32, b: i32) -> i32 { a + b }\\n' > src/lib.rs";
const NEEDS_POSTGRES: &str =
    "psql -X \"$DATABASE_URL\" -tAc 'select 41 + 1' | grep -qx 42 && grep -q 'a + b' src/lib.rs";

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn postgres() -> ServiceSpec {
    ServiceSpec {
        name: "postgres".into(),
        image: POSTGRES.into(),
        port: 5432,
        command: Vec::new(),
        env: map(&[
            ("POSTGRES_USER", "app"),
            ("POSTGRES_DB", "app"),
            ("POSTGRES_PASSWORD", "{password}"),
        ]),
        connect: map(&[("DATABASE_URL", "postgres://app:{password}@postgres:5432/app")]),
    }
}

fn check(command: &str) -> Vec<CheckSpec> {
    vec![CheckSpec {
        name: "tests".into(),
        command: vec!["sh".into(), "-c".into(), command.into()],
    }]
}

fn with_services(checks: Vec<CheckSpec>, services: Vec<ServiceSpec>) -> RuleDocument {
    RuleDocument {
        checks,
        services,
        ..org_rules()
    }
}

fn build() -> NewRun {
    NewRun {
        ticket: "Fix add".into(),
        mode: RunMode::Build,
        agent: "command".into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
        security: Vec::new(),
    }
}

/// A project whose checks and agent run in the PostgreSQL image, which has `psql`.
async fn postgres_project(organization: &Organization, scratch: &mut Scratch, agent: &str) -> laravel::Result<Project> {
    let repo = demo_repo(scratch);
    let mut project = project(organization, &repo, &["sh", "-c", agent]).await?;
    update!(project { image: POSTGRES }).await?;
    Ok(project)
}

fn pulled(image: &str) -> bool {
    let present = |args: &[&str]| {
        Command::new("docker")
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    };
    present(&["image", "inspect", image]) || present(&["pull", "--quiet", image])
}

fn ready() -> bool {
    if !docker_ready() {
        return false;
    }
    assert!(pulled(POSTGRES), "Docker can run busybox but can't pull {POSTGRES}");
    true
}

fn docker(args: &[&str]) -> String {
    let output = Command::new("docker").args(args).output().expect("docker");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

async fn submit(project: &Project, organization: &Organization) -> laravel::Result<AgentRun> {
    let engineer = member(organization, Role::Engineer).await?;
    let run = runs::submit(project, &engineer, build()).await?;
    AgentRun::find_or_fail(run.id).await
}

#[laravel::test(app = common::app)]
async fn a_check_that_needs_postgres_passes_with_the_declared_service(_app: Application) -> laravel::Result<()> {
    if !ready() {
        return Ok(());
    }
    let spans = Spans::default();
    let _capture = spans.capture();
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    active_rules(&organization, with_services(check(NEEDS_POSTGRES), vec![postgres()])).await?;
    let project = postgres_project(&organization, &mut scratch, FIX).await?;

    let run = submit(&project, &organization).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    let report = run.report.as_ref().unwrap();
    assert!(report.isolated && report.checks.iter().all(|check| check.passed));
    assert_eq!(report.services.len(), 1);
    assert_eq!(
        (report.services[0].name.as_str(), report.services[0].image.as_str()),
        ("postgres", POSTGRES)
    );

    // The password made for the run reaches neither the journal, the report nor the logs.
    let events = app::models::RunEvent::query()
        .filter(app::models::RunEvent::agent_run_id.eq(run.id))
        .get()
        .await?;
    let kept = format!(
        "{}\n{}\n{}",
        events
            .iter()
            .map(|event| event.payload.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        serde_json::to_string(report).unwrap(),
        spans.text()
    );
    for (at, _) in kept.match_indices("postgres://app:") {
        assert!(
            kept[at..].starts_with("postgres://app:{password}@"),
            "a password was kept"
        );
    }

    // The same check fails where the rules declare no service: it really needs one.
    let other = Organization::factory().create().await?;
    active_rules(&other, with_services(check(NEEDS_POSTGRES), Vec::new())).await?;
    let project = postgres_project(&other, &mut scratch, FIX).await?;
    let run = submit(&project, &other).await?;
    assert_eq!(run.status, RunStatus::Failed);
    assert!(run.report.as_ref().unwrap().services.is_empty());
    Ok(())
}

#[laravel::test(app = common::gateway::docker_app)]
async fn a_service_reaches_neither_the_network_nor_the_gateway(_app: Application) -> laravel::Result<()> {
    if !ready() {
        return Ok(());
    }
    // Where the gateway is, seen from a container that may reach the host. This one does,
    // so the probe below would find it if the service's network let it.
    let gateway_port = laravel::config()
        .section::<app::config::tollgate::Tollgate>()
        .gateway_port
        .to_string();
    let hosts = docker(&[
        "run",
        "--rm",
        "--add-host",
        "host.docker.internal:host-gateway",
        IMAGE,
        "grep",
        "host.docker.internal",
        "/etc/hosts",
    ]);
    let host = hosts.split_whitespace().next().expect("the host's address").to_string();
    let reachable = docker(&[
        "run",
        "--rm",
        IMAGE,
        "sh",
        "-c",
        &format!("nc -z -w 3 {host} {gateway_port} && echo reached"),
    ]);
    assert_eq!(reachable, "reached", "the gateway is reachable from Docker's bridge");

    // A service that, when asked, tries the internet and the gateway from inside itself.
    let try_out = format!(
        "if nc -z -w 3 1.1.1.1 53 || nc -z -w 3 {host} {gateway_port}; then echo reached; else echo isolated; fi"
    );
    let probe = ServiceSpec {
        name: "probe".into(),
        image: IMAGE.into(),
        port: 7000,
        command: vec![
            "nc".into(),
            "-lk".into(),
            "-p".into(),
            "7000".into(),
            "-e".into(),
            "sh".into(),
            "-c".into(),
            try_out,
        ],
        env: BTreeMap::new(),
        connect: BTreeMap::new(),
    };
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let asks = "nc -w 10 probe 7000 </dev/null | grep -qx isolated && grep -q 'a + b' src/lib.rs";
    active_rules(&organization, with_services(check(asks), vec![probe])).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", FIX]).await?;

    let run = submit(&project, &organization).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn credentials_are_made_for_each_run_and_everything_is_removed_after(_app: Application) -> laravel::Result<()> {
    if !ready() {
        return Ok(());
    }
    let service = Service {
        name: "postgres".into(),
        image: Image::pinned(POSTGRES)?,
        port: 5432,
        command: Vec::new(),
        env: postgres().env,
        connect: postgres().connect,
    };
    let services = Services::resolve(&[("org", vec![service])])?;
    let sandbox = DockerSandbox::new().with_helper(Image::pinned(IMAGE)?);

    let first = task::spawn_blocking({
        let (sandbox, services) = (sandbox.clone(), services.clone());
        move || sandbox.start_services(&services)
    })
    .await??;
    let second = task::spawn_blocking({
        let (sandbox, services) = (sandbox.clone(), services.clone());
        move || sandbox.start_services(&services)
    })
    .await??;

    let url =
        |running: &tollgate_core::sandbox::RunningServices| running.secrets()["DATABASE_URL"].expose().to_string();
    assert_ne!(url(&first), url(&second), "each run gets its own password");
    assert!(!url(&first).contains("{password}"));
    assert_ne!(first.network(), second.network());

    // The network is Docker's internal kind, and the service is on it alone.
    let network = first.network().to_string();
    assert_eq!(
        docker(&["network", "inspect", "--format", "{{.Internal}}", &network]),
        "true"
    );
    let containers = docker(&["ps", "--all", "--quiet", "--filter", &format!("network={network}")]);
    assert_eq!(containers.lines().count(), 1, "one service, and no helper left behind");
    let networks = docker(&[
        "inspect",
        "--format",
        "{{range $name, $_ := .NetworkSettings.Networks}}{{$name}} {{end}}",
        containers.trim(),
    ]);
    assert_eq!(networks.trim(), network);

    task::spawn_blocking(move || {
        drop(first);
        drop(second);
    })
    .await?;
    assert!(docker(&["ps", "--all", "--quiet", "--filter", &format!("network={network}")]).is_empty());
    assert!(docker(&["network", "ls", "--quiet", "--filter", &format!("name=^{network}$")]).is_empty());
    assert!(
        docker(&[
            "ps",
            "--all",
            "--quiet",
            "--filter",
            &format!("id={}", containers.trim())
        ])
        .is_empty()
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_agent_gets_its_own_copies_only_where_the_rules_allow(_app: Application) -> laravel::Result<()> {
    if !ready() {
        return Ok(());
    }
    // The agent notes whether it reached a database and a hash of the address it got; the
    // check passes only if its own address differs, so verification's services are never
    // the agent's.
    let agent = format!(
        "if nc -z -w 3 postgres 5432; then r=reached; else r=unreachable; fi; \
         printf '%s %s\\n' \"$r\" \"$(printf %s \"$DATABASE_URL\" | md5sum | cut -d' ' -f1)\" > src/db.txt; {FIX}"
    );
    let differs = format!(
        "{NEEDS_POSTGRES} && [ \"$(cut -d' ' -f2 src/db.txt)\" != \"$(printf %s \"$DATABASE_URL\" | md5sum | cut -d' ' -f1)\" ]"
    );
    let mut scratch = Scratch::new();

    let organization = Organization::factory().create().await?;
    let mut allowed = with_services(check(&differs), vec![postgres()]);
    allowed.agent_services = Some(true);
    active_rules(&organization, allowed).await?;
    let project = postgres_project(&organization, &mut scratch, &agent).await?;
    let run = submit(&project, &organization).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    assert!(run.patch_text().unwrap().contains("+reached "));

    let other = Organization::factory().create().await?;
    active_rules(&other, with_services(check(&differs), vec![postgres()])).await?;
    let project = postgres_project(&other, &mut scratch, &agent).await?;
    let run = submit(&project, &other).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    assert!(
        run.patch_text().unwrap().contains("+unreachable "),
        "no copies unless the rules say so"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_project_cant_take_its_services_from_the_repository(app: Application) -> laravel::Result<()> {
    if !ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    active_rules(&organization, with_services(check(NEEDS_POSTGRES), Vec::new())).await?;
    let repo = demo_repo(&mut scratch);
    fs::create_dir_all(repo.join(".tollgate")).unwrap();
    let declared = json!({ "services": [{ "name": "postgres", "image": POSTGRES, "port": 5432 }] });
    fs::write(repo.join(".tollgate/services.json"), declared.to_string()).unwrap();
    fs::write(
        repo.join("docker-compose.yml"),
        format!("services:\n  postgres:\n    image: {POSTGRES}\n"),
    )
    .unwrap();
    common::git(&repo, &["add", "--all"]);
    common::git(&repo, &["commit", "--quiet", "-m", "services"]);
    let mut project = project(&organization, &repo, &["sh", "-c", FIX]).await?;
    update!(project { image: POSTGRES }).await?;

    let run = submit(&project, &organization).await?;
    assert_eq!(run.status, RunStatus::Failed);
    assert!(run.report.as_ref().unwrap().services.is_empty());

    // Services are rules: proposing them needs a person in the browser, an unpinned image
    // is refused, and so is a variable the sandbox itself reads.
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let set = app::models::RuleSet::query()
        .filter(app::models::RuleSet::organization_id.eq(organization.id))
        .first()
        .await?
        .unwrap();
    let mut unpinned = postgres();
    unpinned.image = "postgres:17-alpine".into();
    assert!(
        rules::propose(
            &set,
            &chief,
            with_services(check(NEEDS_POSTGRES), vec![unpinned]),
            false
        )
        .await
        .is_err()
    );
    let mut reserved = postgres();
    reserved.connect.insert("DOCKER_HOST".into(), "{password}".into());
    assert!(
        rules::propose(
            &set,
            &chief,
            with_services(check(NEEDS_POSTGRES), vec![reserved]),
            false
        )
        .await
        .is_err()
    );
    let valid = rules::propose(
        &set,
        &chief,
        with_services(check(NEEDS_POSTGRES), vec![postgres()]),
        false,
    )
    .await?;
    assert_eq!(
        valid.document.services,
        vec![postgres()],
        "the same services, pinned, are accepted"
    );

    let scopes = vec![app::models::Scope::SubmitRuns, app::models::Scope::ReadRuns];
    let (_, token) = app::actions::tokens::issue(&chief, "ci", scopes, 30).await?;
    let document = serde_json::to_string(&with_services(check(NEEDS_POSTGRES), vec![postgres()])).unwrap();
    let status = app
        .post(format!("/rule-sets/{}/versions", set.id))
        .token(&token)
        .json(json!({ "document": document }))
        .await
        .status()
        .as_u16();
    assert!(matches!(status, 401 | 403), "an API token proposed rules: {status}");
    Ok(())
}

/// A deployment whose sandbox can't keep services apart from the host.
fn local_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

#[laravel::test(app = local_app)]
async fn a_sandbox_that_cant_isolate_services_refuses_the_run(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    active_rules(&organization, with_services(org_rules().checks, vec![postgres()])).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", FIX]).await?;

    let run = submit(&project, &organization).await?;
    assert_eq!(run.status, RunStatus::Failed);
    let failure = run.failure.unwrap_or_default();
    assert!(failure.contains("services"), "{failure}");
    assert!(run.report.is_none(), "no check ran without its services");
    Ok(())
}

/// A deployment that hands agents and checks to workers.
fn workers_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_EXECUTION", "workers")
        .create()
}

#[laravel::test(app = workers_app)]
async fn a_worker_runs_the_checks_with_their_services_and_must_say_so(app: Application) -> laravel::Result<()> {
    if !ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    active_rules(&organization, with_services(check(NEEDS_POSTGRES), vec![postgres()])).await?;
    let project = postgres_project(&organization, &mut scratch, FIX).await?;
    let (_, private) = coordinator::register(
        &organization,
        "build-1",
        app::models::WorkerLocation::Private,
        DataClass::Internal,
    )
    .await?;
    let (_, cloud) = coordinator::register(
        &organization,
        "cloud-1",
        app::models::WorkerLocation::Cloud,
        DataClass::Internal,
    )
    .await?;

    for honest in [true, false] {
        let run = submit(&project, &organization).await?;
        for token in [&private, &cloud] {
            let response = app
                .post("/api/worker/claims")
                .token(token)
                .json(json!({ "sandbox": "docker" }))
                .await;
            assert_eq!(response.status().as_u16(), 200, "a job is waiting");
            let assignment: app::workers::Assignment = serde_json::from_value(response.json()).unwrap();
            if let Work::Checks(job) = &assignment.work {
                assert_eq!(job.services.len(), 1, "the job carries the rules' services");
            }
            let sealed = app
                .get(format!("/api/worker/jobs/{}/seal", assignment.job))
                .token(token)
                .await
                .assert_ok()
                .bytes()
                .to_vec();
            let dir = scratch.keep(unique_dir("worker"));
            let machine = Machine::here(&Stop::new())?;
            let job = assignment.clone();
            let mut result = task::spawn_blocking(move || runner::execute(&job, &sealed, &dir, &machine)).await?;
            if let (false, JobResult::Checks { report }) = (honest, &mut result) {
                report.services.clear();
            }
            let status = app
                .post(format!("/api/worker/jobs/{}/result", assignment.job))
                .token(token)
                .json(serde_json::to_value(&result).unwrap())
                .await
                .status()
                .as_u16();
            assert_eq!(status, 204);
        }
        let run = AgentRun::find_or_fail(run.id).await?;
        if honest {
            assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
            assert_eq!(run.report.as_ref().unwrap().services[0].image, POSTGRES);
        } else {
            assert_eq!(
                run.status,
                RunStatus::Failed,
                "a report without the services counts for nothing"
            );
            assert!(run.report.is_none());
        }
    }
    Ok(())
}
