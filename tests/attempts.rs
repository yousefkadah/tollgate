//! Declining a change waiting for approval (V5).

mod common;

use app::actions::{runs::approval_token, tokens};
use app::models::{AgentRun, Approval, Role, RunEvent, RunMode, RunStatus, Scope};
use app::workflows::RunAgent;
use laravel::testing::TestRun;
use laravel::testing::prelude::*;

use common::{Scratch, awaiting_approval, member};

/// The run's workflow, stubbed up to the point where it waits for approval of `candidate`.
async fn waiting_workflow(app: &Application, run: &AgentRun, candidate: &str) -> TestRun {
    app.workflow(RunAgent {
        agent_run_id: run.id,
        mode: RunMode::Build,
        on_workers: false,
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
    assert!(
        !app::actions::runs::RunDirs::of(run.id).root.exists(),
        "run files are cleaned up"
    );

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
