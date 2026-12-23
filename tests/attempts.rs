//! Declining a change waiting for approval, or sending it back to its agent with notes
//! for another attempt (V5).

mod common;

use app::actions::runs::{self, RunDirs, approval_token};
use app::actions::tokens;
use app::models::{AgentRun, Approval, ReviewDocument, Role, RunEvent, RunMode, RunStatus, Scope};
use app::workflows::RunAgent;
use laravel::model::{create, update};
use laravel::testing::TestRun;
use laravel::testing::prelude::*;
use laravel::workflow;

use common::{Scratch, awaiting_approval, member};

/// The run's workflow, stubbed up to the point where it waits for approval of `candidate`.
async fn waiting_workflow(app: &Application, run: &AgentRun, candidate: &str) -> TestRun {
    app.workflow(RunAgent {
        agent_run_id: run.id,
        mode: RunMode::Build,
        on_workers: false,
        on_own_computer: false,
    })
    .with_step("seal", ())
    .with_step("agent", true)
    .with_step("inspect", true)
    .with_step("verify", true)
    .with_step("candidate", candidate.to_string())
    .await
}

#[laravel::test(app = common::app)]
async fn a_declined_change_ends_the_run_with_who_and_why_and_is_never_delivered(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let reviewer = member(&fixture.organization, Role::Engineer).await?;
    let workflow = waiting_workflow(&app, &fixture.run, &fixture.candidate).await;
    workflow.assert_waiting_for(approval_token(fixture.run.id, &fixture.candidate));

    app.get(format!("/runs/{}", fixture.run.id))
        .acting_as(&reviewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("canDecline", true);

    app.post(format!("/runs/{}/decline", fixture.run.id))
        .acting_as(&reviewer)
        .form([("reason", "It changes the rounding everywhere, not only in invoices.")])
        .await
        .assert_redirect()
        .assert_valid(&["reason"]);

    workflow
        .advance()
        .await
        .assert_step_not_ran("deliver")
        .assert_completed();

    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Declined);
    assert_eq!(
        run.failure.as_deref(),
        Some("It changes the rounding everywhere, not only in invoices.")
    );
    assert!(!RunDirs::of(run.id).root.exists(), "run files are cleaned up");

    let declined = RunEvent::first_where(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq("declined"))
        .await?
        .expect("the journal records the decline");
    let declined: serde_json::Value = serde_json::from_str(&declined.payload)?;
    assert_eq!(declined["by"], format!("user:{}", reviewer.id));
    assert_eq!(declined["candidate"], fixture.candidate.as_str());
    assert_eq!(
        declined["reason"],
        "It changes the rounding everywhere, not only in invoices."
    );

    app.get(format!("/runs/{}", run.id))
        .acting_as(&reviewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("canDecline", false)
        .equals("canApprove", false)
        .equals("declined.by", reviewer.name.as_str());

    // A declined change can't be approved afterwards, from an old page or otherwise.
    app.post(format!("/runs/{}/approval", run.id))
        .acting_as(&reviewer)
        .form([("code", fixture.code.as_str())])
        .await
        .assert_status(409);
    assert_eq!(Approval::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn declining_needs_a_reason(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;

    app.post(format!("/runs/{}/decline", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("reason", "  ")])
        .await
        .assert_invalid(&["reason"]);

    assert_eq!(
        AgentRun::find_or_fail(fixture.run.id).await?.status,
        RunStatus::AwaitingApproval
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_people_who_may_approve_can_decline_and_never_with_an_api_token(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let viewer = member(&fixture.organization, Role::Viewer).await?;
    let outsider = app::models::User::factory().create().await?;
    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;
    let (_, token) = tokens::issue(&chief, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns]).await?;
    let path = format!("/runs/{}/decline", fixture.run.id);
    let reason = [("reason", "No.")];

    app.post(&path).acting_as(&viewer).form(reason).await.assert_forbidden();
    app.post(&path)
        .acting_as(&outsider)
        .form(reason)
        .await
        .assert_not_found();
    app.post(&path).form(reason).await.assert_redirect_to("/login");
    app.post(&path).token(&token).form(reason).await.assert_forbidden();
    app.post(format!("/api/runs/{}/decline", fixture.run.id))
        .token(&token)
        .form(reason)
        .await
        .assert_client_error();

    assert_eq!(
        AgentRun::find_or_fail(fixture.run.id).await?.status,
        RunStatus::AwaitingApproval
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_requester_can_withdraw_their_change_even_where_someone_else_must_approve_it(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let mut rules = common::org_rules();
    rules.requester_may_approve = None;
    let fixture = common::awaiting_approval_under(&mut scratch, rules).await?;
    let workflow = waiting_workflow(&app, &fixture.run, &fixture.candidate).await;

    app.post(format!("/runs/{}/decline", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("reason", "I asked for the wrong thing.")])
        .await
        .assert_redirect();

    workflow
        .advance()
        .await
        .assert_step_not_ran("deliver")
        .assert_completed();
    assert_eq!(
        AgentRun::find_or_fail(fixture.run.id).await?.status,
        RunStatus::Declined
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_a_change_waiting_for_approval_can_be_declined(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;

    // Nothing is waiting on this candidate: no workflow ever started.
    app.post(format!("/runs/{}/decline", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("reason", "Too late.")])
        .await
        .assert_status(409);

    let mut run = AgentRun::find_or_fail(fixture.run.id).await?;
    laravel::model::update!(run {
        status: RunStatus::Delivered
    })
    .await?;
    app.post(format!("/runs/{}/decline", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("reason", "Too late.")])
        .await
        .assert_status(409);

    assert_eq!(
        AgentRun::find_or_fail(fixture.run.id).await?.status,
        RunStatus::Delivered
    );
    assert!(
        RunEvent::first_where(RunEvent::agent_run_id.eq(fixture.run.id) & RunEvent::kind.eq("declined"))
            .await?
            .is_none()
    );
    Ok(())
}

const NOTES: &str = "Round half to even, as the ledger does.";

/// The journal entry of `kind` on `run`, as JSON.
async fn journal_entry(run: &AgentRun, kind: &str) -> laravel::Result<Option<serde_json::Value>> {
    let event = RunEvent::first_where(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq(kind)).await?;
    Ok(match event {
        Some(event) => Some(serde_json::from_str(&event.payload)?),
        None => None,
    })
}

#[laravel::test(app = common::app)]
async fn sending_a_change_back_starts_its_next_attempt_from_the_same_seal_with_the_notes(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let reviewer = member(&fixture.organization, Role::Engineer).await?;
    let workflow = waiting_workflow(&app, &fixture.run, &fixture.candidate).await;

    app.get(format!("/runs/{}", fixture.run.id))
        .acting_as(&reviewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("canSendBack", true)
        .equals("attempts.max", 3)
        .has_count("attempts.list", 1);

    let workflows = workflow::fake();
    app.post(format!("/runs/{}/send-back", fixture.run.id))
        .acting_as(&reviewer)
        .form([("notes", NOTES)])
        .await
        .assert_redirect()
        .assert_valid(&["notes"]);

    workflow
        .advance()
        .await
        .assert_step_not_ran("deliver")
        .assert_completed();

    let first = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(first.status, RunStatus::SentBack);
    assert!(
        !RunDirs::of(first.id).root.exists(),
        "the first attempt's files are cleaned up"
    );

    let next = AgentRun::first_where(AgentRun::previous_run_id.eq(first.id))
        .await?
        .expect("sending back starts the next attempt");
    assert_eq!(next.attempt, 2);
    assert_eq!(next.notes.as_deref(), Some(NOTES));
    assert_eq!(next.status, RunStatus::Queued);
    assert_eq!(next.requested_by_id, first.requested_by_id);
    assert_eq!(
        (next.ticket.as_str(), next.base_ref.as_str(), next.agent.as_str()),
        (first.ticket.as_str(), first.base_ref.as_str(), first.agent.as_str())
    );
    workflows.assert_started_where::<RunAgent>(|run| run.agent_run_id == next.id);

    let sent_back = journal_entry(&first, "sent_back")
        .await?
        .expect("the journal records it");
    assert_eq!(sent_back["by"], format!("user:{}", reviewer.id));
    assert_eq!(sent_back["candidate"], fixture.candidate.as_str());
    assert_eq!(sent_back["notes"], NOTES);
    assert_eq!(sent_back["next"], next.id);
    let submitted = journal_entry(&next, "run.submitted")
        .await?
        .expect("the next attempt is journaled");
    assert_eq!(submitted["attempt"]["number"], 2);
    assert_eq!(submitted["attempt"]["previous"], first.id);

    // The same seal, and the notes in the agent's task.
    runs::seal(next.id).await?;
    let mut next = AgentRun::find_or_fail(next.id).await?;
    assert_eq!(next.base_commit, first.base_commit);
    assert_eq!(next.seal_hash, first.seal_hash);
    let job = runs::agent_job(&mut next, Vec::new()).await?.expect("the agent's job");
    assert!(job.ticket.starts_with("Fix add"), "{}", job.ticket);
    assert!(job.ticket.contains(NOTES), "{}", job.ticket);

    // The list shows the change once, at its latest attempt; its page shows every attempt.
    app.get("/runs")
        .acting_as(&reviewer)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("runs", 1)
        .equals("runs.0.id", next.id);
    app.get(format!("/runs/{}", next.id))
        .acting_as(&reviewer)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("attempts.list", 2)
        .equals("attempts.list.0.id", first.id)
        .equals("attempts.list.0.status", "sent_back")
        .equals("attempts.list.1.id", next.id)
        .equals("attempts.list.1.notes", NOTES)
        .equals("attempts.list.1.by", reviewer.name.as_str());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_next_attempt_is_verified_again_needs_fresh_approvals_and_stops_at_the_cap(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let mut rules = common::org_rules();
    rules.review = Some(ReviewDocument {
        approvals: Some(2),
        attempts: Some(2),
        ..ReviewDocument::default()
    });
    let fixture = common::awaiting_approval_under(&mut scratch, rules).await?;
    let approver = member(&fixture.organization, Role::Engineer).await?;
    let reviewer = member(&fixture.organization, Role::Engineer).await?;
    let workflow = waiting_workflow(&app, &fixture.run, &fixture.candidate).await;

    // One of the two approvals the first attempt needs.
    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(&approver)
        .form([("code", fixture.code.as_str())])
        .await
        .assert_redirect();

    let workflows = workflow::fake();
    app.post(format!("/runs/{}/send-back", fixture.run.id))
        .acting_as(&reviewer)
        .form([("notes", NOTES)])
        .await
        .assert_redirect();
    drop(workflows);
    workflow.advance().await.assert_completed();

    // The next attempt is sealed, checked and verified on its own. Its "agent" makes the
    // same change, yet it is a different candidate.
    let next = AgentRun::first_where(AgentRun::previous_run_id.eq(fixture.run.id))
        .await?
        .expect("the next attempt");
    let next = common::verify_fix(next.id).await?;
    let first = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(next.patch_hash, first.patch_hash);
    let candidate = runs::propose_candidate(next.id).await?;
    assert_ne!(candidate, fixture.candidate);
    let next = AgentRun::find_or_fail(next.id).await?;
    assert_eq!(next.status, RunStatus::AwaitingApproval);
    let _waiting = waiting_workflow(&app, &next, &candidate).await;

    // Approvals start from zero: the first attempt's approval and its code don't count.
    app.post(format!("/runs/{}/approval", next.id))
        .acting_as(&approver)
        .form([("code", fixture.code.as_str())])
        .await
        .assert_invalid(&["code"]);
    assert_eq!(
        Approval::query()
            .filter(Approval::agent_run_id.eq(next.id))
            .count()
            .await?,
        0
    );

    // At its cap the change can be approved or declined, but not sent back again.
    app.get(format!("/runs/{}", next.id))
        .acting_as(&reviewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("canSendBack", false)
        .equals("canDecline", true)
        .equals("attempts.max", 2);
    app.post(format!("/runs/{}/send-back", next.id))
        .acting_as(&reviewer)
        .form([("notes", "Once more.")])
        .await
        .assert_invalid(&["notes"]);
    assert_eq!(
        AgentRun::find_or_fail(next.id).await?.status,
        RunStatus::AwaitingApproval
    );
    assert_eq!(
        AgentRun::query()
            .filter(AgentRun::previous_run_id.eq(next.id))
            .count()
            .await?,
        0
    );

    // Its own code approves it.
    let code = runs::confirmation_code(&next).await?;
    assert_ne!(code, fixture.code);
    app.post(format!("/runs/{}/approval", next.id))
        .acting_as(&approver)
        .form([("code", code.as_str())])
        .await
        .assert_redirect()
        .assert_valid(&["code"]);
    assert_eq!(
        Approval::query()
            .filter(Approval::agent_run_id.eq(next.id))
            .count()
            .await?,
        1
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn sending_back_needs_notes(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;

    app.post(format!("/runs/{}/send-back", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("notes", " \n ")])
        .await
        .assert_invalid(&["notes"]);

    assert_eq!(
        AgentRun::find_or_fail(fixture.run.id).await?.status,
        RunStatus::AwaitingApproval
    );
    assert_eq!(AgentRun::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_people_who_may_approve_can_send_back_and_never_with_an_api_token(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let _waiting = waiting_workflow(&app, &fixture.run, &fixture.candidate).await;
    let viewer = member(&fixture.organization, Role::Viewer).await?;
    let outsider = app::models::User::factory().create().await?;
    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;
    let (_, token) = tokens::issue(&chief, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns]).await?;
    let path = format!("/runs/{}/send-back", fixture.run.id);
    let notes = [("notes", NOTES)];

    app.get(format!("/runs/{}", fixture.run.id))
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("canSendBack", false);
    app.post(&path).acting_as(&viewer).form(notes).await.assert_forbidden();
    app.post(&path)
        .acting_as(&outsider)
        .form(notes)
        .await
        .assert_not_found();
    app.post(&path).form(notes).await.assert_redirect_to("/login");
    app.post(&path).token(&token).form(notes).await.assert_forbidden();
    app.post(format!("/api/runs/{}/send-back", fixture.run.id))
        .token(&token)
        .form(notes)
        .await
        .assert_client_error();

    assert_eq!(
        AgentRun::find_or_fail(fixture.run.id).await?.status,
        RunStatus::AwaitingApproval
    );
    assert_eq!(AgentRun::query().count().await?, 1);
    Ok(())
}

// Acceptance (V20): the page has the last attempt's change to compare with, skips one that
// made none, and compares nothing that starts from another source.
#[laravel::test(app = common::app)]
async fn the_next_attempt_is_shown_beside_the_last_one_that_made_a_change(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let first = AgentRun::find_or_fail(fixture.run.id).await?;
    let page = async |run: &AgentRun| {
        app.get(format!("/runs/{}", run.id))
            .acting_as(&fixture.engineer)
            .await
            .assert_ok()
            .assert_inertia()
    };
    page(&first).await.equals("before", serde_json::Value::Null);

    let _waiting = waiting_workflow(&app, &first, &fixture.candidate).await;
    let _workflows = workflow::fake();
    app.post(format!("/runs/{}/send-back", first.id))
        .acting_as(&fixture.engineer)
        .form([("notes", NOTES)])
        .await
        .assert_redirect();
    let next = AgentRun::first_where(AgentRun::previous_run_id.eq(first.id))
        .await?
        .expect("the next attempt");
    // It has nothing to compare yet.
    page(&next).await.equals("before", serde_json::Value::Null);
    let next = common::verify_fix(next.id).await?;
    page(&next)
        .await
        .equals("before.number", 1)
        .equals("before.hash", first.patch_hash.as_deref())
        .equals("before.patch", first.patch_text());

    // An attempt that failed before it made a change is passed over.
    let empty = create!(AgentRun {
        previous_run_id: next.id,
        attempt: 3,
        patch: None,
        patch_hash: None,
        ..next.replicate()
    })
    .await?;
    let mut third = create!(AgentRun {
        previous_run_id: empty.id,
        attempt: 4,
        ..next.replicate()
    })
    .await?;
    page(&third).await.equals("before.hash", next.patch_hash.as_deref());

    update!(third {
        base_commit: "0".repeat(40)
    })
    .await?;
    page(&third).await.equals("before", serde_json::Value::Null);
    Ok(())
}
