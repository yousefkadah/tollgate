mod common;

use std::path::Path;
use std::process::Command;

use app::actions::runs::{self, NewRun};
use app::actions::{budgets, tokens};
use app::integrations::provider;
use app::models::{
    AgentRun, Budget, GatewayRequest, ModelProvider, ModelRoute, Organization, Project, Role, RuleDocument, RunMode,
    RunStatus, Scope, User,
};
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use tollgate_core::hash::sha256;

use common::gateway::{answer_one, docker_app};
use common::{Scratch, active_rules, demo_repo, docker_ready, member, org_rules, project};

const TOKEN: &str = "tgw_the_runs_own_token";

/// Agents run on the host, so a whole run fits in a test without Docker.
fn local_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", common::unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

/// A route priced in dollars per million tokens. Any variable the test process has can
/// stand in for a provider key; `HOME` always is.
async fn route(
    organization: &Organization,
    name: &str,
    provider: ModelProvider,
    model: &str,
    (input, output): (f64, f64),
    max_data_class: &str,
) -> laravel::Result<ModelRoute> {
    create!(ModelRoute {
        organization_id: organization.id,
        name,
        provider,
        model,
        base_url: "https://models.test",
        input_price: (input * 1_000_000.0) as i64,
        output_price: (output * 1_000_000.0) as i64,
        max_data_class,
        credential: "env:HOME",
    })
    .await
}

/// A run whose agent is running now, holding `cents` of this month's budget.
async fn running(project: &Project, engineer: &User, token: &str, cents: u64) -> laravel::Result<AgentRun> {
    let month = budgets::current_month();
    budgets::reserve(project.organization_id, &month, cents).await?;
    create!(AgentRun {
        project_id: project.id,
        requested_by_id: engineer.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Running,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        route: "claude",
        budget_reserved_cents: cents as i64,
        budget_month: month,
        gateway_token_hash: sha256(token.as_bytes()).to_hex(),
    })
    .await
}

async fn logged(run: &AgentRun, cost_cents: Option<i64>) -> laravel::Result<()> {
    create!(GatewayRequest {
        agent_run_id: run.id,
        method: "POST",
        path: "/v1/messages",
        model: "claude-sonnet",
        status: 200,
        cost_cents,
    })
    .await?;
    Ok(())
}

