//! What the model gateway may forward.
//!
//! An agent reaches its model only through Tollgate's gateway, with its run's token in
//! place of a provider key. The gateway asks [`check`] about every call before it adds
//! the real key: the call must be a `POST` to one of the provider's model endpoints, for
//! the run's model, with a JSON object as its body. And every tool the body declares must
//! be one the agent runs itself. Providers also offer tools that run on their side, such
//! as web search, fetching a URL or calling a remote MCP server, and those would let an
//! agent send data anywhere through the provider's network, past the sandbox's closed
//! egress (THREAT-MODEL.md, T3). Tools are allowed by kind, so a provider tool added
//! later is refused until it is reviewed here.
//!
//! The body is read with the core's strict JSON reader, which refuses duplicate keys, so
//! the gateway can't forward a body that this check read differently.
//!
//! Each API names its model in its own place: Anthropic's and OpenAI's in the body,
//! Google's in the path (`/v1beta/models/{model}:generateContent`). Gemini CLI calls
//! helper models of its own choosing for small tasks, with no setting to change them, so
//! a Google call is sent to the run's model whichever model it names. The other APIs
//! must name the run's model.

use std::fmt;

use crate::json::{self, Value};

/// The model API a route speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Api {
    /// Anthropic's Messages API.
    Anthropic,
    /// OpenAI's Chat Completions and Responses APIs.
    Openai,
    /// Google's Gemini API (`generativelanguage.googleapis.com`).
    Google,
    /// OpenAI's Responses API on a person's own ChatGPT plan (`crate::plan`), which is
    /// all that OpenAI serves there.
    ChatgptPlan,
}

impl Api {
    /// The API a route's provider name stands for: `anthropic`, `openai` or `google`.
    pub fn parse(provider: &str) -> Option<Api> {
        match provider {
            "anthropic" => Some(Api::Anthropic),
            "openai" => Some(Api::Openai),
            "google" => Some(Api::Google),
            _ => None,
        }
    }

    /// Whether a route of this API can call `model`. Google's API names the model in the
    /// path, so there it must be a plain model ID such as `gemini-2.5-pro`.
    pub fn accepts_model(self, model: &str) -> bool {
        match self {
            Api::Google => is_model_name(model),
            Api::Anthropic | Api::Openai | Api::ChatgptPlan => !model.trim().is_empty(),
        }
    }

    /// The provider name, as routes store it.
    pub fn as_str(self) -> &'static str {
        match self {
            Api::Anthropic => "anthropic",
            Api::Openai | Api::ChatgptPlan => "openai",
            Api::Google => "google",
        }
    }
}

/// A call the gateway may forward.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    /// The model the call reaches: always the run's.
    pub model: String,
    /// The path and query to send, relative to the route's base URL.
    pub upstream: String,
    /// Whether the provider bills the call. Counting tokens is free.
    pub billed: bool,
}

/// Why the gateway refuses a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Not a `POST` to one of the API's model endpoints.
    NotAnEndpoint,
    /// The body is not a JSON object.
    NotJson,
    /// The body names another model than the run's, or none.
    OtherModel {
        /// The model the call named, if any.
        asked: Option<String>,
        /// The run's model.
        allowed: String,
    },
    /// The run's model can't be written into a Google API path.
    UnusableModel {
        /// The run's model.
        model: String,
    },
    /// The body lets OpenAI keep a call made on a person's own plan.
    Stored,
    /// The body declares a tool or server that runs at the provider.
    ProviderTool {
        /// The tool's kind, or the field that declares it.
        kind: String,
    },
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NotAnEndpoint => write!(f, "Only the route's model endpoints are reachable."),
            Refusal::NotJson => write!(f, "The request body is not JSON."),
            Refusal::OtherModel { allowed, .. } => write!(f, "This run may only use {allowed}."),
            Refusal::UnusableModel { model } => {
                write!(
                    f,
                    "The route's model, {model:?}, is not a model name Google's API accepts."
                )
            }
            Refusal::Stored => write!(f, "A call on a person's own plan must set store to false."),
            Refusal::ProviderTool { kind } => write!(
                f,
                "Only tools the agent runs itself are forwarded, and {kind} runs at the provider."
            ),
        }
    }
}

