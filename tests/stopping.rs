//! A person can stop a run while it is queued or at work, wherever it runs: the run ends
//! at once, its agent is killed and can spend nothing more, and no step that was under way
//! brings it back.

mod common;

use std::fs;
use std::time::{Duration, Instant};

use app::actions::reviewers;
use app::actions::runs::{self, NewRun};
use app::models::{
    AgentRun, JobKind, JobStatus, Organization, Role, RunEvent, RunMode, RunStatus, User, WorkerJob, WorkerLocation,
};
use app::workers::{Assignment, coordinator, runner};
use app::workflows::RunAgent;
use laravel::http::client::{self, Request};
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::workflow;
use serde_json::json;
use tollgate_core::bundle::Bundle;
use tollgate_core::rules::DataClass;

use common::{Scratch, active_rules, demo_repo, member, org_rules, project, unique_dir};

/// A deployment that runs agents on this machine, so nothing here needs Docker.
fn local_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

fn new_run() -> NewRun {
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

async fn reloaded(run: &AgentRun) -> laravel::Result<AgentRun> {
    AgentRun::find_or_fail(run.id).await
}

async fn kinds(run: &AgentRun) -> laravel::Result<Vec<String>> {
    RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id))
        .order_by(RunEvent::seq.asc())
        .pluck(RunEvent::kind)
        .await
}

