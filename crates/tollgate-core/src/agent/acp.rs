//! A minimal Agent Client Protocol client.
//!
//! ACP is JSON-RPC 2.0 over the agent's standard input and output, one message per
//! line (<https://agentclientprotocol.com/protocol/overview>,
//! <https://agentclientprotocol.com/protocol/transports>). [`run`] does one prompt turn:
//! `initialize`, `session/new` and `session/prompt`, then closes the agent's input,
//! which ends it. Between the last two it asks for the routed model, if the agent offers
//! it: a `select` config option in the `model` category with the model's ID among its
//! values, set with `session/set_config_option`
//! (<https://agentclientprotocol.com/protocol/session-config-options>, stable since
//! schema 1.39). Categories are only a hint, so an agent that offers no such option
//! keeps its own choice, and the gateway refuses any model but the run's either way.
//! While the turn runs, the client
//!
//! - collects the agent's message chunks (`session/update` with `agent_message_chunk`)
//!   as the result, and ignores every other update;
//! - grants each `session/request_permission` once (`allow_once`): nobody is there to
//!   answer, and the sandbox around the agent, not the agent's own prompts, is the
//!   boundary (DECISIONS.md, 0021). Without an allow-once option it rejects once, or
//!   cancels;
//! - answers every other request, such as `fs/read_text_file` or `terminal/create`,
//!   with "method not found". File-system and terminal methods would run on the host,
//!   outside the sandbox, so the client offers none of them, nor MCP servers: the agent
//!   works only with its own tools inside the sandbox.
//!
//! Anything else ends the turn as a failure: a line that is not JSON-RPC, an agent on
//! another protocol version, an error answer, or a turn that stops for any reason but
//! `end_turn`. Stable ACP reports context size and an optional running cost, not billed
//! tokens (token counts are still unstable in schema 1.39), so [`Report::usage`] is
//! always `None` and the gateway's metering is what counts. Message shapes follow
//! <https://agentclientprotocol.com/protocol/initialization>,
//! <https://agentclientprotocol.com/protocol/session-setup>,
//! <https://agentclientprotocol.com/protocol/prompt-turn> and
//! <https://agentclientprotocol.com/protocol/tool-calls>.

use super::{Report, report};
use crate::json::{self, Value, object};
use crate::sandbox::{Channel, Conversation, LINE_LIMIT, OUTPUT_LIMIT, Received, RunSpec, Sandbox};
use crate::{Error, Result};

/// The ACP version this client speaks.
pub const PROTOCOL_VERSION: u64 = 1;

/// JSON-RPC's code for a method the receiver does not offer.
const METHOD_NOT_FOUND: i64 = -32601;

/// Runs the ACP agent that `spec.command` starts on one `prompt`, in `sandbox`, asking
/// it for `model` if it offers that model.
///
/// Give the agent its model key with [`give_key`](super::give_key) first. Returns an
/// error only if the run could not be started or supervised; everything that goes wrong
/// with the agent is in the report.
pub fn run(sandbox: &dyn Sandbox, spec: &RunSpec, prompt: &str, model: Option<&str>) -> Result<Report> {
    if prompt.trim().is_empty() {
        return Err(Error::InvalidRunSpec {
            reason: "the prompt is empty".into(),
        });
    }
    let mut client = Client {
        workdir: sandbox.workdir(spec),
        prompt: prompt.to_string(),
        model: model.map(String::from),
        next_id: 0,
        text: String::new(),
        error: None,
    };
    let outcome = sandbox.converse(spec, &mut client)?;
    let result = (!client.text.is_empty()).then_some(client.text);
    Ok(report(outcome, result, client.error, None, |_| None))
}

struct Client {
    workdir: String,
    prompt: String,
    model: Option<String>,
    next_id: u64,
    text: String,
    error: Option<String>,
}

impl Conversation for Client {
    fn talk(&mut self, channel: &mut Channel) {
        if let Err(error) = self.turn(channel) {
            self.error = Some(error);
        }
    }
}