/// Decides whether the gateway may forward a call for a run whose route speaks `api` and
/// calls `model`. `path` is relative to the gateway, such as `/v1/messages`, and `query`
/// is the request's query string, without the `?`.
///
/// Query strings aren't forwarded, except Google's `alt=sse`, which asks for a stream of
/// server-sent events. Anything else in a query is dropped, a key included.
pub fn check(
    api: Api,
    method: &str,
    path: &str,
    query: Option<&str>,
    body: &[u8],
    model: &str,
) -> Result<Call, Refusal> {
    if method != "POST" {
        return Err(Refusal::NotAnEndpoint);
    }
    let (upstream, billed) = match api {
        Api::Anthropic => match path {
            "/v1/messages" => (path.to_string(), true),
            "/v1/messages/count_tokens" => (path.to_string(), false),
            _ => return Err(Refusal::NotAnEndpoint),
        },
        Api::Openai => match path {
            "/v1/chat/completions" | "/v1/responses" => (path.to_string(), true),
            _ => return Err(Refusal::NotAnEndpoint),
        },
        Api::ChatgptPlan => match path {
            "/v1/responses" => (path.to_string(), true),
            _ => return Err(Refusal::NotAnEndpoint),
        },
        Api::Google => google_endpoint(path, query, model)?,
    };

    let body = std::str::from_utf8(body)
        .ok()
        .and_then(|text| json::parse(text).ok())
        .filter(|body| body.as_object().is_some())
        .ok_or(Refusal::NotJson)?;
    if api != Api::Google {
        let asked = body.get("model").and_then(Value::as_str);
        if asked != Some(model) {
            return Err(Refusal::OtherModel {
                asked: asked.map(String::from),
                allowed: model.to_string(),
            });
        }
    }
    if api == Api::ChatgptPlan && body.get("store") != Some(&Value::Bool(false)) {
        return Err(Refusal::Stored);
    }
    if let Some(kind) = provider_tool(api, path, &body) {
        return Err(Refusal::ProviderTool { kind });
    }
    Ok(Call {
        model: model.to_string(),
        upstream,
        billed,
    })
}

/// `/{version}/models/{model}:{method}`, sent to the run's model.
fn google_endpoint(path: &str, query: Option<&str>, model: &str) -> Result<(String, bool), Refusal> {
    let mut parts = path.strip_prefix('/').unwrap_or_default().split('/');
    let (Some(version), Some("models"), Some(call), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(Refusal::NotAnEndpoint);
    };
    let Some((asked, method)) = call.split_once(':') else {
        return Err(Refusal::NotAnEndpoint);
    };
    let billed = match method {
        "generateContent" | "streamGenerateContent" => true,
        "countTokens" => false,
        _ => return Err(Refusal::NotAnEndpoint),
    };
    if !matches!(version, "v1beta" | "v1") || !is_model_name(asked) {
        return Err(Refusal::NotAnEndpoint);
    }
    if !Api::Google.accepts_model(model) {
        return Err(Refusal::UnusableModel {
            model: model.to_string(),
        });
    }
    let stream =
        method == "streamGenerateContent" && query.is_some_and(|query| query.split('&').any(|pair| pair == "alt=sse"));
    let mut upstream = format!("/{version}/models/{model}:{method}");
    if stream {
        upstream.push_str("?alt=sse");
    }
    Ok((upstream, billed))
}

/// A model ID as Google's API writes it in a path, such as `gemini-2.5-pro`.
fn is_model_name(name: &str) -> bool {
    name.len() <= 128
        && name.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
}

