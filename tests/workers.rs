//! Self-hosted workers run a run's agent and its checks away from the control plane.
//! The control plane hands a job only to a worker allowed to take it, and takes back
//! only what the trust core can check: changes are rebuilt on its own seal and
//! scope-checked there, a report counts only for the run's required checks, reviewers'
//! answers are read by the trust core, and neither the checks nor the reviewers run on
//! the worker that ran the agent.

mod common;

use std::fs;
use std::path::Path;

use app::actions::runs::{self, AgentRan, Machine, NewRun};
use app::models::{
    AgentRun, JobKind, JobStatus, ModelProvider, ModelRoute, Organization, Project, ReviewDocument, ReviewerRun,
    ReviewerSpec, Role, RuleDocument, RunEvent, RunMode, RunStatus, User, Worker, WorkerJob, WorkerLocation,
};
use app::support::artifacts::{StoredCheck, StoredReport};
use app::workers::{Assignment, JobResult, Work, coordinator, finished, runner};
use app::workflows::RunAgent;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client::{self, Request};
use laravel::model::create;
use laravel::process;
use laravel::task;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tollgate_core::bundle::Bundle;
use tollgate_core::hash::{Digest, sha256};
use tollgate_core::patch::Patch;
use tollgate_core::rules::DataClass;
use tollgate_core::sandbox::Stop;

use common::{Scratch, active_rules, demo_repo, docker_ready, member, org_rules, project, unique_dir};

/// A deployment that hands agents and checks to workers.
fn workers_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_EXECUTION", "workers")
        .create()
}

/// The same, set up as a worker that reaches its control plane at `tollgate.test`.
fn worker_machine() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_COORDINATOR_URL", "https://tollgate.test")
        .with_env("TOLLGATE_WORKER_TOKEN", "tgk_from-the-console")
        .with_env("TOLLGATE_WORKER_POLL_SECONDS", "1")
        .create()
}

const FIX: &str = "pub fn add(a: i32, b: i32) -> i32 { a + b }\n";

/// An organization with a project and two workers, one private and one in the cloud,
/// both allowed to see its internal code.
struct Fleet {
    organization: Organization,
    engineer: User,
    project: Project,
    private: String,
    cloud: String,
}

async fn fleet(scratch: &mut Scratch, rules: RuleDocument) -> laravel::Result<Fleet> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let repo = demo_repo(scratch);
    let fix = format!("printf '{}' > src/lib.rs", FIX.trim_end());
    let project = project(&organization, &repo, &["sh", "-c", &fix]).await?;
    active_rules(&organization, rules).await?;
    let (_, private) =
        coordinator::register(&organization, "build-1", WorkerLocation::Private, DataClass::Internal).await?;
    let (_, cloud) =
        coordinator::register(&organization, "cloud-1", WorkerLocation::Cloud, DataClass::Confidential).await?;
    Ok(Fleet {
        organization,
        engineer,
        project,
        private,
        cloud,
    })
}

async fn start(fleet: &Fleet) -> laravel::Result<AgentRun> {
    runs::submit(
        &fleet.project,
        &fleet.engineer,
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
        },
    )
    .await
}

async fn claim(app: &Application, token: &str, sandbox: &str) -> Option<Assignment> {
    let response = app
        .post("/api/worker/claims")
        .token(token)
        .json(json!({ "sandbox": sandbox }))
        .await;
    match response.status().as_u16() {
        204 => None,
        200 => Some(serde_json::from_value(response.json()).expect("an assignment")),
        other => panic!("claiming answered {other}"),
    }
}

async fn seal(app: &Application, token: &str, job: u64) -> Vec<u8> {
    app.get(format!("/api/worker/jobs/{job}/seal"))
        .token(token)
        .await
        .assert_ok()
        .bytes()
        .to_vec()
}

async fn answer(app: &Application, token: &str, job: u64, result: &JobResult) -> u16 {
    app.post(format!("/api/worker/jobs/{job}/result"))
        .token(token)
        .json(serde_json::to_value(result).unwrap())
        .await
        .status()
        .as_u16()
}