impl Client {
    fn turn(&mut self, channel: &mut Channel) -> std::result::Result<(), String> {
        let capabilities = object([
            (
                "fs",
                object([("readTextFile", false.into()), ("writeTextFile", false.into())]),
            ),
            ("terminal", false.into()),
        ]);
        let info = object([
            ("name", "tollgate".into()),
            ("version", env!("CARGO_PKG_VERSION").into()),
        ]);
        let initialized = self.call(
            channel,
            "initialize",
            object([
                ("protocolVersion", PROTOCOL_VERSION.into()),
                ("clientCapabilities", capabilities),
                ("clientInfo", info),
            ]),
        )?;
        // An agent that cannot speak our version answers with its own; then we stop.
        let version = initialized.get("protocolVersion");
        if version.and_then(Value::as_u64) != Some(PROTOCOL_VERSION) {
            let version = version.map_or_else(|| "(none)".to_string(), Value::encode);
            return Err(format!(
                "the agent speaks ACP version {version}, and this client only version {PROTOCOL_VERSION}"
            ));
        }

        let session = self.call(
            channel,
            "session/new",
            object([
                ("cwd", self.workdir.clone().into()),
                ("mcpServers", Value::Array(Vec::new())),
            ]),
        )?;
        let session_id = session
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or("session/new was answered without a sessionId")?
            .to_string();
        if let Some(model) = self.model.clone()
            && let Some(config_id) = model_option(&session, &model)
        {
            self.call(
                channel,
                "session/set_config_option",
                object([
                    ("sessionId", session_id.clone().into()),
                    ("configId", config_id.into()),
                    ("value", model.into()),
                ]),
            )?;
        }

        let prompt = Value::Array(vec![object([
            ("type", "text".into()),
            ("text", self.prompt.clone().into()),
        ])]);
        let done = self.call(
            channel,
            "session/prompt",
            object([("sessionId", session_id.into()), ("prompt", prompt)]),
        )?;
        match done.get("stopReason").and_then(Value::as_str) {
            Some("end_turn") => Ok(()),
            Some(reason) => Err(format!("the agent ended its turn early: {reason}")),
            None => Err("session/prompt was answered without a stopReason".to_string()),
        }
    }

    /// Sends a request, then handles the agent's messages until its answer arrives.
    fn call(&mut self, channel: &mut Channel, method: &str, params: Value) -> std::result::Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let request = object([
            ("jsonrpc", "2.0".into()),
            ("id", id.into()),
            ("method", method.into()),
            ("params", params),
        ]);
        if !channel.send(request.encode().as_bytes()) {
            return Err(format!("the agent closed its input before {method}"));
        }
        loop {
            let message = match channel.receive() {
                Received::Line(line) => match read_message(&line)? {
                    Some(message) => message,
                    None => continue,
                },
                Received::TooLong => return Err(format!("the agent sent a message over {LINE_LIMIT} bytes")),
                Received::Closed => return Err(format!("the agent closed its output without answering {method}")),
                Received::TimedOut => return Err(format!("timed out waiting for the answer to {method}")),
            };
            if let Some(name) = message.get("method") {
                let name = name
                    .as_str()
                    .ok_or("the agent sent a method name that is not a string")?;
                match message.get("id") {
                    Some(request_id) => self.answer(channel, request_id, name, message.get("params")),
                    None => self.notice(name, message.get("params")),
                }
                continue;
            }
            // An answer to something this client never asked is ignored.
            if message.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if let Some(error) = message.get("error") {
                return Err(format!("the agent refused {method}: {}", describe(error)));
            }
            return message
                .get("result")
                .cloned()
                .ok_or_else(|| format!("the answer to {method} has neither a result nor an error"));
        }
    }

    /// Answers a request from the agent.
    fn answer(&mut self, channel: &mut Channel, id: &Value, method: &str, params: Option<&Value>) {
        let answer = match method {
            "session/request_permission" => ("result", object([("outcome", permission(params))])),
            _ => (
                "error",
                object([
                    ("code", METHOD_NOT_FOUND.into()),
                    ("message", "Method not found".into()),
                ]),
            ),
        };
        let reply = object([("jsonrpc", "2.0".into()), ("id", id.clone()), answer]);
        // If the agent closed its input, the next receive says so.
        channel.send(reply.encode().as_bytes());
    }

    /// Takes in a notification from the agent.
    fn notice(&mut self, method: &str, params: Option<&Value>) {
        let update = params.and_then(|params| params.get("update"));
        if method != "session/update"
            || update.and_then(|u| u.get("sessionUpdate")).and_then(Value::as_str) != Some("agent_message_chunk")
        {
            return;
        }
        let content = update.and_then(|update| update.get("content"));
        if content.and_then(|c| c.get("type")).and_then(Value::as_str) != Some("text") {
            return;
        }
        if let Some(chunk) = content.and_then(|c| c.get("text")).and_then(Value::as_str) {
            let mut end = chunk.len().min(OUTPUT_LIMIT.saturating_sub(self.text.len()));
            while !chunk.is_char_boundary(end) {
                end -= 1;
            }
            self.text.push_str(&chunk[..end]);
        }
    }
}