/// Whether the process `id` ends within a few seconds.
async fn gone(id: &str) -> bool {
    for _ in 0..100 {
        let alive = std::process::Command::new("kill")
            .args(["-0", id.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success();
        if !alive {
            return true;
        }
        task::sleep(100.milliseconds()).await;
    }
    false
}

// Acceptance (V20): the person who started a run stops it while its agent works. The
// agent and everything it started are killed, the run ends as stopped with who stopped it,
// what it left on disk is removed, and nothing after the agent runs.
#[laravel::test(app = local_app)]
async fn a_run_is_stopped_while_its_agent_works(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let pid = scratch.keep(unique_dir("pid"));
    let agent = format!("sleep 300 & echo $! > '{}'; wait", pid.display());
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", &agent]).await?;
    active_rules(&organization, org_rules()).await?;

    let started = Instant::now();
    let submitted = runs::submit(&project, &engineer, new_run());
    let stopped = async {
        while !fs::read_to_string(&pid).is_ok_and(|id| id.ends_with('\n')) {
            assert!(started.elapsed() < Duration::from_secs(60), "the agent never started");
            task::sleep(50.milliseconds()).await;
        }
        let run = AgentRun::query().first().await?.expect("the run");
        assert_eq!(run.status, RunStatus::Running);
        let page = app.get(format!("/runs/{}", run.id)).acting_as(&engineer).await;
        page.assert_inertia().equals("canStop", true);

        app.post(format!("/runs/{}/stop", run.id))
            .from("/runs")
            .acting_as(&engineer)
            .await
            .assert_redirect_back()
            .assert_session_has("status", "Run stopped.");
        // At once, not when the agent is gone.
        assert_eq!(reloaded(&run).await?.status, RunStatus::Stopped);
        laravel::Result::<AgentRun>::Ok(run)
    };
    let (submitted, run) = task::join!(submitted, stopped);
    submitted?;
    let run = reloaded(&run?).await?;
    assert!(started.elapsed() < Duration::from_secs(60), "{:?}", started.elapsed());

    assert_eq!(run.status, RunStatus::Stopped);
    assert_eq!(run.failure, Some(format!("{} stopped this run.", engineer.name)));
    assert!(run.settled_at.is_some());
    assert!(run.gateway_token_hash.is_none());
    assert!(gone(&fs::read_to_string(&pid).unwrap()).await, "the agent still runs");
    assert!(!runs::RunDirs::of(run.id).root.exists());
    let kinds = kinds(&run).await?;
    assert!(kinds.contains(&"stopped".to_string()), "{kinds:?}");
    for never in ["agent.finished", "scope.checked", "verified", "candidate.proposed"] {
        assert!(!kinds.contains(&never.to_string()), "{never} in {kinds:?}");
    }
    app::actions::journal::verify(run.id).await?;
    assert!(run.workflow_run_id.is_some());

    let page = app.get(format!("/runs/{}", run.id)).acting_as(&engineer).await;
    page.assert_inertia().equals("canStop", false);
    Ok(())
}

// The person who started a run may stop it, and so may anyone who may approve its change.
// Nobody else can, and a run that waits for a decision or has ended has nothing to stop.
#[laravel::test(app = common::app)]
async fn only_its_requester_or_an_approver_stops_a_run(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let viewer = member(&organization, Role::Viewer).await?;
    let stranger = User::factory().create().await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["true"]).await?;
    active_rules(&organization, org_rules()).await?;
    let started = workflow::fake();
    let run = runs::submit(&project, &engineer, new_run()).await?;
    started.assert_started_times::<RunAgent>(1);
    let address = format!("/runs/{}/stop", run.id);

    app.post(&address)
        .from("/runs")
        .acting_as(&viewer)
        .await
        .assert_forbidden();
    app.post(&address)
        .from("/runs")
        .acting_as(&stranger)
        .await
        .assert_not_found();
    let page = app.get(format!("/runs/{}", run.id)).acting_as(&viewer).await;
    page.assert_inertia().equals("canStop", false);
    assert_eq!(reloaded(&run).await?.status, RunStatus::Queued);

    // Before anything of it ran, by someone who may approve.
    app.post(&address)
        .from("/runs")
        .acting_as(&chief)
        .await
        .assert_redirect_back();
    let run = reloaded(&run).await?;
    assert_eq!(run.status, RunStatus::Stopped);
    assert_eq!(run.failure, Some(format!("{} stopped this run.", chief.name)));

    app.post(&address)
        .from("/runs")
        .acting_as(&chief)
        .await
        .assert_conflict();

    let waiting = common::awaiting_approval(&mut scratch).await?;
    app.post(format!("/runs/{}/stop", waiting.run.id))
        .from("/runs")
        .acting_as(&waiting.engineer)
        .await
        .assert_conflict();
    assert_eq!(reloaded(&waiting.run).await?.status, RunStatus::AwaitingApproval);
    Ok(())
}

// A step may be under way when the run is stopped, in this process or another. Whatever it
// comes back with, the run stays stopped.
#[laravel::test(app = local_app)]
async fn no_step_brings_a_stopped_run_back(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let verified = common::verified_under(&mut scratch, org_rules()).await?;
    let run = verified.run;
    assert_eq!(run.status, RunStatus::Running);
    runs::stop(&run, &verified.engineer).await?;
    let before = kinds(&run).await?;

    runs::seal(run.id).await?;
    assert!(!runs::run_agent(run.id).await?);
    assert!(!runs::inspect(run.id).await?);
    assert!(!runs::verify(run.id).await?);
    assert!(!reviewers::review(run.id).await?);
    assert!(runs::propose_candidate(run.id).await.is_err());
    runs::complete(run.id).await?;
    runs::fail(run.id, "a late failure").await?;

    let run = reloaded(&run).await?;
    assert_eq!(run.status, RunStatus::Stopped);
    assert_eq!(
        run.failure,
        Some(format!("{} stopped this run.", verified.engineer.name))
    );
    assert_eq!(kinds(&run).await?, before);
    assert!(!runs::RunDirs::of(run.id).root.exists());
    Ok(())
}

fn workers_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_EXECUTION", "workers")
        .create()
}