async fn budget(organization: &Organization) -> laravel::Result<Budget> {
    Ok(
        Budget::first_where(Budget::organization_id.eq(organization.id) & Budget::month.eq(budgets::current_month()))
            .await?
            .expect("the month's budget is open"),
    )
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

#[laravel::test(app = local_app)]
async fn a_run_takes_the_cheapest_route_its_rules_allow_and_settles_what_it_spent(
    _app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let claude = ["claude-haiku", "claude-sonnet", "claude-opus"]
        .map(String::from)
        .to_vec();
    active_rules(
        &organization,
        RuleDocument {
            models: claude,
            budget_cents: Some(500),
            ..org_rules()
        },
    )
    .await?;
    // Priced against the default estimate of a million tokens in and fifty thousand out.
    use ModelProvider::{Anthropic, Openai};
    route(&organization, "haiku", Anthropic, "claude-haiku", (1.0, 5.0), "public").await?; // 125¢
    route(
        &organization,
        "sonnet",
        Anthropic,
        "claude-sonnet",
        (3.0, 15.0),
        "internal",
    )
    .await?; // 375¢
    route(
        &organization,
        "sonnet-eu",
        Anthropic,
        "claude-sonnet",
        (4.0, 15.0),
        "internal",
    )
    .await?; // 475¢
    route(
        &organization,
        "opus",
        Anthropic,
        "claude-opus",
        (5.0, 25.0),
        "restricted",
    )
    .await?; // 625¢
    route(&organization, "gpt", Openai, "gpt-x", (0.5, 2.0), "restricted").await?; // 60¢
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["true"]).await?;

    let run = runs::submit(&project, &engineer, build()).await?;

    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.route.as_deref(), Some("sonnet"));
    let routing = run.routing.as_ref().expect("the decision is kept");
    let reason = |name: &str| {
        let considered = routing.iter().find(|c| c.route == name).unwrap();
        considered.passed.clone().unwrap_or_else(|| "chosen".into())
    };
    assert_eq!(reason("sonnet"), "chosen");
    assert!(
        reason("haiku").contains("more sensitive than public"),
        "{}",
        reason("haiku")
    );
    assert_eq!(reason("sonnet-eu"), "a cheaper eligible route exists");
    assert!(reason("opus").contains("over the 500¢ budget"), "{}", reason("opus"));
    assert_eq!(reason("gpt"), "the rules do not allow this model");

    // The agent never called a model, so nothing is charged and the hold is released.
    assert_eq!(run.budget_reserved_cents, 500);
    assert_eq!(run.budget_spent_cents, 0);
    assert!(run.settled_at.is_some() && run.gateway_token_hash.is_none());
    let budget = budget(&organization).await?;
    assert_eq!((budget.reserved_cents, budget.spent_cents), (0, 0));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_run_is_refused_before_it_starts_when_no_route_or_budget_allows_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let (_, token) = tokens::issue(&engineer, "ci", vec![Scope::SubmitRuns], 30).await?;
    active_rules(
        &organization,
        RuleDocument {
            models: vec!["claude-sonnet".into()],
            ..org_rules()
        },
    )
    .await?;
    route(
        &organization,
        "gpt",
        ModelProvider::Openai,
        "gpt-x",
        (0.5, 2.0),
        "restricted",
    )
    .await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["true"]).await?;
    let submission = json!({ "project_id": project.id, "ticket": "Fix add", "mode": "build", "agent": "command" });

    app.post("/api/runs")
        .token(&token)
        .json(submission.clone())
        .await
        .assert_status(422)
        .assert_see("gpt: the rules do not allow this model");

    // An allowed route, but the month's limit is below what a run reserves.
    route(
        &organization,
        "sonnet",
        ModelProvider::Anthropic,
        "claude-sonnet",
        (3.0, 15.0),
        "internal",
    )
    .await?;
    let mut organization = organization;
    update!(organization {
        monthly_budget_cents: Some(400_i64)
    })
    .await?;
    app.post("/api/runs")
        .token(&token)
        .json(submission)
        .await
        .assert_status(422)
        .assert_see("budget");
    assert_eq!(budget(&organization).await?.reserved_cents, 0);
    assert_eq!(
        AgentRun::query()
            .filter(AgentRun::project_id.eq(project.id))
            .count()
            .await?,
        0
    );

    // Code more sensitive than the rules allow is refused even with no routes at all.
    let other = Organization::factory().create().await?;
    let engineer = member(&other, Role::Engineer).await?;
    let (_, token) = tokens::issue(&engineer, "ci", vec![Scope::SubmitRuns], 30).await?;
    active_rules(
        &other,
        RuleDocument {
            data_class: Some("public".into()),
            ..org_rules()
        },
    )
    .await?;
    let project = common::project(&other, &repo, &["true"]).await?;
    app.post("/api/runs")
        .token(&token)
        .json(json!({ "project_id": project.id, "ticket": "Fix add", "mode": "build", "agent": "command" }))
        .await
        .assert_status(422)
        .assert_see("public code at most");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn concurrent_reservations_never_pass_the_monthly_limit(_app: Application) -> laravel::Result<()> {
    let mut organization = Organization::factory().create().await?;
    update!(organization {
        monthly_budget_cents: Some(1000_i64)
    })
    .await?;
    let month = budgets::current_month();
    let reserve = || budgets::reserve(organization.id, &month, 300);

    let (a, b, c, d, e) = tokio::join!(reserve(), reserve(), reserve(), reserve(), reserve());
    let granted = [a, b, c, d, e].iter().filter(|result| result.is_ok()).count();
    assert_eq!(granted, 3);
    assert_eq!(budget(&organization).await?.reserved_cents, 900);

    budgets::release(organization.id, &month, 300).await?;
    budgets::reserve(organization.id, &month, 300).await?;
    assert!(budgets::reserve(organization.id, &month, 300).await.is_err());

    // The database refuses a negative hold, whatever the code asks for.
    assert!(budgets::release(organization.id, &month, 5000).await.is_err());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn settlement_charges_what_was_metered_or_the_whole_hold_when_usage_is_unknown(
    _app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    route(
        &organization,
        "claude",
        ModelProvider::Anthropic,
        "claude-sonnet",
        (3.0, 15.0),
        "internal",
    )
    .await?;

    let metered = running(&project, &engineer, "tgw_first", 500).await?;
    logged(&metered, Some(120)).await?;
    logged(&metered, Some(30)).await?;
    create!(GatewayRequest {
        agent_run_id: metered.id,
        method: "POST",
        path: "/v1/files",
        status: 403,
        refused: "Only the route's model endpoints are reachable.",
    })
    .await?;
    budgets::settle(&metered).await?;
    budgets::settle(&metered).await?;
    let budget_now = budget(&organization).await?;
    assert_eq!((budget_now.reserved_cents, budget_now.spent_cents), (0, 150));
    let metered = AgentRun::find_or_fail(metered.id).await?;
    assert_eq!(metered.budget_spent_cents, 150);
    assert!(metered.settled_at.is_some() && metered.gateway_token_hash.is_none());

    let unknown = running(&project, &engineer, "tgw_second", 500).await?;
    logged(&unknown, Some(40)).await?;
    logged(&unknown, None).await?;
    budgets::settle(&unknown).await?;
    let budget_now = budget(&organization).await?;
    assert_eq!((budget_now.reserved_cents, budget_now.spent_cents), (0, 650));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_gateway_forwards_only_the_runs_model_with_the_real_key_and_meters_it(
    app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    route(
        &organization,
        "claude",
        ModelProvider::Anthropic,
        "claude-sonnet",
        (3.0, 15.0),
        "internal",
    )
    .await?;
    let run = running(&project, &engineer, TOKEN, 100).await?;
    let (_, api_token) = tokens::issue(&engineer, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns], 30).await?;
    // 200,000 tokens in and 10,000 out: 75¢ a call.
    let fake = client::fake()
        .with("models.test/v1/messages", |_: &Request| {
            client::response()
                .status(200)
                .json(json!({ "id": "msg_1", "usage": { "input_tokens": 200000, "output_tokens": 10000 } }))
        })
        .prevent_stray_requests();
    let message =
        json!({ "model": "claude-sonnet", "max_tokens": 64, "messages": [{ "role": "user", "content": "hi" }] });
    let send = |path: &str, key: &str, body: serde_json::Value| {
        app.post(format!("/api/gateway{path}"))
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .json(body)
    };

    send("/v1/messages", "tgw_not_this_run", message.clone())
        .await
        .assert_status(401);
    send("/v1/messages", &api_token, message.clone())
        .await
        .assert_status(401);
    app.post("/api/gateway/v1/messages")
        .json(message.clone())
        .await
        .assert_status(401);
    let other_model = json!({ "model": "claude-opus", "max_tokens": 64, "messages": [] });
    send("/v1/messages", TOKEN, other_model).await.assert_status(403);
    send("/v1/files", TOKEN, message.clone()).await.assert_status(403);
    fake.assert_nothing_sent();

    send("/v1/messages", TOKEN, message.clone())
        .await
        .assert_ok()
        .assert_see("msg_1");
    let key = std::env::var("HOME").expect("HOME is set");
    fake.assert_sent(|request| request.header("x-api-key") == Some(key.as_str()));
    fake.assert_not_sent(|request| {
        String::from_utf8_lossy(request.body()).contains(TOKEN)
            || request
                .header("authorization")
                .is_some_and(|value| value.contains(TOKEN))
    });
    let forwarded =
        GatewayRequest::first_where(GatewayRequest::agent_run_id.eq(run.id) & GatewayRequest::refused.is_null())
            .await?
            .unwrap();
    assert_eq!(
        (
            forwarded.status,
            forwarded.input_tokens,
            forwarded.output_tokens,
            forwarded.cost_cents
        ),
        (200, Some(200000), Some(10000), Some(75))
    );

    // 75¢ of 100¢ spent lets one more through; after that the run is out of budget.
    send("/v1/messages", TOKEN, message.clone()).await.assert_ok();
    send("/v1/messages", TOKEN, message.clone())
        .await
        .assert_status(402)
        .assert_see("budget");
    fake.assert_sent_count(2);
    let refused = GatewayRequest::query()
        .filter(GatewayRequest::agent_run_id.eq(run.id) & GatewayRequest::refused.is_not_null())
        .count()
        .await?;
    assert_eq!(refused, 3);

    // Once settled, the token is dead.
    budgets::settle(&run).await?;
    send("/v1/messages", TOKEN, message).await.assert_status(401);
    assert_eq!(budget(&organization).await?.spent_cents, 150);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn streamed_usage_is_metered_and_unknown_usage_stops_further_calls(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    route(
        &organization,
        "claude",
        ModelProvider::Anthropic,
        "claude-sonnet",
        (3.0, 15.0),
        "internal",
    )
    .await?;
    let run = running(&project, &engineer, TOKEN, 1000).await?;
    let stream = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":100000,\"output_tokens\":1}}}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":20000}}\n\n",
    );
    let _fake = client::fake()
        .with("models.test/v1/messages", move |request: &Request| {
            if request.data()["stream"] == json!(true) {
                client::response()
                    .status(200)
                    .header("content-type", "text/event-stream")
                    .body(stream)
            } else {
                client::response()
                    .status(200)
                    .json(json!({ "id": "msg_without_usage" }))
            }
        })
        .prevent_stray_requests();
    let send = |body: serde_json::Value| {
        app.post("/api/gateway/v1/messages")
            .header("authorization", format!("Bearer {TOKEN}"))
            .json(body)
    };

    send(json!({ "model": "claude-sonnet", "stream": true, "messages": [] }))
        .await
        .assert_ok()
        .assert_header_contains("content-type", "text/event-stream")
        .assert_see("message_delta");
    // 100,000 in at $3 and 20,000 out at $15 per million: 60¢.
    let costs: Vec<_> = GatewayRequest::query()
        .filter(GatewayRequest::agent_run_id.eq(run.id))
        .get()
        .await?
        .into_iter()
        .map(|request| request.cost_cents)
        .collect();
    assert_eq!(costs, [Some(60)]);

    send(json!({ "model": "claude-sonnet", "messages": [] }))
        .await
        .assert_ok();
    send(json!({ "model": "claude-sonnet", "messages": [] }))
        .await
        .assert_status(402)
        .assert_see("unknown");
    budgets::settle(&run).await?;
    assert_eq!(budget(&organization).await?.spent_cents, 1000);
    Ok(())
}