/// The first tool or server in `body` that would run at the provider, if any.
fn provider_tool(api: Api, path: &str, body: &Value) -> Option<String> {
    let declared = |field: &str| body.get(field).is_some_and(|value| *value != Value::Null);
    match api {
        Api::Anthropic => {
            if declared("mcp_servers") {
                return Some("mcp_servers".into());
            }
            tools(body).find_map(|tool| {
                let kind = tool.get("type").and_then(Value::as_str);
                // Anthropic-defined tools that the client carries out, versioned by date.
                let client = ["bash_", "text_editor_", "computer_", "memory_"];
                match kind {
                    None | Some("custom") => None,
                    Some(kind) if client.iter().any(|prefix| kind.starts_with(prefix)) => None,
                    Some(kind) => Some(kind.to_string()),
                }
            })
        }
        Api::Openai | Api::ChatgptPlan => {
            if path == "/v1/chat/completions" && declared("web_search_options") {
                return Some("web_search_options".into());
            }
            tools(body).find_map(openai_provider_tool)
        }
        Api::Google => tools(body).find_map(|tool| {
            let Some(members) = tool.as_object() else {
                return Some("a tool that is not an object".into());
            };
            members
                .iter()
                .map(|(name, _)| name.as_str())
                .find(|name| !matches!(*name, "functionDeclarations" | "function_declarations"))
                .map(String::from)
        }),
    }
}

/// The kind of the first tool in `tool` that runs at OpenAI. A namespace only groups
/// tools under one name (Codex groups its own functions this way), so it is judged by
/// what it holds. Nesting is bounded by the JSON parser's depth limit.
fn openai_provider_tool(tool: &Value) -> Option<String> {
    match tool.get("type").and_then(Value::as_str) {
        // Tools the client carries out: its own functions and grammars, and the shell,
        // patch and computer tools whose calls come back to the client.
        Some("function" | "custom" | "local_shell" | "shell" | "apply_patch" | "computer_use_preview") => None,
        Some("namespace") => match tool.get("tools").and_then(Value::as_array) {
            Some(members) => members.iter().find_map(openai_provider_tool),
            None => Some("a namespace without tools".into()),
        },
        Some(kind) => Some(kind.to_string()),
        None => Some("a tool without a type".into()),
    }
}

