//! A server for AI tools, asked over the Model Context Protocol. Atlassian lets apps that
//! can't keep a secret into Jira only through one, and a system that a company built itself
//! ([`super::own_system`]) has one for the AI tools of the people who work with it.
//!
//! Tollgate asks for tools it knows, or that the trust core picked by their names and inputs, and
//! no model is anywhere near. What a tool answers is data, read like any API's answer. What the
//! server says about itself, its tools and its errors is never read: it is written for a model to
//! follow.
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

/// How many pages of its tools a server is asked for.
const PAGES: usize = 20;

/// Where people sign in to a server, and Tollgate introduces itself.
pub struct SignIn {
    pub authorize: String,
    pub token: String,
    pub register: String,
    /// What an app needs to ask for, where the server says that.
    pub scope: String,
    /// The server the sign-in is for, where several could be behind it.
    pub resource: Option<String>,
}

/// Why nobody can sign in to a server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoSignIn {
    /// It doesn't say how, or didn't answer.
    Unsaid,
    /// It names an address that isn't its own.
    Elsewhere,
    /// It doesn't take programs in by itself.
    Closed,
}

/// Asks the server at `address` where its sign-in is, as the protocol has every such server say
/// it. It is believed only about addresses that are `its_own`: what lets a person in is sent
/// there.
pub async fn sign_in(address: &str, its_own: impl Fn(&str) -> bool) -> Result<SignIn, NoSignIn> {
    let server = read(&well_known(address, "oauth-protected-resource")).await?;
    let issuer = server["authorization_servers"][0]
        .as_str()
        .filter(|_| server["resource"] == address)
        .ok_or(NoSignIn::Unsaid)?;
    if !its_own(issuer) {
        return Err(NoSignIn::Elsewhere);
    }
    let about = read(&well_known(issuer, "oauth-authorization-server")).await?;
    if about["issuer"] != issuer {
        return Err(NoSignIn::Elsewhere);
    }
    let at = |name: &str, missing: NoSignIn| match about[name].as_str() {
        Some(url) if its_own(url) => Ok(url.to_string()),
        Some(_) => Err(NoSignIn::Elsewhere),
        None => Err(missing),
    };
    let scopes = server["scopes_supported"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let scopes: Vec<&str> = scopes
        .iter()
        .filter_map(Value::as_str)
        .filter(|scope| is_scope(scope))
        .collect();
    Ok(SignIn {
        authorize: at("authorization_endpoint", NoSignIn::Unsaid)?,
        token: at("token_endpoint", NoSignIn::Unsaid)?,
        register: at("registration_endpoint", NoSignIn::Closed)?,
        scope: scopes.join(" "),
        resource: Some(address.to_string()),
    })
}

/// Where the server at `address` says `what` it knows about itself.
fn well_known(address: &str, what: &str) -> String {
    let rest = address.trim_start_matches("https://");
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    match path.trim_end_matches('/') {
        "" => format!("https://{host}/.well-known/{what}"),
        path => format!("https://{host}/.well-known/{what}/{path}"),
    }
}

/// Whether `text` is one permission, as OAuth writes them.
fn is_scope(text: &str) -> bool {
    (1..=100).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
}

async fn read(address: &str) -> Result<Value, NoSignIn> {
    let response = client::get(address)
        .configure_transport(no_redirects)
        .accept_json()
        .timeout(30.seconds())
        .await
        .map_err(|_| NoSignIn::Unsaid)?;
    let said = response.json().ok().filter(|_| response.successful());
    said.ok_or(NoSignIn::Unsaid)
}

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

    /// The tools the server has, as it describes them.
    pub async fn tools(&self) -> Result<Vec<Value>, Refusal> {
        let mut tools = Vec::new();
        let mut from = json!({});
        for _ in 0..PAGES {
            let (_, mut page) = self.ask(2, "tools/list", from).await?;
            tools.append(page["tools"].as_array_mut().ok_or(Refusal::Unanswered)?);
            match page["nextCursor"].take() {
                Value::String(next) => from = json!({ "cursor": next }),
                _ => break,
            }
        }
        Ok(tools)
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
