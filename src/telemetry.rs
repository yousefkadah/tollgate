//! OpenTelemetry spans for agent work, following the GenAI semantic conventions
//! (`semantic-conventions-genai` v0.1.0, still in development). The framework exports
//! them with everything else once `OTEL_EXPORTER_OTLP_ENDPOINT` is set.
//!
//! - `invoke_agent {agent}`: one agent's run in its sandbox, with the tokens it used.
//! - `chat {model}`: each model call the gateway forwards.
//! - `execute_tool {check}`: each required check verification runs.
//!
//! What an agent does inside its sandbox (its own tool calls) is not visible to
//! Tollgate, so it is not traced.

use std::sync::Arc;

use tollgate_core::error::Result;
use tollgate_core::sandbox::{Conversation, Exit, Outcome, RunSpec, RunningServices, Sandbox, Services};
use tollgate_core::verify::Checks;
use tracing::Span;
use tracing::field::Empty;

use crate::actions::checking::Board;

/// The conventions these spans follow, on every span, since they may still change.
pub const SCHEMA_URL: &str = "https://opentelemetry.io/schemas/semconv-genai-dev/0.1.0-dev";

pub fn invoke_agent(run_id: u64, agent: &str, model: Option<&str>) -> Span {
    let span = tracing::info_span!(
        "invoke_agent",
        otel.name = format!("invoke_agent {agent}"),
        otel.kind = "internal",
        otel.status_code = Empty,
        gen_ai.operation.name = "invoke_agent",
        gen_ai.agent.name = agent,
        gen_ai.agent.invocation.root = true,
        gen_ai.request.model = Empty,
        gen_ai.usage.input_tokens = Empty,
        gen_ai.usage.output_tokens = Empty,
        error.type = Empty,
        tollgate.run.id = run_id,
        tollgate.semconv.schema_url = SCHEMA_URL,
    );
    if let Some(model) = model {
        span.record("gen_ai.request.model", model);
    }
    span
}

pub fn chat(run_id: u64, provider: &str, model: &str, server: &str) -> Span {
    tracing::info_span!(
        "chat",
        otel.name = format!("chat {model}"),
        otel.kind = "client",
        otel.status_code = Empty,
        gen_ai.operation.name = "chat",
        gen_ai.provider.name = provider,
        gen_ai.request.model = model,
        gen_ai.usage.input_tokens = Empty,
        gen_ai.usage.output_tokens = Empty,
        server.address = server,
        error.type = Empty,
        tollgate.run.id = run_id,
        tollgate.semconv.schema_url = SCHEMA_URL,
    )
}

pub fn execute_tool(check: &str) -> Span {
    tracing::info_span!(
        "execute_tool",
        otel.name = format!("execute_tool {check}"),
        otel.kind = "internal",
        otel.status_code = Empty,
        gen_ai.operation.name = "execute_tool",
        gen_ai.tool.name = check,
        // Tollgate runs the check itself, as the client of the work.
        gen_ai.tool.type = "function",
        error.type = Empty,
        tollgate.semconv.schema_url = SCHEMA_URL,
    )
}

pub fn record_usage(span: &Span, input_tokens: u64, output_tokens: u64) {
    span.record("gen_ai.usage.input_tokens", input_tokens);
    span.record("gen_ai.usage.output_tokens", output_tokens);
}

/// Marks a span failed, with a low-cardinality `error.type`.
pub fn failed(span: &Span, error_type: &str) {
    span.record("otel.status_code", "ERROR");
    span.record("error.type", error_type);
}

/// How a sandboxed process failed, as an `error.type`; `None` if it succeeded.
pub fn exit_error(exit: Exit) -> Option<&'static str> {
    match exit {
        Exit::Code(0) => None,
        Exit::Code(_) => Some("exit_code"),
        Exit::Signal => Some("signal"),
        Exit::TimedOut => Some("timeout"),
        Exit::Stopped => Some("stopped"),
    }
}

/// A sandbox that runs each required check in its own `execute_tool` span. Checks are
/// told apart by their command, which is all a sandbox sees.
pub struct TracedChecks {
    inner: Box<dyn Sandbox + Send + Sync>,
    checks: Checks,
    board: Option<Arc<Board>>,
}

impl TracedChecks {
    pub fn new(inner: Box<dyn Sandbox + Send + Sync>, checks: &Checks) -> TracedChecks {
        TracedChecks {
            inner,
            checks: checks.clone(),
            board: None,
        }
    }

    /// Marks on `board` when each begins and ends.
    pub fn marked_on(mut self, board: &Arc<Board>) -> TracedChecks {
        self.board = Some(Arc::clone(board));
        self
    }
}

impl Sandbox for TracedChecks {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn isolated(&self) -> bool {
        self.inner.isolated()
    }

    fn workdir(&self, spec: &RunSpec) -> String {
        self.inner.workdir(spec)
    }

    fn converse(&self, spec: &RunSpec, conversation: &mut dyn Conversation) -> Result<Outcome> {
        self.inner.converse(spec, conversation)
    }

    fn start_services(&self, services: &Services) -> Result<RunningServices> {
        self.inner.start_services(services)
    }

    fn run(&self, spec: &RunSpec) -> Result<Outcome> {
        let name = self
            .checks
            .iter()
            .find(|check| check.command == spec.command)
            .map_or("check", |check| check.name.as_str());
        let span = execute_tool(name);
        let _entered = span.enter();
        if let Some(board) = &self.board {
            board.begins(&spec.command);
        }
        let outcome = self.inner.run(spec);
        if let Some(board) = &self.board {
            board.ends(outcome.as_ref().is_ok_and(|outcome| outcome.exit == Exit::Code(0)));
        }
        match &outcome {
            Ok(outcome) => {
                if let Some(error_type) = exit_error(outcome.exit) {
                    failed(&span, error_type);
                }
            }
            Err(_) => failed(&span, "sandbox"),
        }
        outcome
    }
}
