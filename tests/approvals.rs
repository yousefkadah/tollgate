mod common;

use app::actions::runs::{self, approval_token};
use app::models::{AgentRun, Approval, RunEvent, RunMode, RunStatus};
use app::workflows::RunAgent;
use laravel::testing::prelude::*;

use common::{Scratch, awaiting_approval};

#[laravel::test(app = common::app)]
async fn a_wrong_confirmation_code_is_rejected_and_a_correct_one_resumes_the_workflow(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let token = approval_token(fixture.run.id, &fixture.candidate);

    let workflow = app
        .workflow(RunAgent {
            agent_run_id: fixture.run.id,
            mode: RunMode::Build,
            on_workers: false,
            on_own_computer: false,
        })
        .with_step("seal", ())
        .with_step("agent", true)
        .with_step("inspect", true)
        .with_step("verify", true)
        .with_step("candidate", fixture.candidate.clone())
        .await;
    workflow.assert_waiting_for(&token);

    app.get(format!("/runs/{}", fixture.run.id))
        .acting_as(&fixture.engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Runs/Show")
        .equals("code", fixture.code.as_str())
        .equals("canApprove", true);

    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("code", "0000-0000")])
        .await
        .assert_invalid(&["code"]);
    assert_eq!(Approval::query().count().await?, 0);
    workflow.assert_waiting_for(&token);

    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("code", fixture.code.to_uppercase().as_str())])
        .await
        .assert_redirect()
        .assert_valid(&["code"]);

    workflow.advance().await.assert_step_ran("deliver").assert_completed();

    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Delivered);
    let approval = Approval::first_where(Approval::agent_run_id.eq(run.id)).await?.unwrap();
    assert_eq!(approval.candidate_hash, fixture.candidate);
    assert_eq!(approval.approver_id, fixture.engineer.id);
    let delivered = std::fs::read(runs::RunDirs::delivered_patch(run.id))?;
    assert_eq!(Some(delivered), run.patch);
    assert!(!runs::RunDirs::of(run.id).root.exists(), "run files are cleaned up");

    let kinds: Vec<String> = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id))
        .order_by(RunEvent::seq.asc())
        .pluck(RunEvent::kind)
        .await?;
    assert!(
        kinds.ends_with(&["approved", "delivered", "evidence.issued"].map(String::from)),
        "{kinds:?}"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn delivery_rebuilds_the_candidate_and_refuses_a_patch_changed_after_approval(
    _app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let approval = laravel::model::create!(Approval {
        agent_run_id: fixture.run.id,
        approver_id: fixture.engineer.id,
        candidate_hash: fixture.candidate.as_str(),
        created_at: laravel::now(),
    })
    .await?;

    common::tamper_with_patch(&fixture.run).await?;
    assert!(!runs::deliver(fixture.run.id, approval.id).await?);

    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Blocked);
    assert!(!runs::RunDirs::delivered_patch(run.id).exists());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn people_who_may_not_approve_cannot(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let viewer = common::member(&fixture.organization, app::models::Role::Viewer).await?;
    let outsider = app::models::User::factory().create().await?;

    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(&viewer)
        .form([("code", fixture.code.as_str())])
        .await
        .assert_forbidden();
    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(&outsider)
        .form([("code", fixture.code.as_str())])
        .await
        .assert_not_found();
    app.post(format!("/runs/{}/approval", fixture.run.id))
        .form([("code", fixture.code.as_str())])
        .await
        .assert_redirect_to("/login");

    assert_eq!(Approval::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_requester_cannot_approve_their_own_change_unless_the_rules_allow_it(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let mut rules = common::org_rules();
    rules.requester_may_approve = None;
    let fixture = common::awaiting_approval_under(&mut scratch, rules).await?;
    let colleague = common::member(&fixture.organization, app::models::Role::Engineer).await?;
    let workflow = app
        .workflow(RunAgent {
            agent_run_id: fixture.run.id,
            mode: RunMode::Build,
            on_workers: false,
            on_own_computer: false,
        })
        .with_step("seal", ())
        .with_step("agent", true)
        .with_step("inspect", true)
        .with_step("verify", true)
        .with_step("candidate", fixture.candidate.clone())
        .await;

    app.get(format!("/runs/{}", fixture.run.id))
        .acting_as(&fixture.engineer)
        .await
        .assert_inertia()
        .equals("canApprove", false);
    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("code", fixture.code.as_str())])
        .await
        .assert_forbidden();
    assert_eq!(Approval::query().count().await?, 0);

    app.get(format!("/runs/{}", fixture.run.id))
        .acting_as(&colleague)
        .await
        .assert_inertia()
        .equals("canApprove", true);
    workflow.assert_waiting_for(approval_token(fixture.run.id, &fixture.candidate));
    Ok(())
}
