mod common;

use std::path::Path;

use app::actions::budgets;
use app::actions::runs::{self, NewRun};
use app::models::{AgentRun, CheckSpec, ModelProvider, ModelRoute, Organization, Role, RunMode, RunStatus};
use app::telemetry::SCHEMA_URL;
use laravel::http::client::{self, Request};
use laravel::model::create;
use laravel::testing::prelude::*;
use tollgate_core::hash::sha256;

use common::spans::Spans;
use common::{Scratch, active_rules, demo_repo, member, org_rules, project};

fn local_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", common::unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

const FIX: &str = "printf 'pub fn add(a: i32, b: i32) -> i32 { a + b }\\n' > src/lib.rs";

#[laravel::test(app = local_app)]
async fn an_agent_run_and_each_check_are_traced_as_gen_ai_spans(_app: Application) -> laravel::Result<()> {
    let spans = Spans::default();
    let _capture = spans.capture();
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let mut rules = org_rules();
    rules.checks.push(CheckSpec {
        name: "lint".into(),
        command: vec!["sh".into(), "-c".into(), "exit 3".into()],
    });
    active_rules(&organization, rules).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", FIX]).await?;

    let run = runs::submit(
        &project,
        &engineer,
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
        },
    )
    .await?;
    assert_eq!(AgentRun::find_or_fail(run.id).await?.status, RunStatus::Failed);

    let agent = spans.one("invoke_agent command");
    assert_eq!(agent["gen_ai.operation.name"], "invoke_agent");
    assert_eq!(agent["gen_ai.agent.name"], "command");
    assert_eq!(agent["tollgate.run.id"], run.id.to_string());
    assert_eq!(agent["tollgate.semconv.schema_url"], SCHEMA_URL);
    assert!(!agent.contains_key("error.type"), "{agent:?}");

    let passed = spans.one("execute_tool tests");
    assert_eq!(passed["gen_ai.operation.name"], "execute_tool");
    assert_eq!(passed["gen_ai.tool.name"], "tests");
    assert!(!passed.contains_key("error.type"));
    let failed = spans.one("execute_tool lint");
    assert_eq!(
        (failed["error.type"].as_str(), failed["otel.status_code"].as_str()),
        ("exit_code", "ERROR")
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn each_model_call_through_the_gateway_is_a_chat_span(app: Application) -> laravel::Result<()> {
    let spans = Spans::default();
    let _capture = spans.capture();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    create!(ModelRoute {
        organization_id: organization.id,
        name: "claude",
        provider: ModelProvider::Anthropic,
        model: "claude-sonnet",
        base_url: "https://models.test",
        input_price: 3_000_000_i64,
        output_price: 15_000_000_i64,
        max_data_class: "internal",
        credential: "env:HOME",
    })
    .await?;
    let month = budgets::current_month();
    budgets::reserve(organization.id, &month, 100).await?;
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
        budget_reserved_cents: 100_i64,
        budget_month: month,
        gateway_token_hash: sha256(b"tgw_traced").to_hex(),
    })
    .await?;
    let _fake = client::fake()
        .with("models.test/v1/messages", |_: &Request| {
            client::response()
                .status(200)
                .json(json!({ "usage": { "input_tokens": 1200, "output_tokens": 80 } }))
        })
        .prevent_stray_requests();

    app.post("/api/gateway/v1/messages")
        .header("x-api-key", "tgw_traced")
        .json(json!({ "model": "claude-sonnet", "messages": [] }))
        .await
        .assert_ok();

    let chat = spans.one("chat claude-sonnet");
    assert_eq!(chat["otel.kind"], "client");
    assert_eq!(chat["gen_ai.operation.name"], "chat");
    assert_eq!(chat["gen_ai.provider.name"], "anthropic");
    assert_eq!(chat["gen_ai.request.model"], "claude-sonnet");
    assert_eq!(chat["server.address"], "models.test");
    assert_eq!(
        (
            chat["gen_ai.usage.input_tokens"].as_str(),
            chat["gen_ai.usage.output_tokens"].as_str()
        ),
        ("1200", "80")
    );
    assert_eq!(chat["tollgate.semconv.schema_url"], SCHEMA_URL);
    Ok(())
}