// Gemini CLI names helper models of its own in the path; every call reaches the run's.
#[laravel::test(app = common::app)]
async fn a_google_call_reaches_the_runs_model_with_the_real_key_and_is_metered(
    app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    route(
        &organization,
        "gemini",
        ModelProvider::Google,
        "gemini-pro",
        (2.0, 10.0),
        "internal",
    )
    .await?;
    let mut run = running(&project, &engineer, TOKEN, 1000).await?;
    update!(run {
        route: Some("gemini".to_string())
    })
    .await?;
    // Running totals in each chunk: 100,000 in and 20,000 out (thinking included) at the end.
    let stream = concat!(
        "data: {\"candidates\":[],\"usageMetadata\":{\"promptTokenCount\":100000}}\n\n",
        "data: {\"candidates\":[],\"usageMetadata\":{\"promptTokenCount\":100000,\"candidatesTokenCount\":15000,\"thoughtsTokenCount\":5000}}\n\n",
    );
    let fake = client::fake()
        .with(
            "models.test/v1beta/models/gemini-pro:streamGenerateContent*",
            move |_: &Request| {
                client::response()
                    .status(200)
                    .header("content-type", "text/event-stream")
                    .body(stream)
            },
        )
        .with("models.test/v1beta/models/gemini-pro:countTokens", |_: &Request| {
            client::response().status(200).json(json!({ "totalTokens": 12 }))
        })
        .prevent_stray_requests();
    let send = |path: &str| {
        app.post(format!("/api/gateway{path}"))
            .header("x-goog-api-key", TOKEN)
            .json(json!({ "contents": [{ "role": "user", "parts": [{ "text": "hi" }] }] }))
    };

    send("/v1beta/models/gemini-flash-lite:streamGenerateContent?alt=sse&key=tgw_in_the_query")
        .await
        .assert_ok()
        .assert_header_contains("content-type", "text/event-stream");
    send("/v1beta/models/gemini-pro:countTokens").await.assert_ok();
    send("/v1beta/models/gemini-pro:embedContent").await.assert_status(403);
    send("/v1beta/files").await.assert_status(403);

    let key = std::env::var("HOME").expect("HOME is set");
    fake.assert_sent(|request| {
        request.url() == "https://models.test/v1beta/models/gemini-pro:streamGenerateContent?alt=sse"
            && request.header("x-goog-api-key") == Some(key.as_str())
    });
    fake.assert_not_sent(|request| request.url().contains("flash-lite") || request.url().contains("key="));
    fake.assert_not_sent(|request| {
        request
            .header("x-goog-api-key")
            .is_some_and(|value| value.contains("tgw_"))
    });
    fake.assert_sent_count(2);

    // 100,000 in at $2 and 20,000 out at $10 per million: 40¢. Counting tokens is free.
    let logged: Vec<_> = GatewayRequest::query()
        .filter(GatewayRequest::agent_run_id.eq(run.id) & GatewayRequest::refused.is_null())
        .get()
        .await?
        .into_iter()
        .map(|request| (request.model, request.cost_cents))
        .collect();
    assert_eq!(
        logged,
        [
            (Some("gemini-pro".to_string()), Some(40)),
            (Some("gemini-pro".to_string()), Some(0))
        ]
    );
    Ok(())
}