// A worker holds a run's job when the run is stopped: its job is called off, it is told so
// when it asks, and its answer is refused.
#[laravel::test(app = workers_app)]
async fn stopping_a_run_calls_off_its_workers_job(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sleep", "300"]).await?;
    active_rules(&organization, org_rules()).await?;
    let (_, token) =
        coordinator::register(&organization, "build-1", WorkerLocation::Private, DataClass::Internal).await?;
    let (_, other) =
        coordinator::register(&organization, "build-2", WorkerLocation::Private, DataClass::Internal).await?;
    let run = runs::submit(&project, &engineer, new_run()).await?;

    let claimed = app
        .post("/api/worker/claims")
        .token(&token)
        .json(json!({ "sandbox": "docker" }))
        .await;
    let assignment: Assignment = serde_json::from_value(claimed.assert_ok().json()).unwrap();
    let job = format!("/api/worker/jobs/{}", assignment.job);
    app.get(&job).token(&token).await.assert_no_content();
    app.get(&job).token(&other).await.assert_conflict();

    app.post(format!("/runs/{}/stop", run.id))
        .from("/runs")
        .acting_as(&engineer)
        .await
        .assert_redirect_back();
    assert_eq!(reloaded(&run).await?.status, RunStatus::Stopped);
    let held = WorkerJob::find_or_fail(assignment.job).await?;
    assert_eq!((held.kind, held.status), (JobKind::Agent, JobStatus::Expired));
    app.get(&job).token(&token).await.assert_conflict();
    app.get(format!("{job}/seal")).token(&token).await.assert_conflict();
    app.post(format!("{job}/result"))
        .token(&token)
        .json(json!({ "kind": "failed", "error": "stopped" }))
        .await
        .assert_conflict();
    let next = app
        .post("/api/worker/claims")
        .token(&other)
        .json(json!({ "sandbox": "docker" }))
        .await;
    assert_eq!(next.status().as_u16(), 204);
    Ok(())
}

/// A worker that runs agents on this machine and reaches its control plane at `tollgate.test`.
fn worker_machine() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .with_env("TOLLGATE_COORDINATOR_URL", "https://tollgate.test")
        .with_env("TOLLGATE_WORKER_TOKEN", "tgk_from-the-console")
        .create()
}

// The worker asks while it works, stops its agent once the job is called off, and sends no
// answer. A control plane it can't reach for a moment stops nothing.
#[laravel::test(app = worker_machine)]
async fn a_worker_stops_a_job_that_was_called_off(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let pid = scratch.keep(unique_dir("pid"));
    let tree = scratch.keep(unique_dir("tree"));
    fs::create_dir_all(&tree).unwrap();
    fs::write(tree.join("README.md"), "# demo\n").unwrap();
    let bundle = Bundle::tree(&tree).unwrap();
    let agent = format!("sleep 300 & echo $! > '{}'; wait", pid.display());
    let assignment = json!({
        "job": 7,
        "run": 3,
        "base_commit": "a".repeat(40),
        "seal": bundle.tree_hash().to_hex(),
        "work": {
            "kind": "agent",
            "agent": "command",
            "image": common::IMAGE,
            "command": ["sh", "-c", agent],
            "ticket": "Fix add",
            "mode": "build",
            "read_only": [],
            "timeout_seconds": 300,
            "gateway": null,
            "services": [],
        },
    });
    let sealed = bundle.to_bytes();
    let http = client::fake()
        .with("tollgate.test/api/worker/claims", move |_: &Request| {
            client::response().json(&assignment)
        })
        .with("tollgate.test/api/worker/jobs/7/seal", move |_: &Request| {
            client::response().body(sealed.clone())
        })
        .with(
            "tollgate.test/api/worker/jobs/7",
            client::sequence().push(client::failed_connection()).push(204).push(409),
        )
        .prevent_stray_requests();

    let started = Instant::now();
    assert_eq!(runner::work(true).await?, 1);
    assert!(started.elapsed() < Duration::from_secs(60), "{:?}", started.elapsed());
    assert!(gone(&fs::read_to_string(&pid).unwrap()).await, "the agent still runs");
    http.assert_not_sent(|request| request.url().ends_with("/result"));
    Ok(())
}