/// The ID of the session's model selector, if it offers `model` and has another value
/// now: the first `select` option in the `model` category with `model` among its values,
/// flat or in groups.
fn model_option(session: &Value, model: &str) -> Option<String> {
    let options = session.get("configOptions").and_then(Value::as_array)?;
    let selector = options.iter().find(|option| {
        option.get("category").and_then(Value::as_str) == Some("model")
            && option.get("type").and_then(Value::as_str) == Some("select")
            && option
                .get("options")
                .and_then(Value::as_array)
                .unwrap_or_default()
                .iter()
                .flat_map(|entry| match entry.get("options").and_then(Value::as_array) {
                    Some(group) => group.iter().collect(),
                    None => vec![entry],
                })
                .any(|value| value.get("value").and_then(Value::as_str) == Some(model))
    })?;
    if selector.get("currentValue").and_then(Value::as_str) == Some(model) {
        return None;
    }
    selector.get("id").and_then(Value::as_str).map(String::from)
}

/// Reads one line from the agent. Blank lines are skipped; anything that is not a
/// JSON-RPC 2.0 message breaks the protocol.
fn read_message(line: &[u8]) -> std::result::Result<Option<Value>, String> {
    let text = std::str::from_utf8(line).map_err(|_| "the agent sent a line that is not UTF-8".to_string())?;
    if text.trim().is_empty() {
        return Ok(None);
    }
    let message = json::parse(text).map_err(|e| {
        format!(
            "the agent sent a line that is not JSON ({} at byte {})",
            e.reason, e.offset
        )
    })?;
    if message.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Err("the agent sent a message that is not JSON-RPC 2.0".to_string());
    }
    Ok(Some(message))
}

/// The outcome for a permission request: allow once if offered, else reject once,
/// else cancel.
fn permission(params: Option<&Value>) -> Value {
    let options = params
        .and_then(|params| params.get("options"))
        .and_then(Value::as_array)
        .unwrap_or_default();
    let option = |kind: &str| {
        options
            .iter()
            .find(|option| option.get("kind").and_then(Value::as_str) == Some(kind))
            .and_then(|option| option.get("optionId"))
            .and_then(Value::as_str)
    };
    match option("allow_once").or_else(|| option("reject_once")) {
        Some(id) => object([("outcome", "selected".into()), ("optionId", id.into())]),
        None => object([("outcome", "cancelled".into())]),
    }
}