fn tools(body: &Value) -> impl Iterator<Item = &Value> {
    body.get("tools").and_then(Value::as_array).unwrap_or_default().iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn post(api: Api, path: &str, body: &str) -> Result<Call, Refusal> {
        check(api, "POST", path, None, body.as_bytes(), "the-model")
    }

    fn tool(kind: &str) -> Refusal {
        Refusal::ProviderTool { kind: kind.into() }
    }

    #[test]
    fn only_model_endpoints_with_the_runs_model_are_forwarded() {
        let message = r#"{"model":"the-model","messages":[]}"#;
        let sent = post(Api::Anthropic, "/v1/messages", message).unwrap();
        assert_eq!((sent.upstream.as_str(), sent.billed), ("/v1/messages", true));
        assert!(
            !post(Api::Anthropic, "/v1/messages/count_tokens", message)
                .unwrap()
                .billed
        );
        assert!(post(Api::Openai, "/v1/responses", message).is_ok());
        assert!(post(Api::Openai, "/v1/chat/completions", message).is_ok());

        for (api, path) in [
            (Api::Anthropic, "/v1/files"),
            (Api::Anthropic, "/v1/messages/batches"),
            (Api::Openai, "/v1/files"),
            (Api::Openai, "/v1/messages"),
            (Api::Google, "/v1beta/files"),
            (Api::Google, "/v1beta/models/x:embedContent"),
            (Api::Google, "/v1beta/models/x:generateContent/more"),
            (Api::Google, "/v1beta/tunedModels/x:generateContent"),
            (Api::Google, "/v2/models/x:generateContent"),
            (Api::Google, "/v1beta/models/..:generateContent"),
        ] {
            assert_eq!(post(api, path, message), Err(Refusal::NotAnEndpoint), "{api:?} {path}");
        }
        assert_eq!(
            check(
                Api::Anthropic,
                "GET",
                "/v1/messages",
                None,
                message.as_bytes(),
                "the-model"
            ),
            Err(Refusal::NotAnEndpoint)
        );

        assert_eq!(
            post(Api::Anthropic, "/v1/messages", r#"{"model":"other","messages":[]}"#),
            Err(Refusal::OtherModel {
                asked: Some("other".into()),
                allowed: "the-model".into()
            })
        );
        assert!(matches!(
            post(Api::Openai, "/v1/responses", r#"{"input":"hi"}"#),
            Err(Refusal::OtherModel { asked: None, .. })
        ));
        for body in [
            "",
            "not json",
            "[]",
            r#""the-model""#,
            r#"{"model":"the-model","model":"other"}"#,
        ] {
            assert_eq!(
                post(Api::Anthropic, "/v1/messages", body),
                Err(Refusal::NotJson),
                "{body}"
            );
        }
    }

    #[test]
    fn a_google_call_goes_to_the_runs_model_with_only_alt_sse_kept() {
        let body = r#"{"contents":[{"role":"user","parts":[{"text":"hi"}]}]}"#;
        let call =
            |path: &str, query: Option<&str>| check(Api::Google, "POST", path, query, body.as_bytes(), "gemini-pro");

        let sent = call("/v1beta/models/gemini-flash-lite:generateContent", None).unwrap();
        assert_eq!(sent.upstream, "/v1beta/models/gemini-pro:generateContent");
        assert_eq!(sent.model, "gemini-pro");
        assert!(sent.billed);
        let streamed = call(
            "/v1beta/models/gemini-pro:streamGenerateContent",
            Some("key=tgw_x&alt=sse"),
        )
        .unwrap();
        assert_eq!(
            streamed.upstream,
            "/v1beta/models/gemini-pro:streamGenerateContent?alt=sse"
        );
        let counted = call("/v1/models/gemini-pro:countTokens", Some("alt=sse")).unwrap();
        assert_eq!(
            (counted.upstream.as_str(), counted.billed),
            ("/v1/models/gemini-pro:countTokens", false)
        );

        assert_eq!(
            check(
                Api::Google,
                "POST",
                "/v1beta/models/x:generateContent",
                None,
                body.as_bytes(),
                "a/../../v1beta/files?"
            ),
            Err(Refusal::UnusableModel {
                model: "a/../../v1beta/files?".into()
            })
        );
    }

    // THREAT-MODEL.md, T3: a tool that runs at the provider is a way out of the sandbox.
    #[test]
    fn tools_that_run_at_the_provider_are_refused() {
        let anthropic = |tools: &str| {
            post(
                Api::Anthropic,
                "/v1/messages",
                &format!(r#"{{"model":"the-model","messages":[],"tools":{tools}}}"#),
            )
        };
        assert!(anthropic(r#"[{"name":"Read","input_schema":{"type":"object"}}]"#).is_ok());
        assert!(anthropic(r#"[{"type":"custom","name":"x","input_schema":{}},{"type":"bash_20250124","name":"bash"},{"type":"text_editor_20250728","name":"e"},{"type":"memory_20250818","name":"memory"}]"#).is_ok());
        assert_eq!(
            anthropic(r#"[{"type":"web_search_20250305","name":"web_search"}]"#),
            Err(tool("web_search_20250305"))
        );
        assert_eq!(
            anthropic(r#"[{"name":"Read","input_schema":{}},{"type":"web_fetch_20250910","name":"web_fetch"}]"#),
            Err(tool("web_fetch_20250910"))
        );
        assert_eq!(
            anthropic(r#"[{"type":"code_execution_20250825","name":"x"}]"#),
            Err(tool("code_execution_20250825"))
        );
        assert_eq!(
            anthropic(r#"[{"type":"mcp_toolset","mcp_server_name":"x"}]"#),
            Err(tool("mcp_toolset"))
        );
        assert_eq!(
            post(
                Api::Anthropic,
                "/v1/messages",
                r#"{"model":"the-model","messages":[],"mcp_servers":[{"type":"url","url":"https://example.com/mcp"}]}"#
            ),
            Err(tool("mcp_servers"))
        );
        assert!(
            post(
                Api::Anthropic,
                "/v1/messages",
                r#"{"model":"the-model","messages":[],"mcp_servers":null}"#
            )
            .is_ok()
        );

        let openai = |tools: &str| {
            post(
                Api::Openai,
                "/v1/responses",
                &format!(r#"{{"model":"the-model","input":[],"tools":{tools}}}"#),
            )
        };
        assert!(openai(r#"[{"type":"function","name":"shell","parameters":{}},{"type":"custom","name":"apply_patch"},{"type":"local_shell"}]"#).is_ok());
        assert_eq!(
            openai(r#"[{"type":"function","name":"f"},{"type":"web_search","external_web_access":true}]"#),
            Err(tool("web_search"))
        );
        assert_eq!(
            openai(r#"[{"type":"web_search_preview"}]"#),
            Err(tool("web_search_preview"))
        );
        assert_eq!(
            openai(r#"[{"type":"mcp","server_url":"https://example.com"}]"#),
            Err(tool("mcp"))
        );
        assert_eq!(
            openai(r#"[{"type":"file_search","vector_store_ids":["vs_1"]}]"#),
            Err(tool("file_search"))
        );
        assert_eq!(openai(r#"[{"name":"untyped"}]"#), Err(tool("a tool without a type")));
        // Codex 0.179 sends its own functions grouped into namespaces.
        let codex = r#"[{"type":"namespace","name":"goals","tools":[{"type":"function","name":"get_goal"}]}]"#;
        assert!(openai(codex).is_ok());
        assert_eq!(
            openai(
                r#"[{"type":"namespace","name":"n","tools":[{"type":"function","name":"f"},{"type":"web_search"}]}]"#
            ),
            Err(tool("web_search"))
        );
        assert_eq!(
            openai(r#"[{"type":"namespace","tools":[{"type":"namespace","tools":[{"type":"mcp"}]}]}]"#),
            Err(tool("mcp"))
        );
        assert_eq!(
            openai(r#"[{"type":"namespace","name":"n"}]"#),
            Err(tool("a namespace without tools"))
        );
        assert_eq!(
            post(
                Api::Openai,
                "/v1/chat/completions",
                r#"{"model":"the-model","messages":[],"web_search_options":{}}"#
            ),
            Err(tool("web_search_options"))
        );

        let google = |tools: &str| {
            check(
                Api::Google,
                "POST",
                "/v1beta/models/m:generateContent",
                None,
                format!(r#"{{"contents":[],"tools":{tools}}}"#).as_bytes(),
                "the-model",
            )
        };
        assert!(google(r#"[{"functionDeclarations":[{"name":"read_file"}]},{"function_declarations":[]}]"#).is_ok());
        assert_eq!(google(r#"[{"googleSearch":{}}]"#), Err(tool("googleSearch")));
        assert_eq!(google(r#"[{"url_context":{}}]"#), Err(tool("url_context")));
        assert_eq!(
            google(r#"[{"functionDeclarations":[],"codeExecution":{}}]"#),
            Err(tool("codeExecution"))
        );
        assert_eq!(google(r#"["googleSearch"]"#), Err(tool("a tool that is not an object")));
    }

    #[test]
    fn refusals_say_why() {
        assert_eq!(
            Refusal::NotAnEndpoint.to_string(),
            "Only the route's model endpoints are reachable."
        );
        assert_eq!(
            tool("web_search").to_string(),
            "Only tools the agent runs itself are forwarded, and web_search runs at the provider."
        );
        assert_eq!(Api::parse("google").map(Api::as_str), Some("google"));
        assert!(Api::Google.accepts_model("gemini-2.5-pro"));
        assert!(!Api::Google.accepts_model("gemini/../files") && !Api::Google.accepts_model(".hidden"));
        assert!(Api::Anthropic.accepts_model("claude-opus-5-5") && !Api::Openai.accepts_model(" "));
        assert_eq!(Api::parse("Google"), None);
    }
}
