//! The agents a run can name, and how each one starts inside its sandbox.
//!
//! The adapters themselves are the trust core's (`tollgate_core::agent`); this module
//! decides which one a run uses and what it is given: the task, the model's base URL and
//! the run's gateway token as its only key.

use tollgate_core::agent::{Cli, give_key};
use tollgate_core::sandbox::{RunSpec, Secret};

use crate::models::ModelProvider;

/// An agent Tollgate can run, by the name a run gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Agent {
    /// The project's own command, with the task in `TOLLGATE_TICKET`.
    Command,
    /// The project's command, speaking the Agent Client Protocol on its standard input and
    /// output; the task is its one prompt.
    Acp,
    /// A coding CLI in headless mode, with the task on its standard input.
    Cli(Cli),
    /// Claude Code on the computer of whoever started the run, run by them and signed in
    /// as them. Tollgate never starts it: see [`crate::actions::own_computer`].
    OwnComputer,
}

impl Agent {
    /// Every agent a run may name.
    pub const NAMES: [&'static str; 6] = ["command", "claude-code", "codex", "gemini", "acp", Agent::OWN_COMPUTER];

    /// The agents Tollgate runs itself, in its sandbox. Only these can review a change or
    /// be a challenger, since nobody is there to start one.
    pub const SANDBOXED: [&'static str; 5] = ["command", "claude-code", "codex", "gemini", "acp"];

    /// The name of [`Agent::OwnComputer`].
    pub const OWN_COMPUTER: &'static str = "claude-code-local";

    pub fn named(name: &str) -> Option<Agent> {
        match name {
            "command" => Some(Agent::Command),
            "acp" => Some(Agent::Acp),
            "claude-code" => Some(Agent::Cli(Cli::ClaudeCode)),
            "codex" => Some(Agent::Cli(Cli::Codex)),
            "gemini" => Some(Agent::Cli(Cli::Gemini)),
            Agent::OWN_COMPUTER => Some(Agent::OwnComputer),
            _ => None,
        }
    }

    /// [`named`](Agent::named), for an agent Tollgate runs in its sandbox.
    pub fn sandboxed(name: &str) -> Option<Agent> {
        Agent::named(name).filter(|agent| *agent != Agent::OwnComputer)
    }

    /// The provider whose models the agent calls, for agents tied to their vendor's API.
    pub fn provider(self) -> Option<&'static str> {
        match self {
            Agent::Cli(cli) => Some(cli.provider()),
            Agent::Command | Agent::Acp | Agent::OwnComputer => None,
        }
    }

    /// Sets what runs and what it holds. `command` is the project's agent command: for a
    /// CLI, if set, it starts the CLI in place of the CLI's own program name, for images
    /// that install it under another name or behind a wrapper.
    pub fn prepare(
        self,
        spec: &mut RunSpec,
        command: &[String],
        ticket: &str,
        gateway: Option<&Gateway>,
    ) -> tollgate_core::Result<()> {
        if let Some(gateway) = gateway {
            gateway.point(spec);
        }
        match self {
            Agent::Command => {
                spec.command = command.to_vec();
                spec.env.insert("TOLLGATE_TICKET".into(), ticket.into());
                if let Some(gateway) = gateway {
                    spec.secrets
                        .insert("TOLLGATE_GATEWAY_TOKEN".into(), Secret::new(gateway.token.clone()));
                    spec.secrets
                        .insert(gateway.key_variable().into(), Secret::new(gateway.token.clone()));
                }
            }
            Agent::Acp => {
                spec.command = command.to_vec();
                if let Some(gateway) = gateway {
                    give_key(spec, gateway.key_variable(), Secret::new(gateway.token.clone()))?;
                }
            }
            Agent::OwnComputer => {
                return Err(tollgate_core::Error::InvalidRunSpec {
                    reason: "Claude Code on a person's own computer never runs in a sandbox".into(),
                });
            }
            Agent::Cli(cli) => {
                let Some(gateway) = gateway else {
                    return Err(tollgate_core::Error::InvalidRunSpec {
                        reason: "a CLI agent needs a model route".into(),
                    });
                };
                cli.prepare(spec, ticket, Some(&gateway.model), Secret::new(gateway.token.clone()))?;
                let base_url = match cli {
                    Cli::Codex => format!("{}/v1", gateway.base_url),
                    Cli::ClaudeCode | Cli::Gemini => gateway.base_url.clone(),
                };
                cli.point_at(spec, &base_url)?;
                if !command.is_empty() {
                    spec.command.splice(0..1, command.iter().cloned());
                }
            }
        }
        Ok(())
    }
}

/// A run's way to its model: the route's provider and model, the token that stands in
/// for the provider key, and the gateway's address as the sandbox sees it.
pub struct Gateway {
    pub provider: ModelProvider,
    pub model: String,
    pub token: String,
    pub base_url: String,
}

impl Gateway {
    /// Where the provider's own SDKs read their key.
    pub fn key_variable(&self) -> &'static str {
        match self.provider {
            ModelProvider::Anthropic => "ANTHROPIC_API_KEY",
            ModelProvider::Openai => "OPENAI_API_KEY",
            ModelProvider::Google => "GEMINI_API_KEY",
        }
    }

