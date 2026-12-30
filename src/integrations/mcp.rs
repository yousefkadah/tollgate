//! A server for AI tools, asked over the Model Context Protocol. Atlassian lets apps that
//! can't keep a secret into Jira only through one.
//!
//! Tollgate asks for tools it knows, with inputs it knows, and no model is anywhere near. What
//! a tool answers is data, read like any API's answer. What the server says about itself, its
//! tools and its errors is never read: it is written for a model to follow.
//!
//! <https://modelcontextprotocol.io/specification/2025-06-18/basic/transports>

use laravel::http::client::{self, StreamedResponse};
use laravel::prelude::*;
use laravel::stream::TryStreamExt;
use laravel::task;
use serde_json::{Value, json};

use super::no_redirects;

/// The protocol's version Tollgate speaks. A server may answer with an older one.
const VERSION: &str = "2025-06-18";

/// How long one answer may take, however much the server says meanwhile.
const PATIENCE_SECONDS: i64 = 60;

/// Why a server didn't do what it was asked, without its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It doesn't take the sign-in, or not for this.
    NotAllowed,
    /// It said no, or has no such tool. With the number it gave for that, as HTTP has them.
    Refused(Option<u64>),
    /// It is down, or what it said is no answer.
    Unanswered,
}

/// A server someone is signed in to.
pub struct Server<'a> {
    address: &'a str,
    token: &'a str,
    /// What the server knows this conversation by, if it wants that.
    session: Option<String>,
    /// The version both speak, once they agreed on one.
    version: Option<String>,
}

impl<'a> Server<'a> {
    /// Greets the server at `address`.
    pub async fn open(address: &'a str, token: &'a str) -> Result<Server<'a>, Refusal> {
        let mut server = Server {
            address,
            token,
            session: None,
            version: None,
        };
        let greeting = json!({
            "protocolVersion": VERSION,
            "capabilities": {},
            "clientInfo": { "name": "Tollgate", "version": env!("CARGO_PKG_VERSION") },
        });
        let (session, agreed) = server.ask(1, "initialize", greeting).await?;
        server.session = session;
        server.version = Some(agreed["protocolVersion"].as_str().unwrap_or(VERSION).to_string());
        server
            .send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
            .await?;
        Ok(server)
    }

    /// Has the server run `tool` with `given`. An answer that is no JSON is `Null`: some tools
    /// only say in a sentence that it is done.
    pub async fn run(&self, tool: &str, given: Value) -> Result<Value, Refusal> {
        let call = json!({ "name": tool, "arguments": given });
        let (_, result) = self.ask(2, "tools/call", call).await?;
        let said = Some(&result["structuredContent"])
            .filter(|said| said.is_object() || said.is_array())
            .cloned()
            .or_else(|| {
                let mut parts = result["content"].as_array()?.iter();
                parts.find_map(|part| serde_json::from_str(part["text"].as_str()?).ok())
            })
            .unwrap_or_default();
        match refusal(&result, &said) {
            Some(refusal) => {
                tracing::warn!(tool, ?refusal, "a server for AI tools refused");
                Err(refusal)
            }
            None => Ok(said),
        }
    }

    /// Sends a request and waits for its result, with the session the server opened for it.
    async fn ask(&self, id: u64, method: &str, params: Value) -> Result<(Option<String>, Value), Refusal> {
        let message = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let answered = task::timeout(PATIENCE_SECONDS.seconds(), async {
            let response = self.send(message).await?;
            let session = response.header("mcp-session-id").map(String::from);
            Ok((session, answer(response, id).await?))
        });
        answered.await.unwrap_or(Err(Refusal::Unanswered))
    }

    async fn send(&self, message: Value) -> Result<StreamedResponse, Refusal> {
        let asked = message["method"].as_str().unwrap_or_default().to_string();
        let mut request = client::post(self.address)
            .configure_transport(no_redirects)
            .timeout(30.seconds())
            .token(self.token)
            .header("accept", "application/json, text/event-stream")
            .json(message);
        if let Some(session) = &self.session {
            request = request.header("mcp-session-id", session);
        }
        if let Some(version) = &self.version {
            request = request.header("mcp-protocol-version", version);
        }
        let response = request.stream().await.map_err(|_| Refusal::Unanswered)?;
        let status = response.status().as_u16();
        if !response.successful() {
            tracing::warn!(asked, status, "a server for AI tools refused");
        }
        match status {
            200..=299 => Ok(response),
            401 | 403 => Err(Refusal::NotAllowed),
            status @ (400 | 404 | 405 | 422) => Err(Refusal::Refused(Some(status.into()))),
            _ => Err(Refusal::Unanswered),
        }
    }
}

/// The result of the request `id`, which comes alone or among other messages in a stream. The
/// server may keep that open, so nothing after it is waited for.
async fn answer(response: StreamedResponse, id: u64) -> Result<Value, Refusal> {
    let streams = response
        .header("content-type")
        .is_some_and(|kind| kind.starts_with("text/event-stream"));
    if !streams {
        let whole = response.into_response().await.map_err(|_| Refusal::Unanswered)?;
        return whole
            .json()
            .ok()
            .and_then(|said| result(said, id))
            .unwrap_or(Err(Refusal::Unanswered));
    }
    let mut events = response.events();
    while let Some(event) = events.try_next().await.map_err(|_| Refusal::Unanswered)? {
        if let Some(result) = event.json().ok().and_then(|said| result(said, id)) {
            return result;
        }
    }
    Err(Refusal::Unanswered)
}

/// What a message says to the request `id`, or `None` if it is about something else.
fn result(mut said: Value, id: u64) -> Option<Result<Value, Refusal>> {
    if said["id"] != id || said.get("method").is_some() {
        return None;
    }
    match said.get_mut("result") {
        Some(result) => Some(Ok(result.take())),
        None => Some(Err(Refusal::Refused(None))),
    }
}

/// Whether a tool said no. Some servers put that where the answer would be, and only its
/// number tells it apart.
fn refusal(result: &Value, said: &Value) -> Option<Refusal> {
    let number = said["statusCode"].as_u64().or_else(|| said["code"].as_u64());
    match number.filter(|number| *number >= 400) {
        Some(401) => Some(Refusal::NotAllowed),
        // Too much to do just now, or down.
        Some(429 | 500..) => Some(Refusal::Unanswered),
        None if result["isError"] != true && said["error"] != true => None,
        number => Some(Refusal::Refused(number)),
    }
}