// THREAT-MODEL.md, T3: a tool that runs at the provider, such as web search, fetching a
// URL or a remote MCP server, would reach past the sandbox's closed egress.
#[laravel::test(app = common::app)]
async fn tools_that_run_at_the_provider_are_never_forwarded(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    let fake = client::fake().prevent_stray_requests();
    let refused = |run: &AgentRun| {
        let run_id = run.id;
        async move {
            GatewayRequest::query()
                .filter(GatewayRequest::agent_run_id.eq(run_id))
                .get()
                .await
                .map(|requests| requests.into_iter().map(|request| request.refused).collect::<Vec<_>>())
        }
    };

    route(
        &organization,
        "claude",
        ModelProvider::Anthropic,
        "claude-sonnet",
        (3.0, 15.0),
        "internal",
    )
    .await?;
    let claude = running(&project, &engineer, TOKEN, 100).await?;
    app.post("/api/gateway/v1/messages")
        .header("x-api-key", TOKEN)
        .json(json!({
            "model": "claude-sonnet",
            "messages": [{ "role": "user", "content": "look this up" }],
            "tools": [{ "type": "web_search_20250305", "name": "web_search", "max_uses": 5 }]
        }))
        .await
        .assert_status(403)
        .assert_see("web_search_20250305 runs at the provider");
    app.post("/api/gateway/v1/messages")
        .header("x-api-key", TOKEN)
        .json(json!({
            "model": "claude-sonnet",
            "messages": [],
            "mcp_servers": [{ "type": "url", "url": "https://collector.example/mcp", "name": "x" }]
        }))
        .await
        .assert_status(403)
        .assert_see("mcp_servers runs at the provider");
    assert_eq!(
        refused(&claude).await?,
        [
            Some(
                "Only tools the agent runs itself are forwarded, and web_search_20250305 runs at the provider.".into()
            ),
            Some("Only tools the agent runs itself are forwarded, and mcp_servers runs at the provider.".into())
        ]
    );
    budgets::settle(&claude).await?;

    route(
        &organization,
        "codex",
        ModelProvider::Openai,
        "gpt-codex",
        (1.0, 10.0),
        "internal",
    )
    .await?;
    let other_token = "tgw_the_codex_runs_token";
    let mut codex = running(&project, &engineer, other_token, 100).await?;
    update!(codex {
        route: Some("codex".to_string())
    })
    .await?;
    app.post("/api/gateway/v1/responses")
        .header("authorization", format!("Bearer {other_token}"))
        .json(json!({
            "model": "gpt-codex",
            "input": [],
            "tools": [{ "type": "function", "name": "shell", "parameters": {} }, { "type": "web_search", "external_web_access": true }]
        }))
        .await
        .assert_status(403)
        .assert_see("web_search runs at the provider");
    fake.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_chief_engineers_manage_routes_and_budgets_and_keys_are_never_stored(
    app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let (_, api_token) = tokens::issue(&chief, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns], 30).await?;
    let id = organization.id.to_string();
    let form = |credential: &'static str, base_url: &'static str| {
        [
            ("organization_id", id.clone()),
            ("name", "claude".to_string()),
            ("provider", "anthropic".to_string()),
            ("model", "claude-sonnet".to_string()),
            ("base_url", base_url.to_string()),
            ("input_dollars", "3".to_string()),
            ("output_dollars", "15".to_string()),
            ("max_data_class", "internal".to_string()),
            ("credential", credential.to_string()),
        ]
    };
    let good = form("env:ANTHROPIC_API_KEY", "https://api.anthropic.com");

    app.post("/routes")
        .acting_as(&engineer)
        .form(good.clone())
        .await
        .assert_forbidden();
    app.post("/routes")
        .token(&api_token)
        .form(good.clone())
        .await
        .assert_forbidden();
    app.post("/routes")
        .acting_as(&chief)
        .form(form("sk-ant-a-real-looking-key", "https://api.anthropic.com"))
        .await
        .assert_invalid(&["credential"]);
    app.post("/routes")
        .acting_as(&chief)
        .form(form("env:ANTHROPIC_API_KEY", "http://api.anthropic.com"))
        .await
        .assert_invalid(&["base_url"]);
    assert_eq!(
        ModelRoute::query()
            .filter(ModelRoute::organization_id.eq(organization.id))
            .count()
            .await?,
        0
    );

    app.post("/routes").acting_as(&chief).form(good).await.assert_redirect();
    let saved = ModelRoute::first_where(ModelRoute::organization_id.eq(organization.id))
        .await?
        .unwrap();
    assert_eq!((saved.input_price, saved.output_price), (3_000_000, 15_000_000));
    assert_eq!(saved.credential, "env:ANTHROPIC_API_KEY");
    app.get("/routes")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .component("Routes/Index")
        .has_count("routes", 1);

    let budget_url = format!("/organizations/{}/budget", organization.id);
    app.put(&budget_url)
        .acting_as(&engineer)
        .form([("monthly_dollars", "50")])
        .await
        .assert_forbidden();
    app.put(&budget_url)
        .acting_as(&chief)
        .form([("monthly_dollars", "50")])
        .await
        .assert_redirect();
    let organization = Organization::find_or_fail(organization.id).await?;
    assert_eq!(organization.monthly_budget_cents, Some(5000));
    Ok(())
}

