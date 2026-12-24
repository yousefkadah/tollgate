//! Runs with Claude Code, Codex CLI, Gemini CLI and ACP agents (M2), with fake agents
//! written in `sh`: each checks what Tollgate gave it, then does what the real one would.
//!
//! Docker tests skip when Docker is missing, unless `TOLLGATE_REQUIRE_DOCKER=1` (as in CI).

mod common;

use app::actions::runs::{self, NewRun};
use app::actions::tokens;
use app::models::{
    AgentRun, CodeHost, ModelProvider, ModelRoute, Organization, Project, Role, RunEvent, RunMode, RunStatus, Scope,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

use common::gateway::{answer_one, docker_app};
use common::{Scratch, active_rules, demo_repo, docker_ready, member, org_rules, project};

/// Stands in for Claude Code. The project's command starts it, as an image with a
/// wrapper would, so `$@` is the command line Tollgate built for the real CLI.
/// Under the task stands only the question what it learned (0091).
const CLAUDE_CODE: &str = r#"
input=$(cat)
case "$input" in "Fix add

---

When you are done: "*) ;; *) echo "the task is not on stdin: $input" >&2; exit 3;; esac
[ -z "$TOLLGATE_TICKET" ] || { echo "the task is in the environment" >&2; exit 4; }
[ -z "$TOLLGATE_GATEWAY_TOKEN" ] || { echo "a second secret" >&2; exit 4; }
case "$ANTHROPIC_API_KEY" in tgw_*) ;; *) echo "no run token" >&2; exit 5;; esac
case " $* " in *" --print "*" --model claude-sonnet "*) ;; *) echo "not headless: $*" >&2; exit 6;; esac
sed -i 's/a - b/a + b/' src/lib.rs
reply=$(wget -q -O- -T 20 --header "x-api-key: $ANTHROPIC_API_KEY" --header "content-type: application/json" \
  --post-data '{"model":"claude-sonnet"}' "$ANTHROPIC_BASE_URL/v1/messages")
echo "gateway: $reply" > notes.txt
printf '%s\n' '{"type":"result","subtype":"success","is_error":false,"result":"Fixed add.","usage":{"input_tokens":12,"output_tokens":40}}'
"#;

/// Stands in for Codex CLI, which finds the gateway only through the model provider that
/// `-c` defines.
const CODEX: &str = r#"
input=$(cat)
case "$input" in "Fix add

---

When you are done: "*) ;; *) echo "the task is not on stdin: $input" >&2; exit 3;; esac
case "$CODEX_API_KEY" in tgw_*) ;; *) echo "no run token" >&2; exit 5;; esac
base=""
for arg in "$@"; do
  case "$arg" in model_providers.tollgate.base_url=*) base=${arg#*=}; base=${base#\"}; base=${base%\"};; esac
done
[ -n "$base" ] || { echo "no base URL: $*" >&2; exit 6; }
sed -i 's/a - b/a + b/' src/lib.rs
reply=$(wget -q -O- -T 20 --header "authorization: Bearer $CODEX_API_KEY" --header "content-type: application/json" \
  --post-data '{"model":"gpt-codex"}' "$base/responses")
echo "gateway: $reply" > notes.txt
printf '%s\n' '{"type":"thread.started","thread_id":"t-1"}' \
  '{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"Fixed add."}}' \
  '{"type":"turn.completed","usage":{"input_tokens":10,"cached_input_tokens":0,"output_tokens":5}}'
"#;

/// Stands in for Gemini CLI, which finds the gateway through `GOOGLE_GEMINI_BASE_URL` and
/// names a helper model of its own in the path, as the real one does for small tasks.
const GEMINI: &str = r#"
input=$(cat)
case "$input" in "Fix add

---

When you are done: "*) ;; *) echo "the task is not on stdin: $input" >&2; exit 3;; esac
case "$GEMINI_API_KEY" in tgw_*) ;; *) echo "no run token" >&2; exit 5;; esac
[ -z "$GOOGLE_API_KEY" ] || { echo "a second key" >&2; exit 4; }
case " $* " in *" --approval-mode yolo "*" --model gemini-pro "*) ;; *) echo "not headless: $*" >&2; exit 6;; esac
[ -n "$GOOGLE_GEMINI_BASE_URL" ] || { echo "no base URL" >&2; exit 6; }
sed -i 's/a - b/a + b/' src/lib.rs
reply=$(wget -q -O- -T 20 --header "x-goog-api-key: $GEMINI_API_KEY" --header "content-type: application/json" \
  --post-data '{"contents":[]}' "$GOOGLE_GEMINI_BASE_URL/v1beta/models/gemini-flash-lite:streamGenerateContent?alt=sse")
