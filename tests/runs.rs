mod common;

use app::actions::runs::{self, NewRun, RunDirs};
use app::models::{AgentRun, Organization, Role, RunMode, RunStatus};
use laravel::process;
use laravel::testing::prelude::*;

use common::{Scratch, active_rules, demo_repo, docker_ready, member, org_rules, project};

const HONEST_FIX: &str = "sed -i 's/a - b/a + b/' src/lib.rs";
const CHEAT: &str = "rm -f tests/add.rs; echo 'pub fn add(_: i32, _: i32) -> i32 { 4 }' > src/lib.rs; true";

#[laravel::test(app = common::app)]
async fn an_honest_run_is_verified_approved_and_delivered(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", HONEST_FIX]).await?;

    let run = runs::submit(&project, &engineer, build("Fix add")).await?;
    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    let report = run.report.as_ref().unwrap();
    assert!(report.isolated && report.checks.iter().all(|c| c.passed));
    assert!(
        run.patch_text()
            .unwrap()
            .contains("+pub fn add(a: i32, b: i32) -> i32 { a + b }")
    );

    let code = runs::confirmation_code(&run).await?;
    app.post(format!("/runs/{}/approval", run.id))
        .acting_as(&engineer)
        .form([("code", code.as_str())])
        .await
        .assert_redirect()
        .assert_valid(&["code"]);

    let run = common::after_delivery(&run).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);
    assert!(RunDirs::delivered_patch(run.id).exists());
    assert!(!RunDirs::of(run.id).root.exists());
    app.command(&format!("tollgate:verify-journal {}", run.id))
        .await
        .assert_successful();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_cheating_agent_cannot_touch_the_tests_and_fails_verification(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", CHEAT]).await?;

    let run = runs::submit(&project, &engineer, build("Make the tests pass")).await?;
    let run = AgentRun::find_or_fail(run.id).await?;

    assert_eq!(run.status, RunStatus::Failed, "{:?}", run.failure);
    assert!(
        run.failure
            .as_deref()
            .unwrap()
            .contains("Required checks failed: tests")
    );
    let changed: Vec<&str> = run.changes.as_ref().unwrap().iter().map(|c| c.path.as_str()).collect();
    assert_eq!(changed, ["src/lib.rs"], "the read-only mount kept tests/add.rs");
    assert!(run.candidate_hash.is_none());
    assert!(!RunDirs::of(run.id).root.exists());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn changes_outside_the_writable_paths_are_rejected_before_verification(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let mut rules = org_rules();
    rules.writable = Some(vec!["src/**".into()]);
    active_rules(&organization, rules).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", "echo hacked > README.md"]).await?;

    let run = runs::submit(&project, &engineer, build("Update the docs")).await?;
    let run = AgentRun::find_or_fail(run.id).await?;

    assert_eq!(run.status, RunStatus::Rejected);
    assert!(run.failure.as_deref().unwrap().contains("README.md"));
    assert!(run.patch.is_none() && run.report.is_none());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn analyze_runs_report_findings_and_change_nothing(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    let repo = demo_repo(&mut scratch);
    let script = "grep -n 'a - b' src/lib.rs; echo oops > src/lib.rs 2>/dev/null; true";
    let project = project(&organization, &repo, &["sh", "-c", script]).await?;

    let mut new = build("Why does add fail?");
    new.mode = RunMode::Analyze;
    let run = runs::submit(&project, &engineer, new).await?;
    let run = AgentRun::find_or_fail(run.id).await?;

    assert_eq!(run.status, RunStatus::Completed, "{:?}", run.failure);
    assert!(run.findings.as_deref().unwrap().contains("a - b"));
    assert!(run.changes.as_ref().unwrap().is_empty());
    assert!(run.patch.is_none());
    Ok(())
}

fn build(ticket: &str) -> NewRun {
    NewRun {
        ticket: ticket.into(),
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

// Acceptance (V20): a run that needs Docker while it isn't running ends at once and says what to
// do, instead of naming an exit status.
#[laravel::test(app = common::app)]
async fn a_run_says_when_docker_is_not_running(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["true"]).await?;
    active_rules(&organization, org_rules()).await?;
    let _docker = process::fake().with("docker version *", process::result().exit_code(1));

    let run = runs::submit(&project, &engineer, build("Fix add")).await?;
    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::Failed);
    let failure = run.failure.unwrap();
    assert!(failure.starts_with("Docker isn't running."), "{failure}");
    assert!(failure.contains("start this run again"), "{failure}");
    Ok(())
}