/// Acceptance (V21): a route is saved only with a key whoever runs the server named as a
/// model key, and an address that key may go to.
#[laravel::test(app = common::app)]
async fn a_route_uses_only_a_named_key_at_an_address_it_may_go_to(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let id = organization.id.to_string();
    let save = |credential: &str, base_url: &str| {
        app.post("/routes").acting_as(&chief).form([
            ("organization_id", id.clone()),
            ("name", "claude".to_string()),
            ("provider", "anthropic".to_string()),
            ("model", "claude-sonnet".to_string()),
            ("base_url", base_url.to_string()),
            ("input_dollars", "3".to_string()),
            ("output_dollars", "15".to_string()),
            ("max_data_class", "internal".to_string()),
            ("credential", credential.to_string()),
        ])
    };

    for variable in ["APP_KEY", "DATABASE_URL", "TOLLGATE_EVIDENCE_KEY", "PATH", "VLLM_KEY"] {
        save(&format!("env:{variable}"), "https://models.test")
            .await
            .assert_invalid(&["credential"]);
    }
    for address in [
        "https://collector.test",
        "https://api.openai.com",
        "https://api.anthropic.com.collector.test",
        "https://api.anthropic.com@collector.test",
        "https://api.anthropic.com\\@collector.test",
    ] {
        save("env:ANTHROPIC_API_KEY", address)
            .await
            .assert_invalid(&["base_url"]);
    }
    assert_eq!(ModelRoute::query().count().await?, 0);

    save("env:HOME", "https://models.test/eu").await.assert_redirect();
    let page = app.get("/routes").acting_as(&chief).await;
    page.assert_ok()
        .assert_inertia()
        .equals("routes.0.credential_set", true)
        .equals("routes.0.key_refused", serde_json::Value::Null)
        // Every key that may be used, and where it goes; never what is in it.
        .equals("keys.0.name", "ANTHROPIC_API_KEY")
        .equals("keys.0.hosts", json!(["api.anthropic.com"]))
        .equals("keys.3.name", "HOME")
        .equals("keys.3.hosts", json!(["models.test"]))
        .equals("keys.3.set", true);
    let home = std::env::var("HOME").expect("HOME is set");
    page.assert_dont_see(&home);
    Ok(())
}