    /// Points the provider's SDKs, and anything reading Tollgate's own variables, at the
    /// gateway and the route's model. None of this is secret.
    fn point(&self, spec: &mut RunSpec) {
        let model = self.model.clone();
        spec.env.insert("TOLLGATE_GATEWAY_URL".into(), self.base_url.clone());
        spec.env.insert("TOLLGATE_MODEL".into(), model.clone());
        match self.provider {
            ModelProvider::Anthropic => {
                spec.env.insert("ANTHROPIC_BASE_URL".into(), self.base_url.clone());
                spec.env.insert("ANTHROPIC_MODEL".into(), model.clone());
                // Claude Code's model for background work; the gateway refuses any other.
                spec.env.insert("ANTHROPIC_DEFAULT_HAIKU_MODEL".into(), model.clone());
                spec.env.insert("ANTHROPIC_SMALL_FAST_MODEL".into(), model);
            }
            ModelProvider::Openai => {
                spec.env
                    .insert("OPENAI_BASE_URL".into(), format!("{}/v1", self.base_url));
                spec.env.insert("OPENAI_MODEL".into(), model);
            }
            ModelProvider::Google => {
                spec.env.insert("GOOGLE_GEMINI_BASE_URL".into(), self.base_url.clone());
                spec.env.insert("GEMINI_MODEL".into(), model);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tollgate_core::sandbox::Image;

    fn spec() -> RunSpec {
        let image = Image::pinned(&format!("example/agent@sha256:{}", "a".repeat(64))).unwrap();
        RunSpec::new(image, "/runs/1/work", &["true"])
    }

    fn gateway(provider: ModelProvider, model: &str) -> Gateway {
        Gateway {
            provider,
            model: model.into(),
            token: "tgw_run".into(),
            base_url: "http://gateway:8788/api/gateway".into(),
        }
    }

    #[test]
    fn every_name_is_an_agent() {
        for name in Agent::NAMES {
            assert!(Agent::named(name).is_some(), "{name}");
        }
        for name in Agent::SANDBOXED {
            assert!(Agent::sandboxed(name).is_some(), "{name}");
        }
        assert_eq!(Agent::sandboxed(Agent::OWN_COMPUTER), None);
        assert_eq!(Agent::named("claude"), None);
        assert_eq!(Agent::named("Command"), None);
    }

    #[test]
    fn a_cli_holds_only_the_run_token_and_reads_the_task_on_stdin() {
        let anthropic = gateway(ModelProvider::Anthropic, "claude-sonnet");
        let mut claude = spec();
        Agent::Cli(Cli::ClaudeCode)
            .prepare(&mut claude, &[], "Fix add", Some(&anthropic))
            .unwrap();
        assert_eq!(claude.command[0], "claude");
        assert_eq!(claude.input, "Fix add");
        assert!(!claude.env.contains_key("TOLLGATE_TICKET"));
        assert_eq!(claude.secrets.keys().collect::<Vec<_>>(), ["ANTHROPIC_API_KEY"]);
        assert_eq!(claude.env["ANTHROPIC_BASE_URL"], "http://gateway:8788/api/gateway");

        let openai = gateway(ModelProvider::Openai, "gpt-5.5-codex");
        let mut codex = spec();
        let launcher = ["node".to_string(), "/opt/codex/bin/codex.js".to_string()];
        Agent::Cli(Cli::Codex)
            .prepare(&mut codex, &launcher, "Fix add", Some(&openai))
            .unwrap();
        assert_eq!(codex.command[..3], ["node", "/opt/codex/bin/codex.js", "exec"]);
        assert!(
            codex
                .command
                .contains(&"model_providers.tollgate.base_url=\"http://gateway:8788/api/gateway/v1\"".to_string()),
            "{:?}",
            codex.command
        );
        assert_eq!(codex.secrets.keys().collect::<Vec<_>>(), ["CODEX_API_KEY"]);

        assert!(
            Agent::Cli(Cli::Codex)
                .prepare(&mut spec(), &[], "Fix add", None)
                .is_err()
        );

        let google = gateway(ModelProvider::Google, "gemini-pro");
        let mut gemini = spec();
        Agent::Cli(Cli::Gemini)
            .prepare(&mut gemini, &[], "Fix add", Some(&google))
            .unwrap();
        assert_eq!(gemini.command[0], "gemini");
        assert_eq!(gemini.input, "Fix add");
        assert_eq!(gemini.secrets.keys().collect::<Vec<_>>(), ["GEMINI_API_KEY"]);
        assert_eq!(gemini.env["GOOGLE_GEMINI_BASE_URL"], "http://gateway:8788/api/gateway");
        assert_eq!(gemini.env["GEMINI_MODEL"], "gemini-pro");
    }

    #[test]
    fn an_acp_agent_gets_one_key_and_a_command_agent_keeps_its_variables() {
        let anthropic = gateway(ModelProvider::Anthropic, "claude-sonnet");
        let command = ["my-agent".to_string(), "--acp".to_string()];
        let mut acp = spec();
        Agent::Acp
            .prepare(&mut acp, &command, "Fix add", Some(&anthropic))
            .unwrap();
        assert_eq!(acp.command, command);
        assert!(acp.input.is_empty() && !acp.env.contains_key("TOLLGATE_TICKET"));
        assert_eq!(acp.secrets.keys().collect::<Vec<_>>(), ["ANTHROPIC_API_KEY"]);

        let mut plain = spec();
        Agent::Command
            .prepare(&mut plain, &command, "Fix add", Some(&anthropic))
            .unwrap();
        assert_eq!(plain.env["TOLLGATE_TICKET"], "Fix add");
        assert_eq!(plain.secrets.len(), 2);
    }
}
