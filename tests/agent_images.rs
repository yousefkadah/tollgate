//! Each real agent CLI, in Tollgate's image for it (`images/`), fixes a bug through the
//! real model gateway. This covers what the fake CLIs in `agents.rs` cannot: the CLI
//! runs under the sandbox's flags, takes Tollgate's command line and settings, gets every
//! request it sends past the gateway's checks, and prints a report Tollgate can read.
//! The model is a stub upstream that asks for one shell command, then answers.
//!
//! Needs Docker and the images, built as `images/README.md` says. Without them the tests
//! skip, unless `TOLLGATE_REQUIRE_AGENT_IMAGES=1`.

mod common;

use std::fs;
use std::process::Command;

use app::actions::runs::{self, NewRun};
use app::actions::{budgets, plans};
use app::models::{
    AgentRun, ChatgptAccount, CodeHost, ModelProvider, ModelRoute, Organization, Project, Role, RunEvent, RunMode,
    RunStatus,
};
use laravel::http::client::{self, FakeResponse, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};

use common::gateway::{docker_app, serve_gateway};
use common::{Scratch, active_rules, demo_repo, docker_ready, member, org_rules};

/// What the stub model asks the agent to run.
const FIX: &str = "sed -i 's/a - b/a + b/' src/lib.rs";

/// The stub's usage for each call: 10,000 tokens in and 2,000 out, 6 cents at the
/// route's prices.
const INPUT: u64 = 10_000;
const OUTPUT: u64 = 2_000;

#[laravel::test(app = docker_app)]
async fn claude_code_fixes_a_bug_through_the_gateway(app: Application) -> laravel::Result<()> {
    fixes_a_bug(
        &app,
        Agent {
            image: "claude-code",
            name: "claude-code",
            provider: ModelProvider::Anthropic,
            model: "claude-sonnet",
            endpoint: "/api/gateway/v1/messages",
            model_reply: anthropic,
        },
    )
    .await
}

#[laravel::test(app = docker_app)]
async fn codex_fixes_a_bug_through_the_gateway(app: Application) -> laravel::Result<()> {
    fixes_a_bug(
        &app,
        Agent {
            image: "codex",
            name: "codex",
            provider: ModelProvider::Openai,
            model: "gpt-codex",
            endpoint: "/api/gateway/v1/responses",
            model_reply: openai_responses,
        },
    )
    .await
}

/// OpenAI serves people's own plans only when a request asks it to store nothing, so this
/// is where a Codex release that stopped asking would show.
#[laravel::test(app = docker_app)]
async fn codex_fixes_a_bug_on_the_requesters_own_plan(app: Application) -> laravel::Result<()> {
    let Some(image) = agent_image("codex") else {
        return Ok(());
    };
    let upstream = client::fake()
        .with("api.openai.com/v1/responses", openai_responses)
        .prevent_stray_requests();
    let gateway = serve_gateway(&app);
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    let mut plan = route(&organization, ModelProvider::Openai, "gpt-codex").await?;
    update!(plan {
        credential: ModelRoute::OWN_PLAN,
        run_token_limit: Some(1_000_000_i64)
    })
    .await?;
    create!(ChatgptAccount {
        user_id: engineer.id,
        client_id: "oaiapp_1",
        subject: "user-1",
        host_id: "urn:uuid:1",
        access_token: Some("the-persons-sign-in".to_string()),
        refresh_token: Some("refresh".to_string()),
        expires_at: Some(laravel::now() + 1.hour()),
        connected_at: Some(laravel::now()),
    })
    .await?;
    let project = demo_project(&organization, &mut scratch, &image).await?;

    let run = runs::submit(&project, &engineer, build("codex")).await?;

    let run = AgentRun::find_or_fail(run.id).await?;
    let calls = gateway.calls.lock().unwrap().clone();
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}\n{calls:#?}", run.failure);
    upstream.assert_sent_count(2);
    upstream.assert_not_sent(|request| !carries(request, "the-persons-sign-in"));
    let used = i64::try_from(2 * (INPUT + OUTPUT)).unwrap();
    assert_eq!(plans::used_by_runs(&[run.id]).await?.get(&run.id), Some(&used));
    assert_eq!((run.budget_reserved_cents, run.budget_spent_cents), (0, 0));
    // The agent never held the sign-in, so nothing it left behind can carry it.
    let events = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id))
        .get()
        .await?;
    assert!(
        events
            .iter()
            .all(|event| !event.payload.contains("the-persons-sign-in"))
    );
    Ok(())
}