/// What a worker would send after its agent left `tree` changed by `change`.
fn changed(seal: &[u8], dir: &Path, change: impl FnOnce(&Path)) -> String {
    fs::create_dir_all(dir).unwrap();
    let tree = dir.join("tree");
    let manifest = Bundle::from_bytes(seal).unwrap().unpack(&tree).unwrap();
    change(&tree);
    let bundle = Bundle::changes(&manifest, &tree).unwrap();
    let _ = fs::remove_dir_all(&tree);
    STANDARD.encode(bundle.to_bytes())
}

fn ran(sandbox: &str) -> AgentRan {
    AgentRan {
        sandbox: sandbox.into(),
        isolated: true,
        command: vec!["sh".into(), "-c".into(), "fix".into()],
        exit: "code:0".into(),
        duration_ms: 40,
        stdout: sha256(b"").to_hex(),
        stderr: sha256(b"").to_hex(),
        truncated: false,
        answer: Some(String::new()),
        failure: None,
    }
}

/// A report for the run's required check, bound to the job's seal and patch, as an
/// honest worker running `sandbox` would send it.
fn report(assignment: &Assignment, sandbox: &str, check: (&str, &[&str])) -> JobResult {
    let Work::Checks(job) = &assignment.work else {
        panic!("not a checks job");
    };
    let tree = Digest::from_hex(&job.patch_tree).unwrap();
    let patch = Patch::new(STANDARD.decode(&job.patch).unwrap(), tree);
    JobResult::Checks {
        report: StoredReport {
            seal: assignment.seal.clone(),
            patch: patch.digest().to_hex(),
            tree: job.patch_tree.clone(),
            image: job.image.clone(),
            sandbox: sandbox.into(),
            isolated: true,
            checks: vec![StoredCheck {
                name: check.0.into(),
                command: check.1.iter().map(|arg| arg.to_string()).collect(),
                exit: "code:0".into(),
                duration_ms: 30,
                stdout: sha256(b"").to_hex(),
                stderr: sha256(b"").to_hex(),
                truncated: false,
                passed: true,
                printed: String::new(),
            }],
            services: Vec::new(),
        },
    }
}

const REQUIRED: (&str, &[&str]) = ("tests", &["sh", "-c", "grep -q 'a + b' src/lib.rs"]);

async fn reloaded(run: &AgentRun) -> laravel::Result<AgentRun> {
    AgentRun::find_or_fail(run.id).await
}

async fn journal(run: &AgentRun) -> laravel::Result<Vec<RunEvent>> {
    RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id))
        .order_by(RunEvent::seq.asc())
        .get()
        .await
}

fn payload(event: &RunEvent) -> Value {
    serde_json::from_str(&event.payload).unwrap()
}

/// Drives a run through its agent job on the private worker, with the honest fix.
async fn past_the_agent(app: &Application, fleet: &Fleet, scratch: &mut Scratch) -> laravel::Result<AgentRun> {
    let run = start(fleet).await?;
    let assignment = claim(app, &fleet.private, "docker").await.expect("the agent job");
    let sealed = seal(app, &fleet.private, assignment.job).await;
    let dir = scratch.keep(unique_dir("worker"));
    let changes = changed(&sealed, &dir, |tree| fs::write(tree.join("src/lib.rs"), FIX).unwrap());
    let sent = JobResult::Agent {
        ran: ran("docker"),
        changes,
    };
    assert_eq!(answer(app, &fleet.private, assignment.job, &sent).await, 204);
    Ok(run)
}

