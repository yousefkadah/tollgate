//! Claude Code, Codex CLI and Gemini CLI in their headless modes.
//!
//! Each CLI gets a fixed command line: flags, and a model name if one was routed. The
//! task itself goes on standard input, never on the command line, so ticket text can
//! never pass the CLI a flag, run into argument-length limits or show up in process
//! lists. Claude Code and Gemini CLI read piped input as context for a short fixed
//! prompt that points at it; Codex reads its whole prompt from standard input when the
//! prompt argument is `-`.
//!
//! The CLIs' own permission prompts and sandboxes are off: nobody is there to answer a
//! prompt, and the Tollgate sandbox around the CLI is the boundary (DECISIONS.md, 0021).
//! `HOME` defaults to `/tmp`, the only writable place outside the work tree, so each CLI
//! keeps its state there and it disappears with the run.
//!
//! Flags and output formats were checked against each CLI's documentation in December
//! 2026, and against the source where the documentation names fields without spelling
//! them out:
//!
//! - Claude Code: <https://code.claude.com/docs/en/headless>,
//!   <https://code.claude.com/docs/en/cli-reference>,
//!   <https://code.claude.com/docs/en/permission-modes>,
//!   <https://code.claude.com/docs/en/env-vars>; the result message and its usage fields
//!   in <https://code.claude.com/docs/en/agent-sdk/typescript>.
//! - Codex CLI: <https://learn.chatgpt.com/docs/non-interactive-mode> (formerly
//!   developers.openai.com/codex/noninteractive),
//!   <https://learn.chatgpt.com/docs/developer-commands?surface=cli>,
//!   <https://learn.chatgpt.com/codex/agent-approvals-security>; the JSONL events in
//!   `codex-rs/exec/src/exec_events.rs` and the prompt-from-stdin rule in
//!   `codex-rs/exec/src/cli.rs` of <https://github.com/openai/codex>.
//! - Gemini CLI: <https://geminicli.com/docs/cli/headless/>,
//!   <https://geminicli.com/docs/cli/cli-reference/>,
//!   <https://geminicli.com/docs/cli/trusted-folders/>,
//!   <https://geminicli.com/docs/get-started/authentication/>; the JSON fields in
//!   `packages/core/src/output/types.ts` and `packages/core/src/telemetry/uiTelemetry.ts`
//!   of <https://github.com/google-gemini/gemini-cli>.
//!
//! Base URLs ([`Cli::point_at`]), checked December 2026: `ANTHROPIC_BASE_URL` in
//! <https://code.claude.com/docs/en/env-vars>; `model_providers` in
//! <https://learn.chatgpt.com/docs/config-file/config-reference> and `-c key=value` in
//! <https://learn.chatgpt.com/docs/developer-commands?surface=cli>;
//! `GOOGLE_GEMINI_BASE_URL` in `packages/core/src/core/contentGenerator.ts` of the
//! Gemini CLI repository. Its documentation still says the URL must use HTTPS unless it
//! is a loopback address, but the check was removed in April 2026 (pull request 26234,
//! "Allow non-https proxy urls to support container environments").
//!
//! Running each real CLI through the gateway (`tests/agent_images.rs`) turned up two
//! things the documentation does not say. Codex's built-in OpenAI provider opens a
//! WebSocket to `/responses` before falling back to HTTPS, and config cannot turn that
//! off (`supports_websockets` in `codex-rs/model-provider-info`); a provider of
//! Tollgate's own defaults to plain requests and reads its key from `CODEX_API_KEY`.
//! Gemini CLI 0.74 picks a `gateway` auth type whenever `GOOGLE_GEMINI_BASE_URL` is set,
//! and its headless mode then stops with "Invalid auth method selected" unless the
//! settings name `gemini-api-key`, which honors the same base URL; Tollgate's Gemini
//! image sets it in its system settings.
//!
//! Codex's web search is a tool that runs at OpenAI, which the gateway refuses
//! ([`crate::gateway`]), and Codex declares it in every request unless the `web_search`
//! setting is `"disabled"` (`codex-rs/core/src/tools/hosted_spec.rs`). With
//! `danger-full-access` it would otherwise be live search, so the command turns it off.
//! Claude Code and Gemini CLI declare provider-side search only in a call of its own
//! when the model asks to search, so only that call is refused.

