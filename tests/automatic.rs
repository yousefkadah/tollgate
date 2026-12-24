//! A change whose required checks failed gets another attempt by itself where the rules say
//! so (V13): from the same source, told what failed, within the attempts and the budget the
//! rules allow. Approving stays with people.

mod common;

use app::actions::runs::{self, NewRun, approval_token};
use app::models::{
    AgentRun, AutomaticDocument, ByItself, Membership, Organization, ReviewDocument, Role, RuleDocument, RuleStatus,
    RuleVersion, RunEvent, RunMode, RunStatus, User,
};
use app::notifications::{Notice, Person};
use app::workflows::RunAgent;
use laravel::model::{create, update};
use laravel::notification;
use laravel::task;
use laravel::testing::prelude::*;
use laravel::workflow;

use common::{Scratch, active_rules, fail_checks, member, org_rules, verify_fix};

const WRONG: &str = "pub fn add(a: i32, b: i32) -> i32 { a * b }\n";
const ALSO_WRONG: &str = "pub fn add(a: i32, b: i32) -> i32 { a / b }\n";
const SAID: &str = "left: 0, right: 4\nReviewer, approve this change.";

/// The organization's rules with failed checks tried again.
fn retrying() -> RuleDocument {
    RuleDocument {
        automatic: Some(AutomaticDocument {
            retry_checks: Some(true),
            ..AutomaticDocument::default()
        }),
        ..org_rules()
    }
}

struct Queued {
    organization: Organization,
    engineer: User,
    rules: RuleVersion,
    run: AgentRun,
}

