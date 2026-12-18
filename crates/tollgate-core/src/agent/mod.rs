//! Agent adapters: one coding agent, one task, inside a [`Sandbox`](crate::sandbox::Sandbox).
//!
//! - [`Cli`] runs Claude Code, Codex CLI or Gemini CLI in its headless mode: a fixed
//!   command line, the task on standard input, and the CLI's JSON output read back.
//! - [`acp`] drives any agent that speaks the Agent Client Protocol over its standard
//!   input and output.
//!
//! Either way the agent holds one secret, the routed model's key ([`give_key`]), and
//! nothing else from the host or the repository. What an agent reports about itself (its
//! final message, its errors, its token usage) is its own claim: fit for people to read
//! and for settling budgets, never for trust decisions. Those come from the scope check
//! and from verification, which look at the work tree itself.

pub mod acp;
mod cli;

pub use cli::Cli;

use crate::sandbox::{Exit, Outcome, RunSpec, Secret};
use crate::{Error, Result};

/// Tokens a run used, as the agent reported them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Every input token the model read, cached or not.
    pub input_tokens: u64,
    /// How many of the input tokens were read from a prompt cache.
    pub cached_input_tokens: u64,
    /// Every output token, reasoning included.
    pub output_tokens: u64,
}

impl Usage {
    fn add(&mut self, other: Usage) {
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.cached_input_tokens = self.cached_input_tokens.saturating_add(other.cached_input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
    }
}

/// What an agent run produced.
#[derive(Clone, Debug)]
pub struct Report {
    /// How the run ended, with everything the agent printed.
    pub outcome: Outcome,
    /// The agent's final message, if it gave one.
    pub result: Option<String>,
    /// Why the run failed: the agent exited with a non-zero status, was killed, reported
    /// an error, or gave output that could not be read. `None` if it did not fail.
    pub error: Option<String>,
    /// Token usage, if the agent reported all of it in a form that could be read. `None`
    /// means unknown, so a budget charges the full reservation.
    pub usage: Option<Usage>,
}

impl Report {
    /// Whether the agent exited cleanly and reported no error. This says nothing about
    /// whether its change is acceptable.
    pub fn succeeded(&self) -> bool {
        self.error.is_none()
    }
}

/// Gives the agent `key` in the environment variable `variable`, as the only secret in
/// `spec`.
///
/// Refuses if `spec` already holds a different secret: an agent gets exactly one key,
/// the routed model's, handed over by the caller. Keys never come from the repository or
/// the host environment.
pub fn give_key(spec: &mut RunSpec, variable: &str, key: Secret) -> Result<()> {
    if let Some(other) = spec.secrets.keys().find(|name| *name != variable) {
        return Err(Error::InvalidRunSpec {
            reason: format!("an agent gets only its model key, but {other} is a secret too"),
        });
    }
    spec.secrets.insert(variable.to_string(), key);
    Ok(())
}

/// Builds the report, folding how the process ended into the agent's own error.
/// `meaning` explains a CLI's documented exit codes.
fn report(
    outcome: Outcome,
    result: Option<String>,
    error: Option<String>,
    usage: Option<Usage>,
    meaning: fn(i32) -> Option<&'static str>,
) -> Report {
    let status = match outcome.exit {
        Exit::Code(0) => None,
        Exit::Code(code) => Some(match meaning(code) {
            Some(meaning) => format!("the agent exited with status {code} ({meaning})"),
            None => format!("the agent exited with status {code}"),
        }),
        Exit::Signal => Some("the agent was killed by a signal".to_string()),
        Exit::TimedOut => Some("the agent timed out and was killed".to_string()),
        Exit::Stopped => Some("the agent did not exit after its input closed and was stopped".to_string()),
    };
    let error = match (status, error) {
        (Some(status), Some(error)) => Some(format!("{status}: {error}")),
        (status, error) => status.or(error),
    };
    Report {
        outcome,
        result,
        error,
        usage,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::Image;
    use std::time::Duration;

    pub(super) fn outcome(exit: Exit, stdout: &str) -> Outcome {
        Outcome {
            id: "test".into(),
            exit,
            stdout: stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
            truncated: false,
            duration: Duration::from_secs(1),
        }
    }

    #[test]
    fn an_agent_gets_exactly_one_key() {
        let image = Image::pinned(&format!("busybox@sha256:{}", "a".repeat(64))).unwrap();
        let mut spec = RunSpec::new(image, "/work", &["agent"]);
        give_key(&mut spec, "MODEL_KEY", Secret::new("k-1")).unwrap();
        give_key(&mut spec, "MODEL_KEY", Secret::new("k-2")).unwrap();
        assert_eq!(spec.secrets["MODEL_KEY"].expose(), "k-2");

        let error = give_key(&mut spec, "OTHER_KEY", Secret::new("k-3")).unwrap_err();
        assert!(error.to_string().contains("MODEL_KEY"), "{error}");
        assert_eq!(spec.secrets.len(), 1);
    }

    #[test]
    fn how_the_process_ended_is_part_of_the_error() {
        let none = |_| None;
        let clean = report(outcome(Exit::Code(0), ""), Some("done".into()), None, None, none);
        assert!(clean.succeeded());

        let agent_error = report(
            outcome(Exit::Code(0), ""),
            None,
            Some("rate limited".into()),
            None,
            none,
        );
        assert_eq!(agent_error.error.as_deref(), Some("rate limited"));

        let both = report(
            outcome(Exit::Code(53), ""),
            None,
            Some("too many turns".into()),
            None,
            |code| (code == 53).then_some("turn limit exceeded"),
        );
        assert_eq!(
            both.error.as_deref(),
            Some("the agent exited with status 53 (turn limit exceeded): too many turns")
        );

        for (exit, expected) in [
            (Exit::Code(1), "the agent exited with status 1"),
            (Exit::Signal, "the agent was killed by a signal"),
            (Exit::TimedOut, "the agent timed out and was killed"),
            (
                Exit::Stopped,
                "the agent did not exit after its input closed and was stopped",
            ),
        ] {
            let failed = report(outcome(exit, ""), Some("done".into()), None, None, none);
            assert_eq!(failed.error.as_deref(), Some(expected));
            assert!(!failed.succeeded());
        }
    }
}