// Acceptance (V2): a private worker runs the agent and a cloud worker runs the checks,
// each in Docker, and the run ends waiting for a person to approve the exact change.
// The worker that ran the agent is never given its checks, and the journal says which
// worker did what, and where.
#[laravel::test(app = workers_app)]
async fn two_workers_take_a_run_to_approval(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let fleet = fleet(&mut scratch, org_rules()).await?;
    let run = start(&fleet).await?;
    assert_eq!(reloaded(&run).await?.status, RunStatus::Running);

    let assignment = claim(&app, &fleet.private, "docker").await.expect("the agent job");
    assert!(matches!(assignment.work, Work::Agent(_)));
    assert!(
        claim(&app, &fleet.cloud, "docker").await.is_none(),
        "one job, one worker"
    );
    app.get(format!("/api/worker/jobs/{}/seal", assignment.job))
        .token(&fleet.cloud)
        .await
        .assert_status(409);

    let sealed = seal(&app, &fleet.private, assignment.job).await;
    let machine = Machine::here(&Stop::new())?;
    let dir = scratch.keep(unique_dir("worker"));
    let result = task::spawn_blocking(move || runner::execute(&assignment, &sealed, &dir, &machine)).await?;
    let JobResult::Agent { ran, .. } = &result else {
        panic!("the agent didn't run: {result:?}");
    };
    assert_eq!(ran.sandbox, "docker");
    let job = WorkerJob::first_where(WorkerJob::agent_run_id.eq(run.id) & WorkerJob::kind.eq(JobKind::Agent))
        .await?
        .unwrap();
    assert_eq!(answer(&app, &fleet.private, job.id, &result).await, 204);
    assert_eq!(
        answer(&app, &fleet.private, job.id, &result).await,
        409,
        "a job is answered once"
    );

    assert!(
        claim(&app, &fleet.private, "docker").await.is_none(),
        "the checks never run where the agent ran"
    );
    let assignment = claim(&app, &fleet.cloud, "docker").await.expect("the checks job");
    assert!(matches!(assignment.work, Work::Checks(_)));
    let (job, sealed) = (assignment.job, seal(&app, &fleet.cloud, assignment.job).await);
    let machine = Machine::here(&Stop::new())?;
    let dir = scratch.keep(unique_dir("worker"));
    let result = task::spawn_blocking(move || runner::execute(&assignment, &sealed, &dir, &machine)).await?;
    assert!(matches!(result, JobResult::Checks { .. }), "{result:?}");
    assert_eq!(answer(&app, &fleet.cloud, job, &result).await, 204);

    let run = reloaded(&run).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    assert!(
        run.patch_text()
            .unwrap()
            .contains("+pub fn add(a: i32, b: i32) -> i32 { a + b }")
    );
    let events = journal(&run).await?;
    let claimed: Vec<(String, String)> = events
        .iter()
        .filter(|event| event.kind == "job.claimed")
        .map(|event| {
            let payload = payload(event);
            (
                payload["worker"].as_str().unwrap().into(),
                payload["location"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert_eq!(
        claimed,
        [("build-1".into(), "private".into()), ("cloud-1".into(), "cloud".into())]
    );
    let finished = events.iter().find(|event| event.kind == "agent.finished").unwrap();
    assert_eq!(payload(finished)["worker"], "build-1");
    Ok(())
}

// A worker's changes are rebuilt on the control plane's own seal and scope-checked
// there, so a change to a protected path is rejected however the worker describes
// it, and changes that don't give the tree they promise are refused outright.
#[laravel::test(app = workers_app)]
async fn a_workers_changes_are_checked_on_the_control_plane(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fleet = fleet(&mut scratch, org_rules()).await?;

    let run = start(&fleet).await?;
    let assignment = claim(&app, &fleet.private, "docker").await.unwrap();
    let sealed = seal(&app, &fleet.private, assignment.job).await;
    let dir = scratch.keep(unique_dir("worker"));
    let changes = changed(&sealed, &dir, |tree| {
        fs::write(tree.join("src/lib.rs"), FIX).unwrap();
        fs::write(tree.join("tests/add.rs"), "// no more test\n").unwrap();
    });
    let sent = JobResult::Agent {
        ran: ran("docker"),
        changes,
    };
    assert_eq!(answer(&app, &fleet.private, assignment.job, &sent).await, 204);
    let run = reloaded(&run).await?;
    assert_eq!(run.status, RunStatus::Rejected);
    assert!(run.failure.unwrap().contains("tests/add.rs"));

    let run = start(&fleet).await?;
    let assignment = claim(&app, &fleet.private, "docker").await.unwrap();
    let sealed = seal(&app, &fleet.private, assignment.job).await;
    let honest = changed(&sealed, &dir, |tree| fs::write(tree.join("src/lib.rs"), FIX).unwrap());
    let mut lying = STANDARD.decode(&honest).unwrap();
    lying[20] ^= 1;
    let sent = JobResult::Agent {
        ran: ran("docker"),
        changes: STANDARD.encode(lying),
    };
    assert_eq!(answer(&app, &fleet.private, assignment.job, &sent).await, 204);
    let run = reloaded(&run).await?;
    assert_eq!(run.status, RunStatus::Failed);
    assert!(run.failure.unwrap().starts_with("The worker's changes were refused"));
    assert!(run.patch.is_none());

    let run = start(&fleet).await?;
    let assignment = claim(&app, &fleet.private, "docker").await.unwrap();
    let sent = JobResult::Agent {
        ran: ran("local"),
        changes: honest,
    };
    assert_eq!(answer(&app, &fleet.private, assignment.job, &sent).await, 204);
    let run = reloaded(&run).await?;
    assert_eq!(
        run.status,
        RunStatus::Failed,
        "the agent ran in another sandbox than it claimed with"
    );
    Ok(())
}

// A worker's report counts only if it answers the run's required checks, in the sandbox
// the worker claimed with. A passing report for checks of its own choosing stops the run.
#[laravel::test(app = workers_app)]
async fn a_workers_report_counts_only_for_the_required_checks(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fleet = fleet(&mut scratch, org_rules()).await?;

    for (sent_sandbox, check, failure) in [
        (
            "docker",
            ("lint", &["true"][..]),
            "The verification report is for other checks",
        ),
        ("gvisor", REQUIRED, "The worker ran the checks in another sandbox"),
    ] {
        let run = past_the_agent(&app, &fleet, &mut scratch).await?;
        let assignment = claim(&app, &fleet.cloud, "docker").await.expect("the checks job");
        let sent = report(&assignment, sent_sandbox, check);
        assert_eq!(answer(&app, &fleet.cloud, assignment.job, &sent).await, 204);
        let run = reloaded(&run).await?;
        assert_eq!(run.status, RunStatus::Failed);
        assert!(
            run.failure.as_deref().unwrap().starts_with(failure),
            "{:?}",
            run.failure
        );
        assert!(run.candidate_hash.is_none());
    }

    let run = past_the_agent(&app, &fleet, &mut scratch).await?;
    let assignment = claim(&app, &fleet.cloud, "docker").await.unwrap();
    let sent = report(&assignment, "docker", REQUIRED);
    assert_eq!(answer(&app, &fleet.cloud, assignment.job, &sent).await, 204);
    assert_eq!(reloaded(&run).await?.status, RunStatus::AwaitingApproval);
    Ok(())
}

// Worker routes take only worker tokens, and worker tokens open nothing else. A worker
// is handed a job only for its own organization, for code no more sensitive than its
// limit, and in a sandbox the run's rules accept.
#[laravel::test(app = workers_app)]
async fn a_worker_takes_only_jobs_it_may(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fleet = fleet(
        &mut scratch,
        RuleDocument {
            sandboxes: vec!["gvisor".into()],
            ..org_rules()
        },
    )
    .await?;
    let other = Organization::factory().create().await?;
    let (_, stranger) = coordinator::register(&other, "theirs", WorkerLocation::Private, DataClass::Restricted).await?;
    let (_, public_only) = coordinator::register(
        &fleet.organization,
        "public-1",
        WorkerLocation::Cloud,
        DataClass::Public,
    )
    .await?;
    let (_, person) =
        app::actions::tokens::issue(&fleet.engineer, "cli", vec![app::models::Scope::SubmitRuns], 30).await?;
    let run = start(&fleet).await?;

    for token in [None, Some(person.as_str()), Some("tgk_made-up")] {
        let request = app.post("/api/worker/claims").json(json!({ "sandbox": "gvisor" }));
        let request = match token {
            Some(token) => request.token(token),
            None => request,
        };
        request.await.assert_status(401);
    }
    app.post("/api/runs")
        .token(&fleet.private)
        .json(json!({ "project_id": fleet.project.id, "ticket": "Fix add", "mode": "build", "agent": "command" }))
        .await
        .assert_status(401);
    app.post("/api/worker/claims")
        .token(&fleet.private)
        .header("content-type", "application/json")
        .body("{\"sandbox\": 7}")
        .await
        .assert_status(422);

    assert!(
        claim(&app, &stranger, "gvisor").await.is_none(),
        "another organization's job"
    );
    assert!(
        claim(&app, &public_only, "gvisor").await.is_none(),
        "code above its limit"
    );
    assert!(
        claim(&app, &fleet.private, "docker").await.is_none(),
        "a sandbox the rules refuse"
    );
    let job = WorkerJob::first_where(WorkerJob::agent_run_id.eq(run.id))
        .await?
        .unwrap();
    assert_eq!(job.status, JobStatus::Queued);
    app.get(format!("/api/worker/jobs/{}/seal", job.id))
        .token(&stranger)
        .await
        .assert_status(409);
    let sent = JobResult::Failed { error: "nope".into() };
    assert_eq!(answer(&app, &stranger, job.id, &sent).await, 409);

    let assignment = claim(&app, &fleet.private, "gvisor")
        .await
        .expect("a worker the rules accept");
    assert_eq!(assignment.run, run.id);
    let worker = Worker::first_where(Worker::name.eq("build-1")).await?.unwrap();
    assert_eq!(worker.sandbox.as_deref(), Some("gvisor"));
    assert!(worker.last_seen_at.is_some());
    Ok(())
}

// A job no worker finishes in time stops its run, and the agent's gateway token stops
// working with it: a worker that vanishes can't keep spending.
#[laravel::test(app = workers_app)]
async fn a_job_no_worker_finishes_stops_its_run(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fleet = fleet(&mut scratch, org_rules()).await?;
    create!(ModelRoute {
        organization_id: fleet.organization.id,
        name: "claude",
        provider: ModelProvider::Anthropic,
        model: "claude-sonnet",
        base_url: "https://models.test",
        input_price: 3_000_000,
        output_price: 15_000_000,
        max_data_class: "internal",
        credential: "env:HOME",
    })
    .await?;
    let version = AgentRun::query().count().await?;
    let run = create!(AgentRun {
        project_id: fleet.project.id,
        requested_by_id: fleet.engineer.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Queued,
        rule_version_ids: app::actions::rules::in_force(&fleet.project)
            .await?
            .iter()
            .map(|(_, version)| version.id)
            .collect::<Vec<_>>(),
        agent: "command",
        base_ref: "main",
        route: "claude",
    })
    .await?;
    assert_eq!(version, 0);
    let workflow = app
        .workflow(RunAgent {
            agent_run_id: run.id,
            mode: RunMode::Build,
            on_workers: true,
            on_own_computer: false,
        })
        .claim(finished(run.id, JobKind::Agent))
        .claim(finished(run.id, JobKind::Checks))
        .await;
    workflow.assert_waiting_for(finished(run.id, JobKind::Agent));

    let assignment = claim(&app, &fleet.private, "docker").await.unwrap();
    let Work::Agent(job) = &assignment.work else {
        panic!("not the agent job");
    };
    let token = job.gateway.as_ref().expect("a routed run").token.clone();
    assert_eq!(
        reloaded(&run).await?.gateway_token_hash,
        Some(sha256(token.as_bytes()).to_hex())
    );

    app.travel(coordinator::patience(JobKind::Agent));
    app.travel(1.minutes());
    workflow.advance().await;

    let run = reloaded(&run).await?;
    assert_eq!(run.status, RunStatus::Failed);
    assert!(
        run.failure
            .as_deref()
            .unwrap()
            .starts_with("No worker could run this run's agent in time"),
        "{:?}",
        run.failure
    );
    assert!(run.gateway_token_hash.is_none());
    app.post("/api/gateway/v1/messages")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({ "model": "claude-sonnet", "max_tokens": 16, "messages": [] }))
        .await
        .assert_status(401);
    let job = WorkerJob::find_or_fail(assignment.job).await?;
    assert_eq!(job.status, JobStatus::Expired);
    let late = JobResult::Failed { error: "late".into() };
    assert_eq!(answer(&app, &fleet.private, job.id, &late).await, 409);
    let kinds: Vec<String> = journal(&run).await?.into_iter().map(|event| event.kind).collect();
    assert!(kinds.contains(&"job.expired".to_string()), "{kinds:?}");
    Ok(())
}

// A deployment that hands runs to workers refuses one no worker could take, rather than
// letting it wait for nothing.
#[laravel::test(app = workers_app)]
async fn a_run_no_worker_may_take_is_refused(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["true"]).await?;
    active_rules(&organization, org_rules()).await?;
    let fleet = Fleet {
        organization,
        engineer,
        project,
        private: String::new(),
        cloud: String::new(),
    };
    let refused = start(&fleet).await.unwrap_err();
    assert!(
        refused.to_string().contains("No worker may see internal code"),
        "{refused}"
    );

    coordinator::register(
        &fleet.organization,
        "public-1",
        WorkerLocation::Cloud,
        DataClass::Public,
    )
    .await?;
    assert!(start(&fleet).await.is_err());

    coordinator::register(
        &fleet.organization,
        "build-1",
        WorkerLocation::Private,
        DataClass::Internal,
    )
    .await?;
    let run = start(&fleet).await?;
    assert_eq!(reloaded(&run).await?.status, RunStatus::Running);
    Ok(())
}

fn misconfigured() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_EXECUTION", "worker")
        .create()
}

// A misspelled execution setting is refused, not read as running agents here.
#[laravel::test(app = misconfigured)]
async fn an_unknown_execution_setting_is_refused(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fleet = fleet(&mut scratch, org_rules()).await?;
    let refused = start(&fleet).await.unwrap_err();
    assert!(refused.to_string().contains("TOLLGATE_EXECUTION"), "{refused}");
    Ok(())
}

// A worker asks the control plane with its own token and the sandbox it runs, and
// talks to it only over HTTPS, or plain HTTP to its own machine.
#[laravel::test(app = worker_machine)]
async fn a_worker_asks_for_work_with_its_token(_app: Application) -> laravel::Result<()> {
    let _docker = process::fake().with("docker version *", "29.1.0\n");
    let http = client::fake()
        .with("tollgate.test/api/worker/claims", |_: &Request| {
            client::response().status(204)
        })
        .prevent_stray_requests();
    assert_eq!(runner::work(true).await?, 0);
    http.assert_sent(|request| {
        request.has_header("authorization", "Bearer tgk_from-the-console")
            && request.json::<Value>().is_ok_and(|body| body["sandbox"] == "docker")
    });
    Ok(())
}

// Acceptance (V20): a worker whose Docker isn't running takes no job it could only fail.
#[laravel::test(app = worker_machine)]
async fn a_worker_without_docker_takes_no_job(_app: Application) -> laravel::Result<()> {
    let _docker = process::fake().with("docker version *", process::result().exit_code(1));
    let http = client::fake().prevent_stray_requests();
    let refused = runner::work(true).await.unwrap_err();
    assert!(refused.to_string().contains("Docker isn't running."), "{refused}");
    http.assert_sent_count(0);
    Ok(())
}

// A worker rides out a control plane it can't reach for a moment, and stops for good
// only when the control plane no longer knows its token.
#[laravel::test(app = worker_machine)]
async fn a_worker_keeps_asking_until_its_token_is_refused(_app: Application) -> laravel::Result<()> {
    let _docker = process::fake().with("docker version *", "29.1.0\n");
    let http = client::fake()
        .with(
            "tollgate.test/api/worker/claims",
            client::sequence().push(client::failed_connection()).push(503).push(401),
        )
        .prevent_stray_requests();
    let stopped = runner::work(false).await.unwrap_err();
    assert!(stopped.to_string().contains("tollgate:add-worker"), "{stopped}");
    http.assert_sent_count(3);
    Ok(())
}

fn plain_http_worker() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_COORDINATOR_URL", "http://127.0.0.1:80@tollgate.example.com")
        .with_env("TOLLGATE_WORKER_TOKEN", "tgk_from-the-console")
        .create()
}

