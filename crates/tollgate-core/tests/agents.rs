//! Agent adapters end to end, with fake agents written in `sh`: an Agent Client Protocol
//! agent driven over its standard input and output inside the sandbox, and the headless
//! CLIs getting their prompt on standard input and only their own model key.
//!
//! Docker tests skip when Docker is missing, unless `TOLLGATE_REQUIRE_DOCKER=1` (as in CI).

mod common;

use std::time::Duration;

use common::{TEST_IMAGE, TempDir, docker_ready, read, write};
use tollgate_core::agent::{self, Cli, Usage, acp};
use tollgate_core::sandbox::{DockerSandbox, EXIT_GRACE, Exit, Image, LocalSandbox, RunSpec, Sandbox, Secret};

const PROMPT: &str = "Fix add so the test passes.";
const KEY: &str = "k-test-123";
const FIXED: &str = "pub fn add(a: i32, b: i32) -> i32 { a + b }\n";

fn sandboxes() -> Vec<Box<dyn Sandbox>> {
    let mut sandboxes: Vec<Box<dyn Sandbox>> = Vec::new();
    if cfg!(unix) {
        sandboxes.push(Box::new(LocalSandbox::new(Some("local")).unwrap()));
    }
    if docker_ready() {
        sandboxes.push(Box::new(DockerSandbox::new()));
    }
    sandboxes
}

/// Stands in for the agent's copy of a sealed tree.
fn work_tree() -> TempDir {
    let work = TempDir::new("agent-work");
    write(
        work.path(),
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a - b }\n",
    );
    write(work.path(), "tests/add.rs", "assert_eq!(add(2, 2), 4);\n");
    work
}

fn spec(work: &TempDir, script: &str) -> RunSpec {
    let mut spec = RunSpec::new(Image::pinned(TEST_IMAGE).unwrap(), work.path(), &["sh", "-c", script]);
    spec.timeout = Duration::from_secs(60);
    spec
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A well-behaved ACP agent. It checks every message the client sends, so a wrong field
/// ends the run with a non-zero status and a reason on stderr. It fixes the bug only if
/// the client grants the edit, asks for a file-system method the client never offered,
/// and exits when its input closes.
const ACP_AGENT: &str = r#"
say() { printf '%s\n' "$1"; }
expect() { read -r line || { echo "input closed before $1" >&2; exit 9; }
  case "$line" in *"$2"*) ;; *) echo "bad $1: $line" >&2; exit 3;; esac; }

[ "$TEST_MODEL_KEY" = k-test-123 ] || { echo "no model key" >&2; exit 4; }
env | grep -q CARGO && { echo "host environment leaked" >&2; exit 4; }

expect initialize '"id":0,"method":"initialize","params":{"protocolVersion":1,"clientCapabilities":{"fs":{"readTextFile":false,"writeTextFile":false},"terminal":false}'
say '{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":false},"authMethods":[]}}'

expect session/new "\"id\":1,\"method\":\"session/new\",\"params\":{\"cwd\":\"$PWD\",\"mcpServers\":[]}"
say '{"jsonrpc":"2.0","id":1,"result":{"sessionId":"sess-1"}}'

expect session/prompt '"id":2,"method":"session/prompt","params":{"sessionId":"sess-1","prompt":[{"type":"text","text":"Fix add so the test passes."}]}'
say '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"sess-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Fixed "}}}}'
say '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"sess-1","update":{"sessionUpdate":"tool_call","toolCallId":"call-1","title":"Edit src/lib.rs","kind":"edit","status":"pending"}}}'
say '{"jsonrpc":"2.0","id":"perm-1","method":"session/request_permission","params":{"sessionId":"sess-1","toolCall":{"toolCallId":"call-1"},"options":[{"optionId":"always","name":"Always allow","kind":"allow_always"},{"optionId":"once","name":"Allow once","kind":"allow_once"},{"optionId":"no","name":"Reject","kind":"reject_once"}]}}'
expect permission '"id":"perm-1","result":{"outcome":{"outcome":"selected","optionId":"once"}}'
say 'pub fn add(a: i32, b: i32) -> i32 { a + b }' > src/lib.rs