echo "gateway: $reply" > notes.txt
printf '%s\n' '{"response":"Fixed add.","stats":{"models":{}}}'
"#;

/// An ACP agent that reads the task from its prompt and answers without changing anything.
const ACP_AGENT: &str = r#"
[ -z "$TOLLGATE_TICKET" ] || { echo "the task is in the environment" >&2; exit 4; }
read -r line
printf '%s\n' '{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1,"agentCapabilities":{},"authMethods":[]}}'
read -r line
printf '%s\n' '{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s-1"}}'
read -r line
case "$line" in *'"text":"Fix add"'*) ;; *) echo "no task in the prompt: $line" >&2; exit 3;; esac
printf '%s\n' '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"add subtracts instead of adding."}}}}'
printf '%s\n' '{"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}'
while read -r line; do :; done
"#;

fn build(agent: &str) -> NewRun {
    NewRun {
        ticket: "Fix add".into(),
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

/// The command line the journal recorded for the agent.
async fn recorded_command(run: &AgentRun) -> laravel::Result<Vec<String>> {
    let event = RunEvent::first_where(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq("agent.finished"))
        .await?
        .expect("the agent finished");
    let payload: Value = serde_json::from_str(&event.payload).unwrap();
    Ok(serde_json::from_value(payload["command"].clone()).unwrap())
}

// Acceptance (M2): Claude Code runs headless with the task on stdin, holds only the run's
// gateway token, and reaches its model only through the gateway.
#[laravel::test(app = docker_app)]
async fn claude_code_gets_the_task_on_stdin_and_only_the_run_token(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let asked = answer_one(r#"{"id":"msg_from_the_gateway"}"#);
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    route(&organization, ModelProvider::Anthropic, "claude-sonnet").await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", CLAUDE_CODE, "claude"]).await?;

    let run = runs::submit(&project, &engineer, build("claude-code")).await?;

    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    let patch = run.patch_text().unwrap();
    assert!(patch.contains("+gateway: {\"id\":\"msg_from_the_gateway\"}"), "{patch}");
    let asked = asked.join().unwrap();
    assert!(asked.starts_with("POST /api/gateway/v1/messages "), "{asked}");
    assert!(asked.to_ascii_lowercase().contains("x-api-key: tgw_"), "{asked}");

    let command = recorded_command(&run).await?;
    assert_eq!(command[3..5], ["claude", "--print"]);
    assert_eq!(
        command.last().map(String::as_str),
        Some("Carry out the task given in the piped input.")
    );
    assert!(!command[4..].iter().any(|arg| arg.contains("Fix add")), "{command:?}");
    Ok(())
}

// Acceptance (M2): Codex CLI is pointed at the gateway through its own documented
// setting, and holds only the run's token, as `CODEX_API_KEY`.
#[laravel::test(app = docker_app)]
async fn codex_reaches_the_gateway_through_its_own_setting(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let asked = answer_one(r#"{"id":"resp_from_the_gateway"}"#);
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    route(&organization, ModelProvider::Openai, "gpt-codex").await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", CODEX, "codex"]).await?;

    let run = runs::submit(&project, &engineer, build("codex")).await?;

    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    assert!(
        run.patch_text()
            .unwrap()
            .contains("+gateway: {\"id\":\"resp_from_the_gateway\"}")
    );
    let asked = asked.join().unwrap();
    assert!(asked.starts_with("POST /api/gateway/v1/responses "), "{asked}");
    assert!(
        asked.to_ascii_lowercase().contains("authorization: bearer tgw_"),
        "{asked}"
    );
    Ok(())
}

// Acceptance (M2): Gemini CLI reaches the gateway through `GOOGLE_GEMINI_BASE_URL` and
// holds only the run's token, as `GEMINI_API_KEY`.
#[laravel::test(app = docker_app)]
async fn gemini_reaches_the_gateway_through_its_own_setting(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let asked = answer_one(r#"{"id":"gemini_from_the_gateway"}"#);
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    route(&organization, ModelProvider::Google, "gemini-pro").await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", GEMINI, "gemini"]).await?;

    let run = runs::submit(&project, &engineer, build("gemini")).await?;

    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    assert!(
        run.patch_text()
            .unwrap()
            .contains("+gateway: {\"id\":\"gemini_from_the_gateway\"}")
    );
    let asked = asked.join().unwrap();
    assert!(
        asked.starts_with("POST /api/gateway/v1beta/models/gemini-flash-lite:streamGenerateContent?alt=sse "),
        "{asked}"
    );
    assert!(asked.to_ascii_lowercase().contains("x-goog-api-key: tgw_"), "{asked}");
    Ok(())
}

// Acceptance (M2): an ACP agent gets the task as its prompt, and its answer is an
// analyze run's findings.
#[laravel::test(app = common::app)]
async fn an_acp_agent_answers_an_analyze_run(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["sh", "-c", ACP_AGENT]).await?;

    let run = runs::submit(
        &project,
        &engineer,
        NewRun {
            mode: RunMode::Analyze,
            ..build("acp")
        },
    )
    .await?;

    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::Completed, "{:?}", run.failure);
    assert_eq!(run.findings.as_deref(), Some("add subtracts instead of adding."));
    Ok(())
}

// A CLI that reports an error fails the run, with the CLI's reason and without its key.
#[laravel::test(app = common::app)]
async fn a_cli_that_fails_says_why(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    route(&organization, ModelProvider::Anthropic, "claude-sonnet").await?;
    let repo = demo_repo(&mut scratch);
    let fails = r#"cat > /dev/null
printf '{"type":"result","subtype":"success","is_error":true,"result":"API Error: 403 for key %s"}\n' "$ANTHROPIC_API_KEY"
exit 1"#;
    let project = project(&organization, &repo, &["sh", "-c", fails, "claude"]).await?;

    let run = runs::submit(&project, &engineer, build("claude-code")).await?;

    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::Failed);
    let failure = run.failure.unwrap();
    assert!(
        failure.starts_with("The agent failed: ") && failure.contains("API Error: 403 for key [redacted]"),
        "{failure}"
    );
    assert!(!failure.contains("tgw_"), "the run's token is never kept: {failure}");
    assert!(run.settled_at.is_some() && run.gateway_token_hash.is_none());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_run_names_an_agent_tollgate_can_run_with_a_route_it_can_call(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let (_, token) = tokens::issue(&engineer, "ci", vec![Scope::SubmitRuns], 30).await?;
    active_rules(&organization, org_rules()).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["true"]).await?;
    let without_command = create!(Project {
        organization_id: organization.id,
        name: "no-command",
        code_host: CodeHost::Local,
        repo: repo.display().to_string(),
        default_branch: "main",
        data_class: "internal",
        image: common::IMAGE,
        agent_command: Vec::<String>::new(),
    })
    .await?;
    let submit = |project_id: u64, agent: &str| serde_json::json!({ "project_id": project_id, "ticket": "Fix add", "mode": "build", "agent": agent });

    app.post("/api/runs")
        .token(&token)
        .json(submit(project.id, "claude"))
        .await
        .assert_status(422)
        .assert_see("Tollgate has no agent named");
    app.post("/api/runs")
        .token(&token)
        .json(submit(project.id, "gemini"))
        .await
        .assert_status(422)
        .assert_see("calls google models, and the organization has no model route");
    for agent in ["acp", "command"] {
        app.post("/api/runs")
            .token(&token)
            .json(submit(without_command.id, agent))
            .await
            .assert_status(422)
            .assert_see("no command that starts an agent");
    }
    // A CLI calls its vendor's models, so it needs a route to them.
    app.post("/api/runs")
        .token(&token)
        .json(submit(project.id, "claude-code"))
        .await
        .assert_status(422)
        .assert_see("calls anthropic models, and the organization has no model route");
    route(&organization, ModelProvider::Openai, "gpt-codex").await?;
    app.post("/api/runs")
        .token(&token)
        .json(submit(project.id, "claude-code"))
        .await
        .assert_status(422)
        .assert_see("gpt-codex: the agent calls only anthropic models");

    assert_eq!(
        AgentRun::query()
            .filter(AgentRun::project_id.eq(project.id))
            .count()
            .await?,
        0
    );
    Ok(())
}