use super::{Report, Usage, give_key, report};
use crate::json::{self, Value};
use crate::sandbox::{Outcome, RunSpec, Secret};
use crate::{Error, Result};

/// The model provider Codex runs are given, so they reach the gateway with ordinary HTTP
/// requests: Codex's built-in OpenAI provider first tries a WebSocket, which the gateway
/// refuses.
const CODEX_PROVIDER: &str = "tollgate";

/// The fixed prompt for CLIs that take piped input as context for a prompt.
const PIPED_TASK: &str = "Carry out the task given in the piped input.";

/// A coding agent CLI with a headless mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cli {
    /// Anthropic's Claude Code (`claude`).
    ClaudeCode,
    /// OpenAI's Codex CLI (`codex`).
    Codex,
    /// Google's Gemini CLI (`gemini`).
    Gemini,
}

impl Cli {
    /// The program to run, found on the image's `PATH`.
    pub fn program(self) -> &'static str {
        match self {
            Cli::ClaudeCode => "claude",
            Cli::Codex => "codex",
            Cli::Gemini => "gemini",
        }
    }

    /// The environment variable the CLI reads its model key from in headless mode.
    pub fn key_variable(self) -> &'static str {
        match self {
            // "In non-interactive mode (-p), the key is always used when present."
            Cli::ClaudeCode => "ANTHROPIC_API_KEY",
            // The key variable for `codex exec`, set only for the one invocation.
            Cli::Codex => "CODEX_API_KEY",
            Cli::Gemini => "GEMINI_API_KEY",
        }
    }

    /// The provider whose models the CLI calls, as model routes name it.
    pub fn provider(self) -> &'static str {
        match self {
            Cli::ClaudeCode => "anthropic",
            Cli::Codex => "openai",
            Cli::Gemini => "google",
        }
    }

    /// Sends the CLI's model calls to `base_url` instead of its vendor's API, through the
    /// CLI's documented setting: `ANTHROPIC_BASE_URL` for Claude Code, a model provider
    /// of Tollgate's own for Codex (defined with `-c` for this run only), and
    /// `GOOGLE_GEMINI_BASE_URL` for Gemini CLI. Codex expects its base URL to end in
    /// `/v1`.
    ///
    /// Call it after [`Cli::prepare`]. Nothing changes if it fails.
    pub fn point_at(self, spec: &mut RunSpec, base_url: &str) -> Result<()> {
        check_base_url(base_url)?;
        match self {
            Cli::ClaudeCode => {
                spec.env.insert("ANTHROPIC_BASE_URL".into(), base_url.into());
            }
            Cli::Codex => {
                if spec.command.get(..2) != Some(&["codex".to_string(), "exec".to_string()][..]) {
                    return Err(Error::InvalidRunSpec {
                        reason: "prepare the Codex run before pointing it at a base URL".into(),
                    });
                }
                // Quoted, so each value parses as a TOML string.
                let settings = [
                    format!("model_provider=\"{CODEX_PROVIDER}\""),
                    format!("model_providers.{CODEX_PROVIDER}.name=\"Tollgate\""),
                    format!("model_providers.{CODEX_PROVIDER}.base_url=\"{base_url}\""),
                    format!("model_providers.{CODEX_PROVIDER}.env_key=\"{}\"", self.key_variable()),
                ];
                let flags = settings.into_iter().flat_map(|setting| ["-c".to_string(), setting]);
                spec.command.splice(2..2, flags);
            }
            Cli::Gemini => {
                spec.env.insert("GOOGLE_GEMINI_BASE_URL".into(), base_url.into());
            }
        }
        Ok(())
    }

    /// The command line for a headless run, with `model` if one was routed.
    pub fn command(self, model: Option<&str>) -> Result<Vec<String>> {
        let mut command = match self {
            // `--permission-mode bypassPermissions` is `--dangerously-skip-permissions`,
            // documented for "a container, VM, or the sandbox runtime ... as a non-root user".
            Cli::ClaudeCode => vec![
                "claude",
                "--print",
                "--output-format",
                "json",
                "--permission-mode",
                "bypassPermissions",
                "--no-session-persistence",
            ],
            // With the container as the boundary, `danger-full-access` keeps Codex from
            // building a second sandbox layer that the container's restrictions block.
            Cli::Codex => vec![
                "codex",
                "exec",
                "--json",
                "--sandbox",
                "danger-full-access",
                "--skip-git-repo-check",
                "--ephemeral",
                "-c",
                "web_search=\"disabled\"",
            ],
            // `--skip-trust` trusts the workspace for this session; in an untrusted
            // folder Gemini CLI downgrades `yolo` to prompting, and nobody can answer.
            Cli::Gemini => vec![
                "gemini",
                "--output-format",
                "json",
                "--approval-mode",
                "yolo",
                "--skip-trust",
            ],
        };
        if let Some(model) = model {
            check_model(model)?;
            command.extend(["--model", model]);
        }
        match self {
            Cli::ClaudeCode => command.push(PIPED_TASK),
            // "If not provided as an argument (or if `-` is used), instructions are read from stdin."
            Cli::Codex => command.push("-"),
            Cli::Gemini => command.extend(["--prompt", PIPED_TASK]),
        }
        Ok(command.into_iter().map(String::from).collect())
    }

    /// Prepares `spec` to run this CLI on `prompt`: sets the command line, puts the
    /// prompt on standard input, sets `HOME` to `/tmp` unless it is already set, and
    /// gives the CLI `key` as its only secret.
    ///
    /// The rest of `spec` (image, work tree, read-only paths, network, limits) stays as
    /// the caller set it. Nothing changes if this fails.
    pub fn prepare(self, spec: &mut RunSpec, prompt: &str, model: Option<&str>, key: Secret) -> Result<()> {
        if prompt.trim().is_empty() {
            return Err(Error::InvalidRunSpec {
                reason: "the prompt is empty".into(),
            });
        }
        let command = self.command(model)?;
        give_key(spec, self.key_variable(), key)?;
        spec.command = command;
        spec.input = prompt.to_string();
        spec.env.entry("HOME".into()).or_insert_with(|| "/tmp".into());
        if self == Cli::ClaudeCode {
            // Turns off auto-updates, telemetry and error reporting: the sandbox has no
            // network but the model route, and nothing else should try to use it.
            spec.env
                .insert("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC".into(), "1".into());
        }
        Ok(())
    }

    /// Reads the outcome of a run prepared with [`Cli::prepare`].
    pub fn parse(self, outcome: Outcome) -> Report {
        let stdout = String::from_utf8_lossy(&outcome.stdout).into_owned();
        let read = match self {
            Cli::ClaudeCode => claude(&stdout),
            Cli::Codex => codex(&stdout),
            Cli::Gemini => gemini(&stdout),
        };
        let meaning = match self {
            Cli::Gemini => gemini_status,
            Cli::ClaudeCode | Cli::Codex => no_meaning,
        };
        report(outcome, read.result, read.error, read.usage, meaning)
    }
}