fn describe(error: &Value) -> String {
    match (error.get("message").and_then(Value::as_str), error.get("code")) {
        (Some(message), Some(code)) => format!("{message} (code {})", code.encode()),
        (Some(message), None) => message.to_string(),
        _ => error.encode(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(kinds: &[(&str, &str)]) -> Value {
        let options = kinds
            .iter()
            .map(|(id, kind)| {
                object([
                    ("optionId", (*id).into()),
                    ("name", "x".into()),
                    ("kind", (*kind).into()),
                ])
            })
            .collect();
        object([("options", Value::Array(options))])
    }

    #[test]
    fn permission_is_granted_once_never_for_always() {
        let all = options(&[
            ("always", "allow_always"),
            ("once", "allow_once"),
            ("no", "reject_once"),
        ]);
        assert_eq!(
            permission(Some(&all)).encode(),
            r#"{"outcome":"selected","optionId":"once"}"#
        );
        let no_once = options(&[
            ("always", "allow_always"),
            ("no", "reject_once"),
            ("never", "reject_always"),
        ]);
        assert_eq!(
            permission(Some(&no_once)).encode(),
            r#"{"outcome":"selected","optionId":"no"}"#
        );
        let only_always = options(&[("always", "allow_always"), ("never", "reject_always")]);
        assert_eq!(permission(Some(&only_always)).encode(), r#"{"outcome":"cancelled"}"#);
        assert_eq!(permission(None).encode(), r#"{"outcome":"cancelled"}"#);
    }

    #[test]
    fn only_json_rpc_messages_are_accepted() {
        assert!(
            read_message(br#"{"jsonrpc":"2.0","method":"session/update"}"#)
                .unwrap()
                .is_some()
        );
        assert_eq!(read_message(b"  \r").unwrap(), None);
        for line in [
            &b"hello"[..],
            br#"{"method":"session/update"}"#,
            br#"{"jsonrpc":"1.0","id":1,"result":{}}"#,
            br#"{"jsonrpc":"2.0","id":1,"result":{},"id":2}"#,
            b"\xff\xfe",
        ] {
            assert!(read_message(line).is_err(), "{}", String::from_utf8_lossy(line));
        }
    }

    #[test]
    fn the_routed_model_is_chosen_only_where_the_agent_offers_it() {
        let session =
            |options: &str| json::parse(&format!(r#"{{"sessionId":"s","configOptions":{options}}}"#)).unwrap();
        let flat = session(
            r#"[{"id":"mode","name":"Mode","category":"mode","type":"select","currentValue":"ask","options":[{"value":"m-2","name":"Not a model"}]},
                {"id":"model","name":"Model","category":"model","type":"select","currentValue":"m-1","options":[{"value":"m-1","name":"One"},{"value":"m-2","name":"Two"}]}]"#,
        );
        assert_eq!(model_option(&flat, "m-2").as_deref(), Some("model"));
        assert_eq!(model_option(&flat, "m-1"), None, "already chosen");
        assert_eq!(model_option(&flat, "m-3"), None, "not offered");

        let grouped = session(
            r#"[{"id":"pick","name":"Model","category":"model","type":"select","currentValue":"a","options":[{"group":"g","name":"G","options":[{"value":"a","name":"A"},{"value":"b","name":"B"}]}]}]"#,
        );
        assert_eq!(model_option(&grouped, "b").as_deref(), Some("pick"));

        let uncategorised = session(
            r#"[{"id":"model","name":"Model","type":"select","currentValue":"a","options":[{"value":"b","name":"B"}]}]"#,
        );
        assert_eq!(model_option(&uncategorised, "b"), None);
        assert_eq!(model_option(&json::parse(r#"{"sessionId":"s"}"#).unwrap(), "b"), None);
    }

    #[test]
    fn agent_errors_are_described() {
        let error = json::parse(r#"{"code":-32000,"message":"Authentication required"}"#).unwrap();
        assert_eq!(describe(&error), "Authentication required (code -32000)");
        assert_eq!(describe(&Value::Null), "null");
    }
}