say '{"jsonrpc":"2.0","id":9,"method":"fs/read_text_file","params":{"sessionId":"sess-1","path":"/etc/passwd"}}'
expect fs/read_text_file '"id":9,"error":{"code":-32601,'

say '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"sess-1","update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"not part of the answer"}}}}'
say '{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"sess-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"the bug ✓"}}}}'
say '{"jsonrpc":"2.0","id":2,"result":{"stopReason":"end_turn"}}'

while read -r line; do :; done
exit 0
"#;

// Acceptance (M2): any ACP agent runs over JSON-RPC on stdio, inside the sandbox, with
// only the routed model's key.
#[test]
fn an_acp_agent_runs_a_prompt_turn_over_stdio_in_the_sandbox() {
    for sandbox in sandboxes() {
        let work = work_tree();
        let mut spec = spec(&work, ACP_AGENT);
        agent::give_key(&mut spec, "TEST_MODEL_KEY", Secret::new(KEY)).unwrap();

        let report = acp::run(sandbox.as_ref(), &spec, PROMPT, None).unwrap();
        let stderr = text(&report.outcome.stderr);
        assert!(report.succeeded(), "{}: {:?} {stderr}", sandbox.name(), report.error);
        assert_eq!(report.outcome.exit, Exit::Code(0), "{stderr}");
        assert_eq!(report.result.as_deref(), Some("Fixed the bug \u{2713}"));
        assert_eq!(report.usage, None, "ACP reports no billed tokens");
        assert_eq!(read(work.path(), "src/lib.rs"), FIXED, "{}", sandbox.name());
        assert!(text(&report.outcome.stdout).contains("session/request_permission"));
    }
}

#[test]
fn an_acp_agent_that_breaks_the_protocol_is_stopped() {
    for sandbox in sandboxes() {
        let work = work_tree();
        // Prints something that is not JSON-RPC, then ignores its input closing.
        let spec = spec(&work, "read -r line; echo 'hello, I am an agent'; sleep 300");

        let report = acp::run(sandbox.as_ref(), &spec, PROMPT, None).unwrap();
        assert!(!report.succeeded());
        let error = report.error.unwrap();
        assert!(error.contains("not JSON"), "{}: {error}", sandbox.name());
        assert_eq!(report.outcome.exit, Exit::Stopped, "{}", sandbox.name());
        assert!(report.outcome.duration >= EXIT_GRACE);
        assert!(
            report.outcome.duration < Duration::from_secs(40),
            "{:?}",
            report.outcome.duration
        );
    }
}

#[test]
fn an_acp_agent_that_never_answers_times_out() {
    for sandbox in sandboxes() {
        let work = work_tree();
        let mut spec = spec(&work, "sleep 300");
        spec.timeout = Duration::from_secs(2);

        let report = acp::run(sandbox.as_ref(), &spec, PROMPT, None).unwrap();
        assert_eq!(report.outcome.exit, Exit::TimedOut, "{}", sandbox.name());
        assert!(report.error.unwrap().contains("timed out"));
        assert!(
            report.outcome.duration < Duration::from_secs(40),
            "{:?}",
            report.outcome.duration
        );
    }
}

#[test]
fn an_acp_agent_that_refuses_a_request_fails_the_run() {
    for sandbox in sandboxes() {
        let work = work_tree();
        let spec = spec(
            &work,
            r#"read -r line
            printf '%s\n' '{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}'
            read -r line
            printf '%s\n' '{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"Authentication required"}}'
            while read -r line; do :; done"#,
        );

        let report = acp::run(sandbox.as_ref(), &spec, PROMPT, None).unwrap();
        assert_eq!(report.outcome.exit, Exit::Code(0));
        let error = report.error.unwrap();
        assert!(
            error.contains("session/new") && error.contains("Authentication required"),
            "{}: {error}",
            sandbox.name()
        );
    }
}