/// Model names go on the command line, so they must look like model names and never
/// like flags.
fn check_model(model: &str) -> Result<()> {
    let valid = model.len() <= 200
        && model.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/@[]-".contains(&b));
    if !valid {
        return Err(Error::InvalidRunSpec {
            reason: format!("{model:?} is not a valid model name"),
        });
    }
    Ok(())
}

/// A base URL is plain `http` or `https` with no quotes, spaces, query or fragment, so it
/// can't break out of the config value it is written into.
fn check_base_url(url: &str) -> Result<()> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let valid = url.len() <= 2048
        && rest.is_some_and(|rest| {
            rest.bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'[')
                && rest
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~:/[]@%".contains(&b))
        });
    if !valid {
        return Err(Error::InvalidRunSpec {
            reason: format!("{url:?} is not a valid base URL"),
        });
    }
    Ok(())
}

/// What a CLI's output says.
#[derive(Debug, Default, PartialEq, Eq)]
struct Read {
    result: Option<String>,
    error: Option<String>,
    usage: Option<Usage>,
}

impl Read {
    fn failed(error: &str) -> Read {
        Read {
            error: Some(error.to_string()),
            ..Read::default()
        }
    }
}

fn no_meaning(_code: i32) -> Option<&'static str> {
    None
}

/// Gemini CLI's documented headless exit codes.
fn gemini_status(code: i32) -> Option<&'static str> {
    match code {
        1 => Some("general error or API failure"),
        42 => Some("input error"),
        53 => Some("turn limit exceeded"),
        _ => None,
    }
}

