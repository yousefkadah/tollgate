//! Rules can require a stronger sandbox than plain Docker. A run is refused, or stops
//! before its agent or checks run, wherever the sandbox in use isn't one every level of
//! its rules accepts, and a sandbox Docker can't provide never falls back to a weaker one.

mod common;

use app::actions::rules;
use app::actions::runs::{self, NewRun};
use app::models::{
    AgentRun, Organization, Role, RuleDocument, RuleLevel, RuleSet, RuleStatus, RuleVersion, RunEvent, RunMode,
    RunStatus,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

use common::{Scratch, active_rules, awaiting_approval_under, demo_repo, docker_ready, member, org_rules, project};

fn requiring(sandboxes: &[&str]) -> RuleDocument {
    RuleDocument {
        sandboxes: sandboxes.iter().map(|s| s.to_string()).collect(),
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

/// A deployment that runs agents under gVisor, registered with Docker under a name it
/// doesn't have.
fn gvisor_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", common::unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "gvisor")
        .with_env("TOLLGATE_SANDBOX_RUNTIME", "tollgate-no-such-runtime")
        .create()
}

async fn events(run_id: u64) -> laravel::Result<Vec<RunEvent>> {
    RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run_id))
        .order_by(RunEvent::seq.asc())
        .get()
        .await
}

fn payload(event: &RunEvent) -> Value {
    serde_json::from_str(&event.payload).unwrap()
}

#[laravel::test]
async fn rules_name_the_sandboxes_they_accept(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: "Organization rules",
    })
    .await?;
    for refused in [&["vm"][..], &["local"], &["Docker"]] {
        assert!(
            rules::propose(&set, &chief, requiring(refused), false).await.is_err(),
            "{refused:?}"
        );
    }

    let without = serde_json::to_value(org_rules())?;
    assert!(
        without.get("sandboxes").is_none(),
        "rules that name no sandboxes keep the fingerprint they had before the field existed"
    );

    active_rules(&organization, requiring(&["gvisor", "kata"])).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["true"]).await?;
    let repo_rules = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Repo,
        project_id: project.id,
        name: "Repository rules",
    })
    .await?;
    let document = RuleDocument {
        sandboxes: vec!["kata".into(), "docker".into()],
        ..RuleDocument::default()
    };
    let fingerprint = document.fingerprint();
    let approver = member(&organization, Role::RuleApprover).await?;
    create!(RuleVersion {
        rule_set_id: repo_rules.id,
        number: 1,
        document,
        fingerprint,
        status: RuleStatus::Active,
        proposed_by_id: chief.id,
        approved_by_id: approver.id,
    })
    .await?;

    let combined = rules::combine(&rules::in_force(&project).await?)?;
    assert!(combined.allows_sandbox("kata"), "both levels accept Kata");
    assert!(!combined.allows_sandbox("gvisor"), "the repository's rules drop gVisor");
    assert!(
        !combined.allows_sandbox("docker"),
        "a lower level can't add back what a higher one left out"
    );
    assert!(!combined.allows_sandbox("local"));
    assert!(
        rules::combine(&[]).unwrap().allows_sandbox("docker"),
        "no rule, no restriction"
    );
    Ok(())
}

// Acceptance (V2): rules that need gVisor refuse a run on a deployment running plain
// Docker, before anything is recorded.
#[laravel::test(app = common::app)]
async fn a_run_needing_a_sandbox_this_deployment_lacks_is_refused(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, requiring(&["gvisor", "kata"])).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["true"]).await?;

    let refused = runs::submit(&project, &engineer, build()).await.unwrap_err();
    let message = refused.to_string();
    assert!(message.contains("gvisor") && message.contains("docker"), "{message}");
    assert_eq!(
        AgentRun::query()
            .filter(AgentRun::project_id.eq(project.id))
            .count()
            .await?,
        0
    );
    Ok(())
}

// Acceptance (V2): a queued run, picked up by a worker whose sandbox its rules don't
// accept, stops before the agent starts, and before any check runs.
#[laravel::test(app = common::app)]
async fn a_worker_with_the_wrong_sandbox_runs_nothing(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let version = active_rules(&organization, requiring(&["gvisor"])).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", "touch AGENT-RAN"]).await?;
    let queued = || async {
        create!(AgentRun {
            project_id: project.id,
            requested_by_id: engineer.id,
            ticket: "Fix add",
            mode: RunMode::Build,
            status: RunStatus::Queued,
            rule_version_ids: vec![version.id],
            agent: "command",
            base_ref: "main",
        })
        .await
    };

    let run = queued().await?;
    runs::seal(run.id).await?;
    assert!(!runs::run_agent(run.id).await?);
    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::Failed);
    assert!(
        run.failure.as_deref().unwrap_or_default().contains("gvisor"),
        "{:?}",
        run.failure
    );
    assert!(
        events(run.id).await?.iter().all(|e| e.kind != "agent.finished"),
        "the agent never started"
    );

    let run = queued().await?;
    runs::seal(run.id).await?;
    let run = AgentRun::find_or_fail(run.id).await?;
    let work = runs::prepare_work_tree(&run).await?;
    std::fs::write(work.join("src/lib.rs"), "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").unwrap();
    assert!(runs::inspect(run.id).await?);
    assert!(!runs::verify(run.id).await?);
    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::Failed);
    assert!(
        run.failure.as_deref().unwrap_or_default().contains("gvisor"),
        "{:?}",
        run.failure
    );
    assert!(run.report.is_none(), "no check ran");
    assert!(events(run.id).await?.iter().all(|e| e.kind != "verified"));
    Ok(())
}

// Acceptance (V2): a change verified in a sandbox the rules don't accept can't become a
// candidate, so it can never be approved or delivered.
#[laravel::test(app = common::app)]
async fn a_report_from_the_wrong_sandbox_is_never_approvable(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let refused = match awaiting_approval_under(&mut scratch, requiring(&["kata"])).await {
        Ok(_) => panic!("a report from plain Docker became a candidate under rules that need Kata"),
        Err(error) => error.to_string(),
    };
    assert!(refused.contains("kata") && refused.contains("docker"), "{refused}");
    Ok(())
}

// Acceptance (V2): a deployment set to gVisor runs agents under it, and when Docker
// doesn't have it the run fails instead of running under runc.
#[laravel::test(app = gvisor_app)]
async fn a_missing_runtime_fails_the_run_instead_of_weakening_it(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, requiring(&["gvisor"])).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", "touch AGENT-RAN"]).await?;

    let run = runs::submit(&project, &engineer, build()).await?;
    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::Failed, "{:?}", run.failure);
    let refused = events(run.id)
        .await?
        .into_iter()
        .find(|e| e.kind == "agent.failed")
        .expect("the attempt is journaled");
    assert_eq!(payload(&refused)["sandbox"], "gvisor");
    let failure = run.failure.as_deref().unwrap_or_default();
    assert!(failure.contains("unknown or invalid runtime name"), "{failure}");
    assert!(run.patch.is_none(), "nothing the agent did was kept");
    Ok(())
}