/// Offers two models, starting on the first, and works only if the client picks the
/// second before the prompt.
const ACP_AGENT_WITH_MODELS: &str = r#"
say() { printf '%s\n' "$1"; }
expect() { read -r line || { echo "input closed before $1" >&2; exit 9; }
  case "$line" in *"$2"*) ;; *) echo "bad $1: $line" >&2; exit 3;; esac; }

expect initialize '"method":"initialize"'
say '{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}'
expect session/new '"method":"session/new"'
say '{"jsonrpc":"2.0","id":1,"result":{"sessionId":"sess-1","configOptions":[{"id":"model","name":"Model","category":"model","type":"select","currentValue":"model-1","options":[{"value":"model-1","name":"Model 1"},{"value":"model-2","name":"Model 2"}]}]}}'
expect session/set_config_option '"id":2,"method":"session/set_config_option","params":{"sessionId":"sess-1","configId":"model","value":"model-2"}'
say '{"jsonrpc":"2.0","id":2,"result":{"configOptions":[]}}'
expect session/prompt '"id":3,"method":"session/prompt"'
say '{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}'
while read -r line; do :; done
"#;

#[test]
fn an_acp_agent_is_asked_for_the_routed_model_when_it_offers_it() {
    for sandbox in sandboxes() {
        let work = work_tree();
        let spec = spec(&work, ACP_AGENT_WITH_MODELS);

        let report = acp::run(sandbox.as_ref(), &spec, PROMPT, Some("model-2")).unwrap();
        let stderr = text(&report.outcome.stderr);
        assert!(report.succeeded(), "{}: {:?} {stderr}", sandbox.name(), report.error);

        // A model the agent doesn't offer is never asked for: the prompt comes next.
        let report = acp::run(sandbox.as_ref(), &spec, PROMPT, Some("model-9")).unwrap();
        let stderr = text(&report.outcome.stderr);
        assert!(
            stderr.contains(r#"bad session/set_config_option: {"jsonrpc":"2.0","id":2,"method":"session/prompt""#),
            "{}: {stderr}",
            sandbox.name()
        );
    }
}

#[test]
fn an_acp_agent_on_another_protocol_version_is_refused() {
    for sandbox in sandboxes() {
        let work = work_tree();
        let spec = spec(
            &work,
            r#"read -r line
            printf '%s\n' '{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":2}}'
            while read -r line; do echo "UNEXPECTED $line" >&2; done"#,
        );

        let report = acp::run(sandbox.as_ref(), &spec, PROMPT, None).unwrap();
        assert!(report.error.unwrap().contains("version 2"));
        assert!(
            !text(&report.outcome.stderr).contains("UNEXPECTED"),
            "nothing is sent after the refusal"
        );
    }
}

/// Stands in for a headless CLI: checks that it got the prompt on stdin, its own key and
/// nothing else from the host, then prints `@OUTPUT@`.
const FAKE_CLI: &str = r#"
input=$(cat)
[ "$input" = "Fix add so the test passes." ] || { echo "$0: prompt not on stdin: $input" >&2; exit 3; }
[ "$@KEY@" = k-test-123 ] || { echo "$0: no model key in @KEY@" >&2; exit 4; }
[ "$HOME" = /tmp ] || { echo "$0: HOME is $HOME" >&2; exit 5; }
env | grep -q CARGO && { echo "$0: host environment leaked" >&2; exit 6; }
case " $* " in *" Fix add "*) echo "$0: prompt on the command line" >&2; exit 7;; esac
printf '%s\n' '@OUTPUT@'
"#;