/// A count that may be missing or null, which means none. Anything else that is not a
/// non-negative integer makes the whole usage unreadable.
fn count(value: Option<&Value>) -> Option<u64> {
    match value {
        None | Some(Value::Null) => Some(0),
        Some(value) => value.as_u64(),
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_string)
}

/// Claude Code's `--output-format json`: one result message.
fn claude(stdout: &str) -> Read {
    let Ok(message) = json::parse(stdout.trim()) else {
        return Read::failed("the output is not a JSON result message");
    };
    if message.get("type").and_then(Value::as_str) != Some("result") {
        return Read::failed("the output is not a result message");
    }
    let Some(is_error) = message.get("is_error").and_then(Value::as_bool) else {
        return Read::failed("the result message has no is_error flag");
    };
    let subtype = message.get("subtype").and_then(Value::as_str).unwrap_or("");
    let result = text(message.get("result")).filter(|text| !text.is_empty());
    let usage = claude_usage(&message);
    // API errors such as a failed sign-in set `is_error` but keep the subtype `success`.
    if !is_error && subtype == "success" {
        return Read {
            result,
            error: None,
            usage,
        };
    }
    let errors: Vec<&str> = message
        .get("errors")
        .and_then(Value::as_array)
        .map(|errors| errors.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let detail = if !errors.is_empty() {
        errors.join("; ")
    } else {
        result.unwrap_or_else(|| "no details".to_string())
    };
    let error = if subtype.is_empty() || subtype == "success" {
        detail
    } else {
        format!("{subtype}: {detail}")
    };
    Read {
        result: None,
        error: Some(error),
        usage,
    }
}

/// Per-model totals (`modelUsage`) include subagents; `usage` covers only the main
/// loop, so it is the fallback. Anthropic counts cache reads and writes apart from
/// `input_tokens`.
fn claude_usage(message: &Value) -> Option<Usage> {
    let counts = |usage: &Value, [input, output, read, write]: [&str; 4]| {
        let input = usage.get(input)?.as_u64()?;
        let output = usage.get(output)?.as_u64()?;
        let read = count(usage.get(read))?;
        let write = count(usage.get(write))?;
        Some(Usage {
            input_tokens: input.saturating_add(read).saturating_add(write),
            cached_input_tokens: read,
            output_tokens: output,
        })
    };
    match message.get("modelUsage").and_then(Value::as_object) {
        Some(models) if !models.is_empty() => {
            let mut total = Usage::default();
            for (_, model) in models {
                total.add(counts(
                    model,
                    [
                        "inputTokens",
                        "outputTokens",
                        "cacheReadInputTokens",
                        "cacheCreationInputTokens",
                    ],
                )?);
            }
            Some(total)
        }
        _ => counts(
            message.get("usage")?,
            [
                "input_tokens",
                "output_tokens",
                "cache_read_input_tokens",
                "cache_creation_input_tokens",
            ],
        ),
    }
}

/// Codex's `exec --json`: one JSON event per line.
fn codex(stdout: &str) -> Read {
    let mut read = Read::default();
    let mut usage = Some(Usage::default());
    let mut completed = false;
    let mut failed = None;
    let mut last_error = None;
    let mut events = 0;
    for line in stdout.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let Ok(event) = json::parse(line) else {
            continue;
        };
        events += 1;
        match event.get("type").and_then(Value::as_str) {
            Some("item.completed") => {
                let item = event.get("item");
                if item.and_then(|item| item.get("type")).and_then(Value::as_str) == Some("agent_message") {
                    read.result = text(item.and_then(|item| item.get("text")));
                }
            }
            Some("turn.completed") => {
                completed = true;
                let turn = event.get("usage").and_then(|turn| {
                    Some(Usage {
                        // OpenAI counts cached tokens within `input_tokens`, and
                        // reasoning tokens within `output_tokens`.
                        input_tokens: turn.get("input_tokens")?.as_u64()?,
                        cached_input_tokens: count(turn.get("cached_input_tokens"))?,
                        output_tokens: turn.get("output_tokens")?.as_u64()?,
                    })
                });
                usage = usage.zip(turn).map(|(mut total, turn)| {
                    total.add(turn);
                    total
                });
            }
            Some("turn.failed") => {
                let message = text(event.get("error").and_then(|error| error.get("message")));
                failed = Some(message.unwrap_or_else(|| "the turn failed".to_string()));
            }
            // A stream error; a later completed turn means it was recovered from.
            Some("error") => last_error = text(event.get("message")),
            _ => {}
        }
    }
    read.error = failed.or_else(|| {
        (!completed).then(|| {
            last_error.unwrap_or_else(|| {
                if events == 0 {
                    "the output has no JSON events".to_string()
                } else {
                    "the output has no completed turn".to_string()
                }
            })
        })
    });
    read.usage = if completed { usage } else { None };
    read
}