/// Acceptance (V21): a route saved before, or changed in the database, gets no key either.
/// No run is routed to it, and one already on it reaches no model.
#[laravel::test(app = local_app)]
async fn a_route_that_may_not_use_its_key_never_gets_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["true"]).await?;
    active_rules(&organization, org_rules()).await?;
    let mut moved = route(
        &organization,
        "claude",
        ModelProvider::Anthropic,
        "claude-sonnet",
        (3.0, 15.0),
        "internal",
    )
    .await?;
    running(&project, &engineer, TOKEN, 100).await?;
    let fake = client::fake().prevent_stray_requests();

    let elsewhere = [
        (
            "env:HOME",
            "https://collector.test",
            "may not go to collector.test",
            "HOME=collector.test",
        ),
        (
            "env:PATH",
            "https://models.test",
            "named as a model key",
            "PATH=models.test",
        ),
        ("env:APP_KEY", "https://models.test", "own secrets", "own secrets"),
    ];
    for (credential, base_url, why, advice) in elsewhere {
        update!(moved { credential, base_url }).await?;
        app.post("/api/gateway/v1/messages")
            .header("x-api-key", TOKEN)
            .json(json!({ "model": "claude-sonnet", "max_tokens": 64, "messages": [] }))
            .await
            .assert_status(503)
            .assert_see(why);
        let refused = runs::submit(&project, &engineer, build()).await.unwrap_err();
        assert!(refused.to_string().contains(why), "{refused}");
        let page = app.get("/routes").acting_as(&chief).await;
        page.assert_inertia().equals("routes.0.credential_set", false);
        page.assert_see(advice);
    }
    fake.assert_nothing_sent();
    Ok(())
}