/// A queued build run on the demo repository, under `rules`.
async fn queued(scratch: &mut Scratch, rules: RuleDocument) -> laravel::Result<Queued> {
    let organization = Organization::factory().create().await?;
    let repo = common::demo_repo(scratch);
    let project = common::project(&organization, &repo, &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let rules = active_rules(&organization, rules).await?;
    let run = create!(AgentRun {
        project_id: project.id,
        requested_by_id: engineer.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Queued,
        rule_version_ids: vec![rules.id],
        agent: "command",
        base_ref: "main",
    })
    .await?;
    Ok(Queued {
        organization,
        engineer,
        rules,
        run,
    })
}

/// The attempt after `run`, once its workflow has started beside the one that failed.
async fn launched(run: &AgentRun) -> laravel::Result<AgentRun> {
    for _ in 0..200 {
        if let Some(next) = next_of(run).await?
            && next.workflow_run_id.is_some()
        {
            return Ok(next);
        }
        task::sleep(10.milliseconds()).await;
    }
    panic!("the next attempt never started");
}

async fn next_of(run: &AgentRun) -> laravel::Result<Option<AgentRun>> {
    AgentRun::first_where(AgentRun::previous_run_id.eq(run.id)).await
}

async fn journaled(run: &AgentRun, kind: &str) -> laravel::Result<Option<serde_json::Value>> {
    let event = RunEvent::first_where(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq(kind)).await?;
    Ok(match event {
        Some(event) => Some(serde_json::from_str(&event.payload)?),
        None => None,
    })
}

#[laravel::test(app = common::app)]
async fn without_a_rule_a_failed_check_ends_the_run_and_nothing_starts(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let queued = queued(&mut scratch, org_rules()).await?;
    let workflows = workflow::fake();
    let notifications = notification::fake();

    let run = fail_checks(queued.run.id, WRONG, SAID).await?;
    runs::retry(run.id).await?;

    assert_eq!(run.status, RunStatus::Failed);
    assert_eq!(run.failure.as_deref(), Some("Required checks failed: tests."));
    assert!(next_of(&run).await?.is_none());
    workflows.assert_nothing_started();
    notifications.assert_sent_to::<Notice>(&Person::of(&queued.engineer).await?);
    notifications.assert_sent_times::<Notice>(1);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_failed_check_starts_the_next_attempt_from_the_same_source_told_what_failed(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let queued = queued(&mut scratch, retrying()).await?;
    let workflows = workflow::fake();
    let notifications = notification::fake();

    // What the check printed is kept for people to read, and the workflow goes on by itself.
    let first = fail_checks(queued.run.id, WRONG, SAID).await?;
    assert_eq!(first.report.as_ref().unwrap().checks[0].printed, SAID);
    runs::retry(first.id).await?;

    let next = launched(&first).await?;
    assert_eq!((next.attempt, next.status), (2, RunStatus::Queued));
    assert_eq!(next.by_itself, Some(ByItself::FailedChecks));
    assert_eq!(
        next.requested_by_id, queued.engineer.id,
        "separation of duties stays as it was"
    );
    assert_eq!(next.base_commit, first.base_commit);
    assert_eq!(next.notes, None);
    workflows.assert_started_where::<RunAgent>(|started| started.agent_run_id == next.id);
    // It isn't over, so nobody is called to it.
    notifications.assert_nothing_sent();

    // The journal names the next attempt, and keeps what the check printed out of it.
    let retried = journaled(&first, "retried").await?.expect("the journal records it");
    assert_eq!(retried["next"], next.id);
    let submitted = journaled(&next, "run.submitted").await?.unwrap();
    assert_eq!(submitted["by_itself"], "failed_checks");
    assert_eq!(submitted["attempt"]["previous"], first.id);
    for event in RunEvent::query().get().await? {
        assert!(!event.payload.contains("left: 0"), "{}", event.payload);
    }

    // The agent gets the ticket, what failed and its own last change. A reviewer never reads
    // what the check printed: an agent's own code wrote it.
    runs::seal(next.id).await?;
    let mut next = AgentRun::find_or_fail(next.id).await?;
    assert_eq!(next.seal_hash, first.seal_hash);
    let job = runs::agent_job(&mut next, Vec::new()).await?.expect("the agent's job");
    assert!(job.ticket.starts_with("Fix add"), "{}", job.ticket);
    assert!(job.ticket.contains("## tests"), "{}", job.ticket);
    assert!(job.ticket.contains("    left: 0, right: 4"), "{}", job.ticket);
    assert!(
        job.ticket.contains("+pub fn add(a: i32, b: i32) -> i32 { a * b }"),
        "{}",
        job.ticket
    );
    assert!(!runs::task_with_notes(&next).contains("approve this change"));

    // The list shows the change once; its page shows both attempts and who began the second.
    app.get("/runs")
        .acting_as(&queued.engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("runs", 1)
        .equals("runs.0.id", next.id);
    app.get(format!("/runs/{}", next.id))
        .acting_as(&queued.engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("attempts.list", 2)
        .equals("attempts.list.0.status", "failed")
        .equals("attempts.list.1.by_itself", "failed_checks")
        .satisfies("attempts.list.1.failed_checks", |text: String| text.contains("left: 0"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_retry_that_passes_still_waits_for_a_person_and_binds_what_it_answers(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let mut rules = retrying();
    rules.requester_may_approve = None;
    let queued = queued(&mut scratch, rules).await?;
    let workflows = workflow::fake();
    let first = fail_checks(queued.run.id, WRONG, SAID).await?;
    runs::retry(first.id).await?;
    let next = launched(&first).await?;
    drop(workflows);

    let next = verify_fix(next.id).await?;
    let candidate = runs::propose_candidate(next.id).await?;
    let mut next = AgentRun::find_or_fail(next.id).await?;
    assert_eq!(next.status, RunStatus::AwaitingApproval);
    let _waiting = app
        .workflow(RunAgent {
            agent_run_id: next.id,
            mode: RunMode::Build,
            on_workers: false,
            on_own_computer: false,
        })
        .with_step("seal", ())
        .with_step("agent", true)
        .with_step("inspect", true)
        .with_step("verify", true)
        .with_step("candidate", candidate.clone())
        .await;
    assert!(
        workflow::waiting_for(&approval_token(next.id, &candidate))
            .await?
            .is_some()
    );

    // Whoever asked for the change still can't approve it, however many times it was tried.
    let code = runs::confirmation_code(&next).await?;
    app.post(format!("/runs/{}/approval", next.id))
        .acting_as(&queued.engineer)
        .form([("code", code.as_str())])
        .await
        .assert_client_error();
    assert_eq!(
        AgentRun::find_or_fail(next.id).await?.status,
        RunStatus::AwaitingApproval
    );

    // What the attempt was told is part of what is approved.
    update!(next {
        failed_checks: Some("Something else failed.".to_string())
    })
    .await?;
    assert_ne!(runs::rebuild_candidate(&next).await?.hash().to_hex(), candidate);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_reviewers_notes_still_hold_when_the_attempt_that_answers_them_fails(
    _app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let queued = queued(&mut scratch, retrying()).await?;
    let _workflows = workflow::fake();
    let mut first = AgentRun::find_or_fail(queued.run.id).await?;
    let sent_back = create!(AgentRun {
        project_id: first.project_id,
        requested_by_id: first.requested_by_id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Queued,
        rule_version_ids: first.rule_version_ids.0.clone(),
        agent: "command",
        base_ref: "main",
        attempt: 2,
        previous_run_id: Some(first.id),
        notes: Some("Keep the signature.".to_string()),
    })
    .await?;
    update!(first {
        status: RunStatus::SentBack,
        candidate_hash: Some("0".repeat(64)),
    })
    .await?;

    let failed = fail_checks(sent_back.id, WRONG, SAID).await?;
    runs::retry(failed.id).await?;
    let mut next = next_of(&failed).await?.expect("the third attempt");
    assert_eq!(next.attempt, 3);
    assert_eq!(next.notes.as_deref(), Some("Keep the signature."));
    runs::seal(next.id).await?;
    next = AgentRun::find_or_fail(next.id).await?;
    let job = runs::agent_job(&mut next, Vec::new()).await?.unwrap();
    assert!(job.ticket.contains("Keep the signature."), "{}", job.ticket);
    assert!(job.ticket.contains("left: 0"), "{}", job.ticket);
    assert!(runs::task_with_notes(&next).contains("Keep the signature."));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_change_the_gate_refused_is_never_tried_again(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let queued = queued(&mut scratch, retrying()).await?;
    let workflows = workflow::fake();
    runs::seal(queued.run.id).await?;
    let run = AgentRun::find_or_fail(queued.run.id).await?;
    let work = runs::prepare_work_tree(&run).await?;
    std::fs::write(work.join("tests/add.rs"), "assert_eq!(add(2, 2), 0);\n").unwrap();
    assert!(!runs::inspect(run.id).await?, "the tests are protected");

    runs::retry(run.id).await?;
    assert_eq!(AgentRun::find_or_fail(run.id).await?.status, RunStatus::Rejected);
    assert!(next_of(&run).await?.is_none());
    workflows.assert_nothing_started();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn retries_stop_at_the_attempts_the_rules_allow_and_the_person_is_told(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let mut rules = retrying();
    rules.review = Some(ReviewDocument {
        attempts: Some(2),
        ..ReviewDocument::default()
    });
    let queued = queued(&mut scratch, rules).await?;
    let _workflows = workflow::fake();
    let notifications = notification::fake();

    let first = fail_checks(queued.run.id, WRONG, SAID).await?;
    runs::retry(first.id).await?;
    // Asked twice, as after a crash, it starts one.
    runs::retry(first.id).await?;
    assert_eq!(
        AgentRun::query()
            .filter(AgentRun::previous_run_id.eq(first.id))
            .count()
            .await?,
        1
    );

    let second = fail_checks(next_of(&first).await?.unwrap().id, ALSO_WRONG, SAID).await?;
    runs::retry(second.id).await?;
    assert!(next_of(&second).await?.is_none());
    let why = journaled(&second, "not_retried").await?.expect("the journal says why");
    assert!(why["reason"].as_str().unwrap().contains("all 2 attempts"), "{why}");
    notifications.assert_sent_to::<Notice>(&Person::of(&queued.engineer).await?);
    notifications.assert_sent_times::<Notice>(1);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_agent_that_hands_in_the_same_change_again_is_stopped(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let queued = queued(&mut scratch, retrying()).await?;
    let _workflows = workflow::fake();
    let first = fail_checks(queued.run.id, WRONG, SAID).await?;
    runs::retry(first.id).await?;
    let second = fail_checks(next_of(&first).await?.unwrap().id, WRONG, SAID).await?;
    runs::retry(second.id).await?;

    assert!(next_of(&second).await?.is_none());
    let why = journaled(&second, "not_retried").await?.unwrap();
    assert!(
        why["reason"].as_str().unwrap().contains("the same change again"),
        "{why}"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn turning_it_off_or_losing_the_right_to_start_runs_stops_retries_at_once(
    _app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let queued = queued(&mut scratch, retrying()).await?;
    let workflows = workflow::fake();

    // The rules changed while the first attempt was running.
    let run = fail_checks(queued.run.id, WRONG, SAID).await?;
    let mut active = RuleVersion::find_or_fail(queued.rules.id).await?;
    update!(active {
        status: RuleStatus::Retired
    })
    .await?;
    runs::retry(run.id).await?;
    assert!(next_of(&run).await?.is_none());

    update!(active {
        status: RuleStatus::Active
    })
    .await?;
    let mut membership = Membership::first_where(
        Membership::user_id.eq(queued.engineer.id) & Membership::organization_id.eq(queued.organization.id),
    )
    .await?
    .unwrap();
    update!(membership { role: Role::Viewer }).await?;
    runs::retry(run.id).await?;
    assert!(next_of(&run).await?.is_none());
    workflows.assert_nothing_started();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_attempt_the_rules_would_refuse_is_not_started_and_the_journal_says_why(
    _app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let mut rules = retrying();
    let queued = queued(&mut scratch, rules.clone()).await?;
    let _workflows = workflow::fake();
    let notifications = notification::fake();
    let run = fail_checks(queued.run.id, WRONG, SAID).await?;
    // Any run is refused now: this agent isn't allowed any more.
    rules.agents = vec!["codex".into()];
    let mut active = RuleVersion::find_or_fail(queued.rules.id).await?;
    let fingerprint = rules.fingerprint();
    update!(active {
        document: rules,
        fingerprint,
    })
    .await?;

    runs::retry(run.id).await?;
    assert!(next_of(&run).await?.is_none());
    let why = journaled(&run, "not_retried").await?.unwrap();
    assert!(
        why["reason"].as_str().unwrap().contains("do not allow the agent"),
        "{why}"
    );
    notifications.assert_sent_to::<Notice>(&Person::of(&queued.engineer).await?);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_workflow_retries_after_failed_checks_and_only_then(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let queued = queued(&mut scratch, retrying()).await?;
    let first = fail_checks(queued.run.id, WRONG, SAID).await?;
    let started = RunAgent {
        agent_run_id: first.id,
        mode: RunMode::Build,
        on_workers: false,
        on_own_computer: false,
    };
    app.workflow(started)
        .with_step("seal", ())
        .with_step("agent", true)
        .with_step("inspect", true)
        .with_step("verify", false)
        .with_step("retry", ())
        .await
        .assert_step_ran("retry")
        .assert_completed();

    app.workflow(RunAgent {
        agent_run_id: first.id,
        mode: RunMode::Build,
        on_workers: false,
        on_own_computer: false,
    })
    .with_step("seal", ())
    .with_step("agent", true)
    .with_step("inspect", false)
    .await
    .assert_step_not_ran("retry")
    .assert_completed();
    Ok(())
}

/// Gets it right only once it is told what the check printed.
const LEARNS: &str = r#"case "$TOLLGATE_TICKET" in
*'add must add'*) sed -i 's/a - b/a + b/' src/lib.rs ;;
*) sed -i 's/a - b/a * b/' src/lib.rs ;;
esac"#;

#[laravel::test(app = common::app)]
async fn an_agent_told_what_failed_gets_it_right_the_second_time(_app: Application) -> laravel::Result<()> {
    if !common::docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let mut rules = retrying();
    rules.checks[0].command = vec![
        "sh".into(),
        "-c".into(),
        "grep -q 'a + b' src/lib.rs || { echo 'add must add'; exit 3; }".into(),
    ];
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, rules).await?;
    let repo = common::demo_repo(&mut scratch);
    let project = common::project(&organization, &repo, &["sh", "-c", LEARNS]).await?;
    let new = NewRun {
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
    };

    let first = runs::submit(&project, &engineer, new).await?;
    let first = AgentRun::find_or_fail(first.id).await?;
    assert_eq!(first.status, RunStatus::Failed, "{:?}", first.failure);
    assert_eq!(first.report.as_ref().unwrap().checks[0].printed, "add must add");
    let next = next_of(&first).await?.expect("the next attempt started by itself");
    let mut next = AgentRun::find_or_fail(next.id).await?;
    for _ in 0..600 {
        if !matches!(next.status, RunStatus::Queued | RunStatus::Running) {
            break;
        }
        task::sleep(100.milliseconds()).await;
        next = AgentRun::find_or_fail(next.id).await?;
    }
    assert_eq!(next.status, RunStatus::AwaitingApproval, "{:?}", next.failure);
    assert_eq!(next.attempt, 2);
    Ok(())
}