#[laravel::test(app = docker_app)]
async fn gemini_cli_fixes_a_bug_through_the_gateway(app: Application) -> laravel::Result<()> {
    fixes_a_bug(
        &app,
        Agent {
            image: "gemini",
            name: "gemini",
            provider: ModelProvider::Google,
            model: "gemini-pro",
            endpoint: "/api/gateway/v1beta/models/gemini-pro:streamGenerateContent?alt=sse",
            model_reply: gemini,
        },
    )
    .await
}

struct Agent {
    /// The folder under `images/`.
    image: &'static str,
    /// The agent a run names.
    name: &'static str,
    provider: ModelProvider,
    model: &'static str,
    /// What every gateway request starts with.
    endpoint: &'static str,
    model_reply: fn(&Request) -> FakeResponse,
}

async fn fixes_a_bug(app: &Application, agent: Agent) -> laravel::Result<()> {
    let Some(image) = agent_image(agent.image) else {
        return Ok(());
    };
    let upstream = client::fake()
        .with("models.test/*", agent.model_reply)
        .prevent_stray_requests();
    let gateway = serve_gateway(app);
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    route(&organization, agent.provider, agent.model).await?;
    let project = demo_project(&organization, &mut scratch, &image).await?;

    let run = runs::submit(&project, &engineer, build(agent.name)).await?;

    let run = AgentRun::find_or_fail(run.id).await?;
    let calls = gateway.calls.lock().unwrap().clone();
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}\n{calls:#?}", run.failure);
    let patch = run.patch_text().unwrap();
    assert!(
        patch.contains("+pub fn add(a: i32, b: i32) -> i32 { a + b }"),
        "{patch}"
    );

    // Two model turns, both forwarded: the command, then the answer to its result.
    assert_eq!(calls.len(), 2, "{calls:#?}");
    assert!(
        calls
            .iter()
            .all(|call| call.starts_with(&format!("POST {}", agent.endpoint)) && call.ends_with(" 200")),
        "{calls:#?}"
    );
    let key = std::env::var("HOME").expect("HOME is set");
    upstream.assert_sent_count(2);
    upstream.assert_not_sent(|request| !carries(request, &key));
    upstream.assert_not_sent(|request| String::from_utf8_lossy(request.body()).contains("tgw_"));
    assert_eq!(budgets::usage(run.id).await?, (2 * INPUT, 2 * OUTPUT));
    assert_eq!(run.budget_spent_cents, 12);
    Ok(())
}

async fn demo_project(organization: &Organization, scratch: &mut Scratch, image: &str) -> laravel::Result<Project> {
    let repo = demo_repo(scratch);
    create!(Project {
        organization_id: organization.id,
        name: "demo",
        code_host: CodeHost::Local,
        repo: repo.display().to_string(),
        default_branch: "main",
        data_class: "internal",
        image,
        agent_command: Vec::<String>::new(),
    })
    .await
}

/// The pinned reference of the image built from `images/<folder>`, tagged with the
/// CLI's version from its `package.json`, or `None` to skip.
fn agent_image(folder: &str) -> Option<String> {
    let required = std::env::var("TOLLGATE_REQUIRE_AGENT_IMAGES").is_ok_and(|v| v == "1");
    if !docker_ready() {
        assert!(!required, "TOLLGATE_REQUIRE_AGENT_IMAGES=1 but Docker is not available");
        return None;
    }
    let manifest: Value =
        serde_json::from_str(&fs::read_to_string(format!("images/{folder}/package.json")).unwrap()).unwrap();
    let version = manifest["dependencies"].as_object().unwrap().values().next().unwrap();
    let tag = format!("tollgate/agent-{folder}:{}", version.as_str().unwrap());
    let inspect = Command::new("docker")
        .args(["image", "inspect", "--format", "{{.Id}}", &tag])
        .output()
        .unwrap();
    if !inspect.status.success() {
        assert!(!required, "TOLLGATE_REQUIRE_AGENT_IMAGES=1 but {tag} is not built");
        eprintln!("skipping: build {tag} as images/README.md says");
        return None;
    }
    let id = String::from_utf8(inspect.stdout).unwrap();
    Some(format!("tollgate/agent-{folder}@{}", id.trim()))
}

/// Whether `request` carries the route's real key, in whichever header its API reads.
fn carries(request: &Request, key: &str) -> bool {
    request.header("x-api-key") == Some(key)
        || request.header("x-goog-api-key") == Some(key)
        || request.header("authorization") == Some(format!("Bearer {key}").as_str())
}