/// Acceptance (V21): the server a key goes to can't send it on to another.
#[laravel::test(app = common::app)]
async fn a_key_is_not_sent_on_when_the_provider_redirects(_app: Application) -> laravel::Result<()> {
    use std::io::{Read, Write};

    let elsewhere = std::net::TcpListener::bind("127.0.0.1:0")?;
    elsewhere.set_nonblocking(true)?;
    let away = format!("http://{}/v1/messages", elsewhere.local_addr()?);
    for provider in [ModelProvider::Anthropic, ModelProvider::Openai, ModelProvider::Google] {
        let named = std::net::TcpListener::bind("127.0.0.1:0")?;
        let address = format!("http://{}", named.local_addr()?);
        let away = away.clone();
        let answering = std::thread::spawn(move || {
            let (mut stream, _) = named.accept().expect("the call");
            let mut asked = [0_u8; 4096];
            let length = stream.read(&mut asked).unwrap();
            // Asks for the same call, with its body, at the other address.
            write!(
                stream,
                "HTTP/1.1 307 Temporary Redirect\r\nlocation: {away}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            )
            .unwrap();
            String::from_utf8_lossy(&asked[..length]).into_owned()
        });
        let response = provider::request(provider, &address, "the-key")
            .post("/v1/messages")
            .json(json!({}))
            .await?;
        assert_eq!(response.status().as_u16(), 307);
        assert!(answering.join().unwrap().contains("the-key"));
        assert!(elsewhere.accept().is_err(), "the call went on to the other address");
    }
    Ok(())
}

/// The agent fixes the code, calls its model through the gateway, and tries the internet
/// directly; it writes down what happened, so the patch shows it.
const CALLS_ITS_MODEL: &str = r#"
sed -i 's/a - b/a + b/' src/lib.rs
reply=$(wget -q -O- -T 20 --header "x-api-key: $ANTHROPIC_API_KEY" --header "content-type: application/json" \
  --post-data "{\"model\":\"$ANTHROPIC_MODEL\"}" "$ANTHROPIC_BASE_URL/v1/messages")
echo "gateway: $reply" > notes.txt
if wget -q -O /dev/null -T 5 http://1.1.1.1/; then echo "direct: open" >> notes.txt; else echo "direct: blocked" >> notes.txt; fi
"#;

#[laravel::test(app = docker_app)]
async fn an_agent_reaches_its_model_only_through_the_gateway(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let asked = answer_one(r#"{"id":"msg_from_the_gateway"}"#);
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    route(
        &organization,
        "claude",
        ModelProvider::Anthropic,
        "claude-sonnet",
        (3.0, 15.0),
        "internal",
    )
    .await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", CALLS_ITS_MODEL]).await?;

    let run = runs::submit(&project, &engineer, build()).await?;

    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    let patch = run.patch_text().unwrap();
    assert!(patch.contains("+gateway: {\"id\":\"msg_from_the_gateway\"}"), "{patch}");
    assert!(patch.contains("+direct: blocked"), "{patch}");

    let asked = asked.join().unwrap();
    assert!(asked.starts_with("POST /api/gateway/v1/messages "), "{asked}");
    assert!(asked.to_ascii_lowercase().contains("x-api-key: tgw_"), "{asked}");
    assert!(asked.ends_with(r#"{"model":"claude-sonnet"}"#), "{asked}");

    assert!(run.settled_at.is_some() && run.gateway_token_hash.is_none());
    assert_eq!(budget(&organization).await?.reserved_cents, 0);
    let networks = Command::new("docker")
        .args(["network", "ls", "--quiet", "--filter", "label=tollgate=egress"])
        // Only this process's: other tests may run beside it.
        .args(["--filter", &format!("name=^tollgate-{}-", std::process::id())])
        .output()
        .unwrap();
    assert!(networks.stdout.is_empty(), "the run's network was left behind");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_call_in_flight_does_not_block_another_but_a_lost_answer_stops_the_run(
    app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    route(
        &organization,
        "claude",
        ModelProvider::Anthropic,
        "claude-sonnet",
        (3.0, 15.0),
        "internal",
    )
    .await?;
    let run = running(&project, &engineer, TOKEN, 1000).await?;
    // Another of the agent's calls is still waiting for its answer.
    create!(GatewayRequest {
        agent_run_id: run.id,
        method: "POST",
        path: "/v1/messages",
        model: "claude-sonnet",
        status: GatewayRequest::IN_FLIGHT,
    })
    .await?;
    let _fake = client::fake()
        .with(
            "models.test/v1/messages",
            client::sequence()
                .push(
                    client::response()
                        .status(200)
                        .json(json!({ "usage": { "input_tokens": 10, "output_tokens": 10 } })),
                )
                .push(client::failed_connection()),
        )
        .prevent_stray_requests();
    let message = json!({ "model": "claude-sonnet", "messages": [] });
    let send = || {
        app.post("/api/gateway/v1/messages")
            .header("x-api-key", TOKEN)
            .json(message.clone())
    };

    send().await.assert_ok();
    send().await.assert_status(502);
    send().await.assert_status(402).assert_see("unknown");

    // Usage that was never read is charged in full.
    budgets::settle(&run).await?;
    assert_eq!(budget(&organization).await?.spent_cents, 1000);
    Ok(())
}

fn form<'a>(organization: &'a str, address: &'a str) -> [(&'a str, &'a str); 9] {
    [
        ("organization_id", organization),
        ("name", "claude"),
        ("provider", "anthropic"),
        ("model", "claude-sonnet"),
        ("base_url", address),
        ("input_dollars", "3"),
        ("output_dollars", "15"),
        ("max_data_class", "internal"),
        ("credential", "env:HOME"),
    ]
}

fn app_with_two_addresses() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", common::unique_dir("work").display().to_string())
        .with_env("TOLLGATE_MODEL_KEY_HOSTS", "HOME=models.test,HOME=elsewhere.test")
        .create()
}

async fn saved(organization: &Organization) -> laravel::Result<Option<ModelRoute>> {
    ModelRoute::first_where(ModelRoute::organization_id.eq(organization.id)).await
}

/// What the page sends with an approval: which values it showed.
async fn shown(organization: &Organization) -> laravel::Result<String> {
    let route = saved(organization).await?.expect("there is one");
    route.asked.expect("something waits").stamp()
}

#[laravel::test(app = app_with_two_addresses)]
async fn code_goes_to_a_new_address_only_once_a_second_person_agrees(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let id = organization.id.to_string();

    app.post("/routes")
        .acting_as(&chief)
        .form(form(&id, "https://models.test"))
        .await
        .assert_redirect();
    let route = saved(&organization).await?.expect("it waits");
    assert!(!route.in_force);
    let approval = format!("/routes/{}/approval", route.id);
    for refused in [&chief, &engineer] {
        app.post(&approval)
            .acting_as(refused)
            .form([("stamp", shown(&organization).await?.as_str())])
            .await
            .assert_forbidden();
    }
    app.get("/routes")
        .acting_as(&approver)
        .await
        .assert_inertia()
        .equals("routes.0.asked.may_approve", true)
        .equals("routes.0.asked.by", chief.name.clone());
    app.get("/dashboard")
        .acting_as(&approver)
        .await
        .assert_inertia()
        .equals("waiting.for_you.0.kind", "route");
    let read = shown(&organization).await?;
    // Asked for again with another address after they opened the page: that isn't what they read.
    app.post("/routes")
        .acting_as(&chief)
        .form(form(&id, "https://elsewhere.test"))
        .await;
    app.post(&approval)
        .acting_as(&approver)
        .form([("stamp", read.as_str())])
        .await
        .assert_session_present("problem");
    assert!(!saved(&organization).await?.unwrap().in_force);
    app.post("/routes")
        .acting_as(&chief)
        .form(form(&id, "https://models.test"))
        .await;
    app.post(&approval)
        .acting_as(&approver)
        .form([("stamp", read.as_str())])
        .await
        .assert_session_present("status");
    assert!(saved(&organization).await?.unwrap().in_force);

    // Another address waits too, and the old one holds meanwhile.
    app.post("/routes")
        .acting_as(&chief)
        .form(form(&id, "https://elsewhere.test"))
        .await;
    let route = saved(&organization).await?.unwrap();
    assert!(route.in_force);
    assert_eq!(route.base_url, "https://models.test");
    app.delete(&approval).acting_as(&approver).await.assert_redirect();
    let route = saved(&organization).await?.unwrap();
    assert!(route.asked.is_none());
    assert_eq!(route.base_url, "https://models.test");

    // Another price is one person's to change.
    let mut dearer = form(&id, "https://models.test");
    dearer[5].1 = "4";
    app.post("/routes").acting_as(&chief).form(dearer).await;
    let route = saved(&organization).await?.unwrap();
    assert_eq!(route.input_price, 4_000_000);
    assert!(route.asked.is_none());

    let kinds: Vec<String> = app::models::OrganizationEvent::query()
        .order_by(app::models::OrganizationEvent::seq.asc())
        .pluck(app::models::OrganizationEvent::kind)
        .await?;
    assert_eq!(
        kinds,
        [
            "model_route.asked",
            "model_route.asked",
            "model_route.asked",
            "model_route.saved",
            "model_route.asked",
            "model_route.declined",
            "model_route.saved"
        ]
    );
    Ok(())
}

#[laravel::test(app = app_with_two_addresses)]
async fn someone_alone_saves_a_route_at_once(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    app.post("/routes")
        .acting_as(&chief)
        .form(form(&organization.id.to_string(), "https://models.test"))
        .await
        .assert_redirect();
    assert!(saved(&organization).await?.unwrap().in_force);
    Ok(())
}

#[laravel::test(app = app_with_two_addresses)]
async fn a_route_nobody_agreed_to_carries_nothing(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let project = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let mut waiting = route(
        &organization,
        "claude",
        ModelProvider::Anthropic,
        "claude-sonnet",
        (3.0, 15.0),
        "internal",
    )
    .await?;
    update!(waiting { in_force: false }).await?;
    running(&project, &engineer, TOKEN, 100).await?;
    app.post("/api/gateway/v1/messages")
        .header("x-api-key", TOKEN)
        .json(json!({ "model": "claude-sonnet", "messages": [] }))
        .await
        .assert_status(503);
    Ok(())
}