fn fake_output(cli: Cli) -> &'static str {
    match cli {
        Cli::ClaudeCode => {
            r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":2100,"num_turns":3,"result":"Fixed the bug.","session_id":"s-1","total_cost_usd":0.012,"usage":{"input_tokens":12,"output_tokens":40,"cache_creation_input_tokens":100,"cache_read_input_tokens":900}}"#
        }
        Cli::Codex => {
            r#"{"type":"thread.started","thread_id":"t-1"}
{"type":"turn.started"}
{"type":"item.completed","item":{"id":"item_0","type":"command_execution","command":"cargo test","aggregated_output":"ok","exit_code":0,"status":"completed"}}
{"type":"item.completed","item":{"id":"item_1","type":"agent_message","text":"Fixed the bug."}}
{"type":"turn.completed","usage":{"input_tokens":1012,"cached_input_tokens":900,"output_tokens":40,"reasoning_output_tokens":8}}"#
        }
        Cli::Gemini => {
            r#"{
  "session_id": "s-1",
  "response": "Fixed the bug.",
  "stats": {
    "models": {
      "gemini-2.5-pro": {
        "api": { "totalRequests": 2, "totalErrors": 0, "totalLatencyMs": 1800 },
        "tokens": { "input": 112, "prompt": 1012, "candidates": 30, "total": 1052, "cached": 900, "thoughts": 10, "tool": 0 }
      }
    }
  }
}"#
        }
    }
}

// Acceptance (M2): Claude Code, Codex CLI and Gemini CLI run through their headless
// modes, with the prompt on stdin (never on the command line) and only the routed key.
#[test]
fn headless_clis_get_the_prompt_on_stdin_and_only_their_own_key() {
    for sandbox in sandboxes() {
        for cli in [Cli::ClaudeCode, Cli::Codex, Cli::Gemini] {
            let work = work_tree();
            let mut spec = spec(&work, "true");
            cli.prepare(&mut spec, PROMPT, Some("test-model"), Secret::new(KEY))
                .unwrap();
            assert_eq!(spec.command[0], cli.program());
            assert_eq!(spec.secrets.keys().collect::<Vec<_>>(), [cli.key_variable()]);

            // Run the fake in place of the real program, with the same arguments.
            let script = FAKE_CLI
                .replace("@KEY@", cli.key_variable())
                .replace("@OUTPUT@", fake_output(cli));
            let mut command = vec!["sh".to_string(), "-c".to_string(), script];
            command.append(&mut spec.command);
            spec.command = command;

            let report = cli.parse(sandbox.run(&spec).unwrap());
            let stderr = text(&report.outcome.stderr);
            assert!(
                report.succeeded(),
                "{} {cli:?}: {:?} {stderr}",
                sandbox.name(),
                report.error
            );
            assert_eq!(report.result.as_deref(), Some("Fixed the bug."), "{cli:?}");
            assert_eq!(
                report.usage,
                Some(Usage {
                    input_tokens: 1012,
                    cached_input_tokens: 900,
                    output_tokens: 40,
                }),
                "{cli:?}"
            );
        }
    }
}

#[test]
fn a_headless_cli_that_fails_is_reported_with_its_reason() {
    for sandbox in sandboxes() {
        let work = work_tree();
        let mut spec = spec(&work, "true");
        Cli::Gemini.prepare(&mut spec, PROMPT, None, Secret::new(KEY)).unwrap();
        let output = r#"{"error":{"type":"FatalTurnLimitedError","message":"Reached max session turns","code":53}}"#;
        let mut command = vec![
            "sh".to_string(),
            "-c".to_string(),
            format!("cat > /dev/null; printf '%s\\n' '{output}'; exit 53"),
        ];
        command.append(&mut spec.command);
        spec.command = command;

        let report = Cli::Gemini.parse(sandbox.run(&spec).unwrap());
        assert_eq!(report.outcome.exit, Exit::Code(53));
        assert!(!report.succeeded());
        let error = report.error.unwrap();
        assert!(
            error.contains("53") && error.contains("turn limit") && error.contains("Reached max session turns"),
            "{}: {error}",
            sandbox.name()
        );
    }
}
