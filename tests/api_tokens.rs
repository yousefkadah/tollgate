mod common;

use app::actions::tokens;
use app::models::{Approval, Integration, Provider, Role, RuleStatus, RuleVersion, RunStatus, Scope};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::workflow;

use common::{Scratch, awaiting_approval, member};

#[laravel::test(app = common::app)]
async fn an_api_token_cannot_approve_change_rules_or_read_integration_tokens(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;
    let (_, token) = tokens::issue(&chief, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns]).await?;

    let pending = app::actions::rules::propose(
        &app::models::RuleSet::find_or_fail(
            RuleVersion::find_or_fail(fixture.run.rule_version_ids[0])
                .await?
                .rule_set_id,
        )
        .await?,
        &member(&fixture.organization, Role::ChiefEngineer).await?,
        common::org_rules(),
        false,
    )
    .await?;
    create!(Integration {
        organization_id: fixture.organization.id,
        provider: Provider::Github,
        settings: json!({ "url": "https://github.com" }),
        token: "ghp_never_shown_to_anyone",
    })
    .await?;

    app.post(format!("/runs/{}/approval", fixture.run.id))
        .token(&token)
        .form([("code", fixture.code.as_str())])
        .await
        .assert_forbidden();
    app.post(format!("/rule-versions/{}/approval", pending.id))
        .token(&token)
        .await
        .assert_forbidden();
    app.post(format!("/rule-sets/{}/versions", pending.rule_set_id))
        .token(&token)
        .form([("document", "{}")])
        .await
        .assert_forbidden();
    app.get("/integrations").token(&token).await.assert_forbidden();
    app.post("/integrations")
        .token(&token)
        .form([
            ("organization_id", fixture.organization.id.to_string().as_str()),
            ("provider", "github"),
        ])
        .await
        .assert_forbidden();

    for path in [
        format!("/api/runs/{}/approval", fixture.run.id),
        format!("/api/rule-versions/{}/approval", pending.id),
        "/api/integrations".to_string(),
    ] {
        app.post(&path).token(&token).await.assert_client_error();
        app.get(&path).token(&token).await.assert_client_error();
    }

    app.get(format!("/api/runs/{}", fixture.run.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("status", "awaiting_approval")
        .assert_dont_see("ghp_never_shown_to_anyone");

    app.get("/integrations")
        .acting_as(&chief)
        .await
        .assert_ok()
        .assert_dont_see("ghp_never_shown_to_anyone");

    app.assert_database_count("approvals", 0).await;
    assert_eq!(Approval::query().count().await?, 0);
    assert_eq!(
        app::models::AgentRun::find_or_fail(fixture.run.id).await?.status,
        RunStatus::AwaitingApproval
    );
    assert_eq!(RuleVersion::find_or_fail(pending.id).await?.status, RuleStatus::Pending);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_api_token_can_submit_runs_and_read_them_within_its_scopes(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let workflows = workflow::fake();
    let organization = app::models::Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    common::active_rules(&organization, common::org_rules()).await?;
    let repo = common::demo_repo(&mut scratch);
    let project = common::project(&organization, &repo, &["true"]).await?;
    let (_, submit_only) = tokens::issue(&engineer, "ci", vec![Scope::SubmitRuns]).await?;
    let (_, read_only) = tokens::issue(&engineer, "dashboard", vec![Scope::ReadRuns]).await?;

    let submitted = app
        .post("/api/runs")
        .token(&submit_only)
        .json(json!({ "project_id": project.id, "ticket": "Fix add", "mode": "build", "agent": "command" }))
        .await;
    submitted.assert_created().assert_json_path("status", "queued");
    let id = submitted.json()["id"].as_u64().unwrap();
    common::launched().await?;
    workflows.assert_started::<app::workflows::RunAgent>();

    app.get(format!("/api/runs/{id}"))
        .token(&submit_only)
        .await
        .assert_forbidden();
    app.get(format!("/api/runs/{id}")).token(&read_only).await.assert_ok();
    app.post("/api/runs")
        .token(&read_only)
        .json(json!({ "project_id": project.id, "ticket": "Again", "mode": "build", "agent": "command" }))
        .await
        .assert_forbidden();
    app.get(format!("/api/runs/{id}"))
        .token("tg_not_a_real_token")
        .await
        .assert_unauthorized();

    let outsider = app::models::User::factory().create().await?;
    let (_, stranger) = tokens::issue(&outsider, "elsewhere", vec![Scope::ReadRuns]).await?;
    app.get(format!("/api/runs/{id}"))
        .token(&stranger)
        .await
        .assert_not_found();
    Ok(())
}