#[laravel::test(app = plain_http_worker)]
async fn a_worker_refuses_plain_http_to_another_machine(_app: Application) -> laravel::Result<()> {
    let http = client::fake().prevent_stray_requests();
    let refused = runner::work(true).await.unwrap_err();
    assert!(refused.to_string().contains("https://"), "{refused}");
    http.assert_nothing_sent();
    Ok(())
}

// The run's reviewers are a job of their own, which the worker that ran the agent never
// gets. The control plane reads what each reviewer answered, and a reviewer the worker
// says it ran in another sandbox than it claimed counts as giving no verdict.
#[laravel::test(app = workers_app)]
async fn a_review_job_goes_to_another_worker_and_counts_only_against_the_change(
    app: Application,
) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let reviewer = |name: &str, script: &str| ReviewerSpec {
        name: name.into(),
        agent: "command".into(),
        image: None,
        command: vec!["sh".into(), "-c".into(), script.into()],
        on: None,
        approvals: 1,
        role: Some(Role::ChiefEngineer),
    };
    let rules = RuleDocument {
        review: Some(ReviewDocument {
            reviewers: vec![
                reviewer(
                    "security",
                    r#"grep -q 'a + b' src/lib.rs && echo '{"findings": [{"severity": "high", "message": "No overflow check."}]}'"#,
                ),
                reviewer("style", r#"echo '{"findings": []}'"#),
            ],
            ..ReviewDocument::default()
        }),
        ..org_rules()
    };
    let mut scratch = Scratch::new();
    let fleet = fleet(&mut scratch, rules).await?;
    let run = past_the_agent(&app, &fleet, &mut scratch).await?;
    let checks = claim(&app, &fleet.cloud, "docker").await.expect("the checks job");
    let honest = report(&checks, "docker", REQUIRED);
    assert_eq!(answer(&app, &fleet.cloud, checks.job, &honest).await, 204);
    assert_eq!(reloaded(&run).await?.status, RunStatus::Running);

    assert!(
        claim(&app, &fleet.private, "docker").await.is_none(),
        "the reviewers never run where the agent ran"
    );
    let assignment = claim(&app, &fleet.cloud, "docker").await.expect("the review job");
    let Work::Review(job) = &assignment.work else {
        panic!("not a review job");
    };
    let names: Vec<&str> = job.reviewers.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["security", "style"]);
    let (id, sealed) = (assignment.job, seal(&app, &fleet.cloud, assignment.job).await);
    let machine = Machine::here(&Stop::new())?;
    let dir = scratch.keep(unique_dir("worker"));
    let mut result = task::spawn_blocking(move || runner::execute(&assignment, &sealed, &dir, &machine)).await?;
    let JobResult::Review { reviewed } = &mut result else {
        panic!("the reviewers didn't run: {result:?}");
    };
    reviewed[1].ran.as_mut().expect("style ran").sandbox = "gvisor".into();
    assert_eq!(answer(&app, &fleet.cloud, id, &result).await, 204);

    let run = reloaded(&run).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    let style = ReviewerRun::first_where(ReviewerRun::agent_run_id.eq(run.id) & ReviewerRun::name.eq("style"))
        .await?
        .unwrap();
    assert_eq!(
        style.failure.as_deref(),
        Some("the worker ran it in another sandbox than it said it had")
    );
    let assessment = runs::assess(&run).await?.assessment;
    let reasons: Vec<&str> = assessment.requirements.iter().map(|r| r.reason.as_str()).collect();
    assert_eq!(
        reasons,
        [
            "every change",
            "a high finding from the security reviewer",
            "the style reviewer giving no verdict"
        ]
    );
    let reviewed: Vec<Value> = journal(&run)
        .await?
        .iter()
        .filter(|event| event.kind == "reviewed")
        .map(payload)
        .collect();
    assert_eq!(reviewed.len(), 2);
    assert!(reviewed.iter().all(|entry| entry["worker"] == "cloud-1"));
    Ok(())
}
