mod common;

use app::actions::tokens;
use app::models::{Approval, Integration, Provider, Role, RuleStatus, RuleVersion, RunStatus, Scope};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::workflow;
use serde_json::{Value, json};

use common::{Scratch, awaiting_approval, member};

#[laravel::test(app = common::app)]
async fn an_api_token_cannot_approve_change_rules_or_read_integration_tokens(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;
    let (_, token) = tokens::issue(&chief, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns], 30).await?;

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
    let (_, submit_only) = tokens::issue(&engineer, "ci", vec![Scope::SubmitRuns], 30).await?;
    let (_, read_only) = tokens::issue(&engineer, "dashboard", vec![Scope::ReadRuns], 30).await?;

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
    let (_, stranger) = tokens::issue(&outsider, "elsewhere", vec![Scope::ReadRuns], 30).await?;
    app.get(format!("/api/runs/{id}"))
        .token(&stranger)
        .await
        .assert_not_found();
    Ok(())
}

/// How the API answers `token` for a run that isn't there: not found while the token works.
async fn works(app: &Application, token: &str) -> bool {
    app.get("/api/runs/1").token(token).await.status().as_u16() == 404
}

#[laravel::test(app = common::app)]
async fn a_token_ends_on_its_date(app: Application) -> laravel::Result<()> {
    let organization = app::models::Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let made = app
        .post("/api-tokens")
        .acting_as(&engineer)
        .form([("name", "nightly"), ("days", "30")])
        .await;
    made.assert_redirect_to("/you");
    let token = std::cell::RefCell::new(String::new());
    made.assert_session_where("new_token", |shown: Value| {
        *token.borrow_mut() = shown["token"].as_str().unwrap_or_default().to_string();
        true
    });
    let token = token.into_inner();
    assert!(works(&app, &token).await);
    app.post("/api/runs")
        .token(&token)
        .json(json!({ "project_id": 1, "ticket": "Fix add", "mode": "build", "agent": "command" }))
        .await
        .assert_forbidden();

    app.travel(29.days());
    assert!(works(&app, &token).await);
    app.travel(1.days());
    assert!(!works(&app, &token).await);

    for days in ["0", "366", "never"] {
        app.post("/api-tokens")
            .acting_as(&engineer)
            .form([("name", "for good"), ("days", days)])
            .await
            .assert_invalid(&["days"]);
    }
    // One without an end, as in a database someone changed, doesn't work.
    let (kept, plain) = tokens::issue(&engineer, "old", vec![Scope::ReadRuns], 30).await?;
    assert!(works(&app, &plain).await);
    laravel::model::update!(app::models::ApiToken::query().filter(app::models::ApiToken::id.eq(kept.id)) {
        expires_at: None::<laravel::time::Timestamp>,
    })
    .await?;
    assert!(!works(&app, &plain).await);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_token_is_cancelled_by_its_owner_or_whoever_is_in_charge(app: Application) -> laravel::Result<()> {
    let organization = app::models::Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let colleague = member(&organization, Role::Engineer).await?;
    let elsewhere = app::models::Organization::factory().create().await?;
    let stranger = member(&elsewhere, Role::ChiefEngineer).await?;
    let (first, plain) = tokens::issue(&engineer, "first", vec![Scope::ReadRuns], 30).await?;
    let (second, other) = tokens::issue(&engineer, "second", vec![Scope::ReadRuns], 30).await?;

    for person in [&colleague, &stranger] {
        app.delete(format!("/api-tokens/{}", first.id))
            .acting_as(person)
            .await
            .assert_not_found();
    }
    // A token can't keep itself or any other alive or end it.
    app.delete(format!("/api-tokens/{}", second.id))
        .token(&plain)
        .await
        .assert_forbidden();
    app.delete(format!("/api-tokens/{}", first.id))
        .acting_as(&engineer)
        .await
        .assert_redirect();
    app.delete(format!("/api-tokens/{}", second.id))
        .acting_as(&chief)
        .await
        .assert_redirect();
    assert!(!works(&app, &plain).await);
    assert!(!works(&app, &other).await);

    let journal = app::models::OrganizationEvent::query().get().await?;
    let kinds: Vec<&str> = journal.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(
        kinds,
        ["token.created", "token.created", "token.cancelled", "token.cancelled"]
    );
    assert!(journal.iter().all(|event| !event.payload.contains(&plain)));
    let by: Vec<Value> = journal
        .iter()
        .map(|event| serde_json::from_str::<Value>(&event.payload).map(|payload| payload["by"]["id"].clone()))
        .collect::<Result<_, _>>()?;
    assert_eq!(
        by,
        [
            json!(engineer.id),
            json!(engineer.id),
            json!(engineer.id),
            json!(chief.id)
        ]
    );
    Ok(())
}