/// Gemini CLI's `--output-format json`: one object with `response`, `stats` and
/// `error`.
fn gemini(stdout: &str) -> Read {
    let Ok(output) = json::parse(stdout.trim()) else {
        return Read::failed("the output is not JSON");
    };
    let result = text(output.get("response"));
    let error = output.get("error").map(|error| {
        let message = error.get("message").and_then(Value::as_str).unwrap_or("no details");
        match error.get("type").and_then(Value::as_str) {
            Some(kind) => format!("{kind}: {message}"),
            None => message.to_string(),
        }
    });
    let error = error.or_else(|| result.is_none().then(|| "the output has no response".to_string()));
    Read {
        result,
        error,
        usage: gemini_usage(&output),
    }
}

/// Gemini's `prompt` count includes cached tokens; tool-use prompts are input too, and
/// thinking tokens are output.
fn gemini_usage(output: &Value) -> Option<Usage> {
    let models = output.get("stats")?.get("models")?.as_object()?;
    let mut total = Usage::default();
    for (_, model) in models {
        let tokens = model.get("tokens")?;
        let prompt = tokens.get("prompt")?.as_u64()?;
        let candidates = tokens.get("candidates")?.as_u64()?;
        total.add(Usage {
            input_tokens: prompt.saturating_add(count(tokens.get("tool"))?),
            cached_input_tokens: count(tokens.get("cached"))?,
            output_tokens: candidates.saturating_add(count(tokens.get("thoughts"))?),
        });
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::tests::outcome;
    use crate::sandbox::{Exit, Image};

    fn spec() -> RunSpec {
        let image = Image::pinned(&format!("example/agent@sha256:{}", "a".repeat(64))).unwrap();
        RunSpec::new(image, "/runs/1/work", &["true"])
    }

    fn usage(input_tokens: u64, cached_input_tokens: u64, output_tokens: u64) -> Option<Usage> {
        Some(Usage {
            input_tokens,
            cached_input_tokens,
            output_tokens,
        })
    }

    #[test]
    fn each_cli_gets_its_documented_headless_command_line() {
        let cases = [
            (
                Cli::ClaudeCode,
                "claude --print --output-format json --permission-mode bypassPermissions \
                 --no-session-persistence --model claude-opus-5-5",
                &[PIPED_TASK][..],
            ),
            (
                Cli::Codex,
                "codex exec --json --sandbox danger-full-access --skip-git-repo-check --ephemeral \
                 -c web_search=\"disabled\" --model claude-opus-5-5",
                &["-"][..],
            ),
            (
                Cli::Gemini,
                "gemini --output-format json --approval-mode yolo --skip-trust --model claude-opus-5-5",
                &["--prompt", PIPED_TASK][..],
            ),
        ];
        for (cli, flags, tail) in cases {
            let mut expected: Vec<String> = flags.split_whitespace().map(String::from).collect();
            expected.extend(tail.iter().map(|s| s.to_string()));
            assert_eq!(cli.command(Some("claude-opus-5-5")).unwrap(), expected, "{cli:?}");
            assert_eq!(expected[0], cli.program());

            let without_model = cli.command(None).unwrap();
            assert!(!without_model.iter().any(|arg| arg == "--model"), "{cli:?}");
            assert_eq!(without_model.last(), expected.last());
        }
    }

    #[test]
    fn model_names_can_never_be_flags() {
        for model in [
            "gemini-2.5-pro",
            "opus",
            "sonnet[1m]",
            "gpt-5.5-codex",
            "models/gemini@001",
        ] {
            assert!(check_model(model).is_ok(), "{model}");
        }
        for model in [
            "",
            "--dangerously-skip-permissions",
            "-m",
            "a b",
            "a;b",
            "a\nb",
            &"m".repeat(201),
        ] {
            assert!(Cli::Codex.command(Some(model)).is_err(), "{model:?}");
        }
    }

    #[test]
    fn prepare_puts_the_prompt_on_stdin_and_hands_over_only_the_key() {
        let prompt = "--model evil\nFix add; then run `rm -rf /`";
        for cli in [Cli::ClaudeCode, Cli::Codex, Cli::Gemini] {
            let mut spec = spec();
            cli.prepare(&mut spec, prompt, Some("m-1"), Secret::new("k-1")).unwrap();
            assert_eq!(spec.command, cli.command(Some("m-1")).unwrap());
            assert!(spec.command.iter().all(|arg| !arg.contains("Fix add")), "{cli:?}");
            assert_eq!(spec.input, prompt);
            assert_eq!(spec.secrets.len(), 1);
            assert_eq!(spec.secrets[cli.key_variable()].expose(), "k-1");
            assert_eq!(spec.env["HOME"], "/tmp");
        }

        let mut spec = spec();
        spec.env.insert("HOME".into(), "/work/.home".into());
        Cli::ClaudeCode
            .prepare(&mut spec, "task", None, Secret::new("k"))
            .unwrap();
        assert_eq!(spec.env["HOME"], "/work/.home", "a HOME the caller chose stays");
        assert_eq!(spec.env["CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"], "1");
    }

    #[test]
    fn each_cli_is_pointed_at_a_base_url_through_its_own_setting() {
        let url = "http://tollgate-gateway:8788/api/gateway";
        let mut claude = spec();
        Cli::ClaudeCode
            .prepare(&mut claude, "task", Some("m-1"), Secret::new("k"))
            .unwrap();
        let command = claude.command.clone();
        Cli::ClaudeCode.point_at(&mut claude, url).unwrap();
        assert_eq!(claude.env["ANTHROPIC_BASE_URL"], url);
        assert_eq!(claude.command, command);

        let mut codex = spec_for_codex();
        Cli::Codex.point_at(&mut codex, &format!("{url}/v1")).unwrap();
        assert_eq!(
            codex.command[..10],
            [
                "codex",
                "exec",
                "-c",
                "model_provider=\"tollgate\"",
                "-c",
                "model_providers.tollgate.name=\"Tollgate\"",
                "-c",
                "model_providers.tollgate.base_url=\"http://tollgate-gateway:8788/api/gateway/v1\"",
                "-c",
                "model_providers.tollgate.env_key=\"CODEX_API_KEY\""
            ]
        );
        assert_eq!(codex.command.last().map(String::as_str), Some("-"));

        let mut gemini = spec();
        Cli::Gemini
            .prepare(&mut gemini, "task", None, Secret::new("k"))
            .unwrap();
        Cli::Gemini
            .point_at(&mut gemini, "http://127.0.0.1:8788/api/gateway")
            .unwrap();
        assert_eq!(
            gemini.env["GOOGLE_GEMINI_BASE_URL"],
            "http://127.0.0.1:8788/api/gateway"
        );

        assert_eq!(
            [Cli::ClaudeCode, Cli::Codex, Cli::Gemini].map(Cli::provider),
            ["anthropic", "openai", "google"]
        );
    }

    #[test]
    fn base_urls_can_never_break_out_of_their_setting() {
        for url in [
            "",
            "gateway:8788",
            "ftp://gateway",
            "http://",
            "http://gw\" model_provider=\"evil",
            "http://gw/v1 -c x=y",
            "http://gw/v1?key=1",
            "http://gw/v1#x",
            "http://gw\n/v1",
            &format!("https://{}", "a".repeat(2048)),
        ] {
            let mut spec = spec_for_codex();
            let before = format!("{spec:?}");
            assert!(Cli::Codex.point_at(&mut spec, url).is_err(), "{url:?}");
            assert_eq!(format!("{spec:?}"), before, "{url:?}");
        }
        assert!(check_base_url("https://[::1]:8788/api/gateway/v1").is_ok());

        let mut unprepared = spec();
        assert!(Cli::Codex.point_at(&mut unprepared, "http://gw/v1").is_err());
    }

    fn spec_for_codex() -> RunSpec {
        let mut spec = spec();
        Cli::Codex
            .prepare(&mut spec, "task", Some("gpt-5.5-codex"), Secret::new("k"))
            .unwrap();
        spec
    }

    #[test]
    fn prepare_changes_nothing_when_it_refuses() {
        let mut spec = spec();
        spec.secrets.insert("GITHUB_TOKEN".into(), Secret::new("ghp-1"));
        let before = format!("{spec:?}");
        assert!(Cli::Codex.prepare(&mut spec, "task", None, Secret::new("k")).is_err());
        assert!(Cli::Codex.prepare(&mut spec, " \n", None, Secret::new("k")).is_err());
        assert!(
            Cli::Codex
                .prepare(&mut spec, "task", Some("-x"), Secret::new("k"))
                .is_err()
        );
        assert_eq!(format!("{spec:?}"), before);
    }

    #[test]
    fn claude_code_results_and_usage_are_read() {
        let success = r#"{"type":"result","subtype":"success","is_error":false,"result":"Done.","session_id":"s",
            "usage":{"input_tokens":5,"output_tokens":7,"cache_creation_input_tokens":null,"cache_read_input_tokens":3},
            "modelUsage":{"claude-opus-5-5":{"inputTokens":10,"outputTokens":20,"cacheReadInputTokens":30,"cacheCreationInputTokens":40,"costUSD":0.5},
                          "claude-haiku-5-5":{"inputTokens":1,"outputTokens":2,"cacheReadInputTokens":0,"cacheCreationInputTokens":0}}}"#;
        let report = Cli::ClaudeCode.parse(outcome(Exit::Code(0), success));
        assert!(report.succeeded(), "{:?}", report.error);
        assert_eq!(report.result.as_deref(), Some("Done."));
        assert_eq!(report.usage, usage(81, 30, 22), "per-model totals win");

        let main_loop_only = r#"{"type":"result","subtype":"success","is_error":false,"result":"Done.",
            "usage":{"input_tokens":5,"output_tokens":7,"cache_creation_input_tokens":null,"cache_read_input_tokens":3}}"#;
        assert_eq!(
            Cli::ClaudeCode.parse(outcome(Exit::Code(0), main_loop_only)).usage,
            usage(8, 3, 7)
        );

        let api_error = r#"{"type":"result","subtype":"success","is_error":true,"result":"Invalid API key"}"#;
        let report = Cli::ClaudeCode.parse(outcome(Exit::Code(1), api_error));
        assert_eq!(
            report.error.as_deref(),
            Some("the agent exited with status 1: Invalid API key")
        );
        assert_eq!(report.result, None);
        assert_eq!(report.usage, None);

        let max_turns = r#"{"type":"result","subtype":"error_max_turns","is_error":true,"errors":["Reached 10 turns"],
            "usage":{"input_tokens":5,"output_tokens":7}}"#;
        let report = Cli::ClaudeCode.parse(outcome(Exit::Code(0), max_turns));
        assert_eq!(report.error.as_deref(), Some("error_max_turns: Reached 10 turns"));
        assert_eq!(report.usage, usage(5, 0, 7), "usage still counts on failure");
    }

    #[test]
    fn unreadable_claude_code_output_fails_the_run() {
        for (stdout, error) in [
            ("", "the output is not a JSON result message"),
            (
                "Error: unknown option --bogus",
                "the output is not a JSON result message",
            ),
            (r#"{"type":"assistant"}"#, "the output is not a result message"),
            (
                r#"{"type":"result","result":"Done."}"#,
                "the result message has no is_error flag",
            ),
        ] {
            let report = Cli::ClaudeCode.parse(outcome(Exit::Code(0), stdout));
            assert_eq!(report.error.as_deref(), Some(error), "{stdout}");
        }
        let bad_usage = r#"{"type":"result","subtype":"success","is_error":false,"result":"x","usage":{"input_tokens":-1,"output_tokens":2}}"#;
        assert_eq!(Cli::ClaudeCode.parse(outcome(Exit::Code(0), bad_usage)).usage, None);
    }

    #[test]
    fn codex_events_and_usage_are_read() {
        let stdout = r#"{"type":"thread.started","thread_id":"t"}
{"type":"turn.started"}
{"type":"item.completed","item":{"id":"i0","type":"reasoning","text":"thinking"}}
{"type":"error","message":"Reconnecting... 1/5"}
{"type":"item.completed","item":{"id":"i1","type":"agent_message","text":"First."}}
not json at all
{"type":"item.completed","item":{"id":"i2","type":"agent_message","text":"Done."}}
{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":60,"cache_write_input_tokens":5,"output_tokens":9,"reasoning_output_tokens":4}}
"#;
        let report = Cli::Codex.parse(outcome(Exit::Code(0), stdout));
        assert!(report.succeeded(), "{:?}", report.error);
        assert_eq!(report.result.as_deref(), Some("Done."), "the last agent message");
        assert_eq!(report.usage, usage(100, 60, 9));
    }

    #[test]
    fn failed_codex_runs_are_reported() {
        let failed = r#"{"type":"turn.started"}
{"type":"turn.failed","error":{"message":"stream disconnected"}}"#;
        let report = Cli::Codex.parse(outcome(Exit::Code(1), failed));
        assert_eq!(
            report.error.as_deref(),
            Some("the agent exited with status 1: stream disconnected")
        );
        assert_eq!(report.usage, None);

        let lost = r#"{"type":"turn.started"}
{"type":"error","message":"exceeded retry limit"}"#;
        let report = Cli::Codex.parse(outcome(Exit::Code(0), lost));
        assert_eq!(report.error.as_deref(), Some("exceeded retry limit"));

        let cut = r#"{"type":"turn.started"}"#;
        let report = Cli::Codex.parse(outcome(Exit::Code(0), cut));
        assert_eq!(report.error.as_deref(), Some("the output has no completed turn"));

        let report = Cli::Codex.parse(outcome(Exit::Code(0), "plain text answer\n"));
        assert_eq!(report.error.as_deref(), Some("the output has no JSON events"));

        let bad_usage = r#"{"type":"turn.completed","usage":{"input_tokens":1.5,"output_tokens":2}}"#;
        let report = Cli::Codex.parse(outcome(Exit::Code(0), bad_usage));
        assert!(report.succeeded());
        assert_eq!(report.usage, None, "unreadable usage is unknown, not zero");
    }

    #[test]
    fn gemini_responses_errors_and_usage_are_read() {
        let stdout = r#"{
  "session_id": "s",
  "response": "Done.",
  "stats": {
    "models": {
      "gemini-2.5-pro": { "api": { "totalRequests": 1 }, "tokens": { "input": 40, "prompt": 100, "candidates": 9, "total": 120, "cached": 60, "thoughts": 6, "tool": 5 } },
      "gemini-2.5-flash": { "api": { "totalRequests": 1 }, "tokens": { "prompt": 10, "candidates": 1 } }
    },
    "tools": { "totalCalls": 0 },
    "files": { "totalLinesAdded": 1, "totalLinesRemoved": 1 }
  }
}"#;
        let report = Cli::Gemini.parse(outcome(Exit::Code(0), stdout));
        assert!(report.succeeded(), "{:?}", report.error);
        assert_eq!(report.result.as_deref(), Some("Done."));
        assert_eq!(report.usage, usage(115, 60, 16));

        let error = r#"{"error":{"type":"FatalInputError","message":"Invalid prompt","code":42}}"#;
        let report = Cli::Gemini.parse(outcome(Exit::Code(42), error));
        assert_eq!(
            report.error.as_deref(),
            Some("the agent exited with status 42 (input error): FatalInputError: Invalid prompt")
        );
        assert_eq!(report.usage, None);

        let report = Cli::Gemini.parse(outcome(Exit::Code(0), r#"{"stats":{"models":{}}}"#));
        assert_eq!(report.error.as_deref(), Some("the output has no response"));
        assert_eq!(report.usage, usage(0, 0, 0));

        let report = Cli::Gemini.parse(outcome(Exit::Code(0), "Loaded cached credentials.\n"));
        assert_eq!(report.error.as_deref(), Some("the output is not JSON"));
    }
}