/// Whether the conversation holds the result of the stub's command, in any API's terms.
fn answered(request: &Request) -> bool {
    let body = String::from_utf8_lossy(request.body());
    ["\"tool_result\"", "\"function_call_output\"", "\"functionResponse\""]
        .iter()
        .any(|kind| body.contains(kind))
}

fn stream(events: &[(&str, Value)]) -> FakeResponse {
    let body: String = events
        .iter()
        .map(|(name, data)| match name {
            &"" => format!("data: {data}\n\n"),
            name => format!("event: {name}\ndata: {data}\n\n"),
        })
        .collect();
    client::response()
        .status(200)
        .header("content-type", "text/event-stream")
        .body(body)
}

/// The Messages API, streamed, as Claude Code asks for it.
fn anthropic(request: &Request) -> FakeResponse {
    let (block, delta, stop) = if answered(request) {
        (
            json!({ "type": "text", "text": "" }),
            json!({ "type": "text_delta", "text": "Fixed add." }),
            "end_turn",
        )
    } else {
        (
            json!({ "type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {} }),
            json!({ "type": "input_json_delta", "partial_json": json!({ "command": FIX, "description": "Fix add" }).to_string() }),
            "tool_use",
        )
    };
    stream(&[
        (
            "message_start",
            json!({ "type": "message_start", "message": {
                "id": "msg_1", "type": "message", "role": "assistant", "model": "claude-sonnet",
                "content": [], "stop_reason": null, "stop_sequence": null,
                "usage": { "input_tokens": INPUT, "output_tokens": 1 },
            } }),
        ),
        (
            "content_block_start",
            json!({ "type": "content_block_start", "index": 0, "content_block": block }),
        ),
        (
            "content_block_delta",
            json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
        ),
        (
            "content_block_stop",
            json!({ "type": "content_block_stop", "index": 0 }),
        ),
        (
            "message_delta",
            json!({ "type": "message_delta", "delta": { "stop_reason": stop, "stop_sequence": null },
                    "usage": { "output_tokens": OUTPUT } }),
        ),
        ("message_stop", json!({ "type": "message_stop" })),
    ])
}

/// The Responses API, streamed, as Codex asks for it.
fn openai_responses(request: &Request) -> FakeResponse {
    let item = if answered(request) {
        json!({ "type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
                "content": [{ "type": "output_text", "text": "Fixed add.", "annotations": [] }] })
    } else {
        json!({ "type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "exec_command",
                "arguments": json!({ "cmd": FIX }).to_string() })
    };
    stream(&[
        (
            "response.created",
            json!({ "type": "response.created", "response": { "id": "resp_1" } }),
        ),
        (
            "response.output_item.done",
            json!({ "type": "response.output_item.done", "output_index": 0, "item": item }),
        ),
        (
            "response.completed",
            json!({ "type": "response.completed", "response": { "id": "resp_1", "usage": {
                "input_tokens": INPUT, "input_tokens_details": { "cached_tokens": 0 },
                "output_tokens": OUTPUT, "output_tokens_details": { "reasoning_tokens": 0 },
                "total_tokens": INPUT + OUTPUT,
            } } }),
        ),
    ])
}

/// `streamGenerateContent` with server-sent events, as Gemini CLI asks for it.
fn gemini(request: &Request) -> FakeResponse {
    let part = if answered(request) {
        json!({ "text": "Fixed add." })
    } else {
        json!({ "functionCall": { "name": "run_shell_command", "args": { "command": FIX } } })
    };
    stream(&[(
        "",
        json!({
            "candidates": [{ "content": { "role": "model", "parts": [part] }, "finishReason": "STOP", "index": 0 }],
            "usageMetadata": { "promptTokenCount": INPUT, "candidatesTokenCount": OUTPUT, "totalTokenCount": INPUT + OUTPUT },
        }),
    )])
}

fn build(agent: &str) -> NewRun {
    NewRun {
        ticket: "Fix the add function in src/lib.rs so it adds.".into(),
        mode: RunMode::Build,
        agent: agent.into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
        security: Vec::new(),
    }
}

async fn route(organization: &Organization, provider: ModelProvider, model: &str) -> laravel::Result<ModelRoute> {
    create!(ModelRoute {
        organization_id: organization.id,
        name: model,
        provider,
        model,
        base_url: "https://models.test",
        input_price: 3_000_000_i64,
        output_price: 15_000_000_i64,
        max_data_class: "internal",
        credential: "env:HOME",
    })
    .await
}
