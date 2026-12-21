//! The model gateway: the only place an agent's model traffic can reach.
//!
//! An agent calls it with its run's token instead of a provider key, and a run's reviewer
//! with its own. The gateway forwards the request to the caller's route, with the route's
//! real key, or with the sign-in of the run's requester when their own plan pays, only for
//! that route's model and its model endpoints, never with a tool that runs at the provider
//! (the trust core decides, in `tollgate_core::gateway`), and only while the caller has
//! budget, or the plan tokens, left. It
//! meters each response and logs every request, forwarded or refused. Responses are read in full,
//! metered and recorded before they are returned, so a dropped connection can't skip
//! the accounting.

use laravel::http::client;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::gateway::{self, Refusal};
use tollgate_core::hash::sha256;
use tollgate_core::routing::{self, Usage};
use tracing::Instrument;

use crate::actions::{budgets, plans};
use crate::integrations::chatgpt;
use crate::models::{AgentRun, GatewayRequest, ModelProvider, ModelRoute, Project, ReviewerRun, RunStatus};
use crate::telemetry;

pub async fn forward(Params(path): Params<String>, request: Request) -> laravel::Result<Response> {
    let path = format!("/{}", path.trim_start_matches('/'));
    let Some(token) = token_of(&request) else {
        return Ok(error(
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "No Tollgate run token.",
        ));
    };
    let Some(caller) = Caller::holding(&token).await? else {
        return Ok(error(
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "This run token is not valid now.",
        ));
    };
    let project = Project::find_or_fail(caller.run.project_id).await?;
    let route_name = caller.route().unwrap_or_default();
    let Some(route) = ModelRoute::first_where(
        ModelRoute::organization_id.eq(project.organization_id) & ModelRoute::name.eq(&route_name),
    )
    .await?
    else {
        return refuse(
            &caller,
            &request,
            &path,
            None,
            StatusCode::SERVICE_UNAVAILABLE,
            "The run's route no longer exists.",
        )
        .await;
    };

    let content = request
        .content()
        .map(|content| content.as_ref().to_vec())
        .unwrap_or_default();
    let call = gateway::check(
        route.api(),
        request.method().as_str(),
        &path,
        request.uri().query(),
        &content,
        &route.model,
    );
    let call = match call {
        Ok(call) => call,
        Err(refusal) => {
            let (status, model) = match &refusal {
                Refusal::NotJson => (StatusCode::BAD_REQUEST, None),
                Refusal::OtherModel { asked, .. } => (StatusCode::FORBIDDEN, asked.clone()),
                Refusal::UnusableModel { .. } => (StatusCode::SERVICE_UNAVAILABLE, None),
                _ => (StatusCode::FORBIDDEN, None),
            };
            return refuse(&caller, &request, &path, model, status, &refusal.to_string()).await;
        }
    };
    let Ok(mut body) = serde_json::from_slice::<Value>(&content) else {
        let message = Refusal::NotJson.to_string();
        return refuse(&caller, &request, &path, None, StatusCode::BAD_REQUEST, &message).await;
    };
    let model = Some(call.model.clone());

    // A route edited while the run is under way must not change who pays for it.
    if route.on_own_plan() != caller.plan_token_limit().is_some() {
        let message = "The run's route changed who pays for it since the run started.";
        return refuse(
            &caller,
            &request,
            &path,
            model,
            StatusCode::SERVICE_UNAVAILABLE,
            message,
        )
        .await;
    }
    let requester = caller.run.requested_by_id;
    if let Some(limit) = caller.plan_token_limit() {
        let allowance = plans::allowance(&caller.run, caller.reviewer_id(), limit).await?;
        if let Some(exhausted) = allowance.exhausted() {
            let message = exhausted.to_string();
            return refuse(&caller, &request, &path, model, StatusCode::PAYMENT_REQUIRED, &message).await;
        }
    }

    let reserved = caller.reserved_cents();
    match budgets::spent_cents(caller.run.id, caller.reviewer_id()).await? {
        None => {
            let message = "The usage of an earlier request is unknown, so the run's budget can't be tracked.";
            return refuse(&caller, &request, &path, model, StatusCode::PAYMENT_REQUIRED, message).await;
        }
        Some(spent) if caller.plan_token_limit().is_none() && !routing::may_forward(spent, reserved) => {
            let message = format!("The run has spent its {reserved}¢ budget.");
            return refuse(&caller, &request, &path, model, StatusCode::PAYMENT_REQUIRED, &message).await;
        }
        Some(_) => {}
    }
    let key = if route.on_own_plan() {
        plans::access_token(requester).await?.map_err(|none| none.to_string())
    } else {
        route.api_key().ok_or_else(|| {
            format!(
                "The route's credential, {}, is not set on this server.",
                route.credential
            )
        })
    };
    let key = match key {
        Ok(key) => key,
        Err(message) => {
            return refuse(
                &caller,
                &request,
                &path,
                model,
                StatusCode::SERVICE_UNAVAILABLE,
                &message,
            )
            .await;
        }
    };
    // Without this, OpenAI leaves usage out of streamed chat completions.
    if route.provider == ModelProvider::Openai && path == "/v1/chat/completions" && body["stream"] == json!(true) {
        body["stream_options"]["include_usage"] = json!(true);
    }

    let mut logged = create!(GatewayRequest {
        agent_run_id: caller.run.id,
        reviewer_run_id: caller.reviewer_id(),
        method: "POST",
        path: &path,
        model: model.clone(),
        status: GatewayRequest::IN_FLIGHT,
        plan_user_id: route.on_own_plan().then_some(requester),
    })
    .await?;

    let mut upstream = client::base_url(route.upstream())
        .timeout(600.seconds())
        .header("content-type", "application/json");
    upstream = match route.provider {
        ModelProvider::Anthropic => {
            let version = request.header("anthropic-version").unwrap_or("2023-06-01").to_string();
            let mut upstream = upstream
                .header("x-api-key", key.as_str())
                .header("anthropic-version", version.as_str());
            if let Some(beta) = request.header("anthropic-beta") {
                upstream = upstream.header("anthropic-beta", beta);
            }
            upstream
        }
        ModelProvider::Openai => upstream.token(&key),
        ModelProvider::Google => upstream.header("x-goog-api-key", key.as_str()),
    };
    let server = route
        .upstream()
        .trim_start_matches("https://")
        .split(['/', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    let span = telemetry::chat(caller.run.id, route.provider.as_str(), &route.model, &server);
    let response = match upstream
        .post(&call.upstream)
        .json(&body)
        .into_future()
        .instrument(span.clone())
        .await
    {
        Ok(response) => response,
        Err(_) => {
            telemetry::failed(&span, "connection");
            // The provider may have billed a request whose answer was lost: its usage
            // is unknown, so the run can't spend more and settles at its whole hold.
            let plan_tokens = caller.charge(None).await?;
            update!(logged {
                status: 502,
                plan_tokens
            })
            .await?;
            return Ok(error(
                StatusCode::BAD_GATEWAY,
                "api_error",
                "The model provider could not be reached.",
            ));
        }
    };
    let status = response.status();
    let content_type = response
        .header("content-type")
        .unwrap_or("application/json")
        .to_string();

    // Providers don't bill failed requests, and counting tokens is free.
    let usage = if !response.successful() || !call.billed {
        Some(Usage::default())
    } else {
        usage_of(response.bytes(), content_type.starts_with("text/event-stream"))
    };
    let cost = usage.map(|usage| route.core().cost_cents(usage));
    if let Some(usage) = usage {
        telemetry::record_usage(&span, usage.input_tokens, usage.output_tokens);
    }
    if !status.is_success() {
        telemetry::failed(&span, status.as_str());
    }
    if route.on_own_plan() {
        let refused = chatgpt::refusal(status, response.bytes());
        plans::heard(requester, refused, status == StatusCode::UNAUTHORIZED).await?;
    }
    let plan_tokens = caller.charge(usage).await?;
    let as_i64 = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
    update!(logged {
        status: i32::from(status.as_u16()),
        input_tokens: usage.map(|u| as_i64(u.input_tokens)),
        output_tokens: usage.map(|u| as_i64(u.output_tokens)),
        cost_cents: cost.map(as_i64),
        plan_tokens,
    })
    .await?;

    Ok(response
        .bytes()
        .to_vec()
        .with_status(status)
        .with_header("content-type", content_type.as_str())
        .into_response())
}

/// The run token, as Anthropic's (`x-api-key`), Google's (`x-goog-api-key`) or OpenAI's
/// (`Authorization`) clients send it.
fn token_of(request: &Request) -> Option<String> {
    let token = request
        .header("x-api-key")
        .or_else(|| request.header("x-goog-api-key"))
        .or_else(|| {
            request
                .header("authorization")
                .and_then(|value| value.strip_prefix("Bearer "))
        })?;
    let token = token.trim();
    token.starts_with("tgw_").then(|| token.to_string())
}

/// Whose token a request carries: a running run's agent, or one of its reviewers while
/// that reviewer runs. Each spends from its own reservation, on its own route.
struct Caller {
    run: AgentRun,
    reviewer: Option<ReviewerRun>,
}

impl Caller {
    async fn holding(token: &str) -> laravel::Result<Option<Caller>> {
        let hash = sha256(token.as_bytes()).to_hex();
        let running = |run: &AgentRun| run.status == RunStatus::Running;
        if let Some(run) =
            AgentRun::first_where(AgentRun::gateway_token_hash.eq(&hash) & AgentRun::settled_at.is_null()).await?
        {
            return Ok(running(&run).then_some(Caller { run, reviewer: None }));
        }
        let Some(reviewer) =
            ReviewerRun::first_where(ReviewerRun::gateway_token_hash.eq(&hash) & ReviewerRun::settled_at.is_null())
                .await?
        else {
            return Ok(None);
        };
        let run = AgentRun::find_or_fail(reviewer.agent_run_id).await?;
        Ok(running(&run).then_some(Caller {
            run,
            reviewer: Some(reviewer),
        }))
    }

    fn route(&self) -> Option<String> {
        match &self.reviewer {
            Some(reviewer) => reviewer.route.clone(),
            None => self.run.route.clone(),
        }
    }

    fn reserved_cents(&self) -> u64 {
        let reserved = match &self.reviewer {
            Some(reviewer) => reviewer.budget_reserved_cents,
            None => self.run.budget_reserved_cents,
        };
        u64::try_from(reserved).unwrap_or_default()
    }

    /// The most tokens it may use of the requester's own plan, when that pays for it.
    fn plan_token_limit(&self) -> Option<u64> {
        let limit = match &self.reviewer {
            Some(reviewer) => reviewer.plan_token_limit,
            None => self.run.plan_token_limit,
        };
        limit.map(|limit| u64::try_from(limit).unwrap_or_default())
    }

    /// The tokens to count against the requester's plan for a call that reported
    /// `usage`, or `None` when the organization pays.
    async fn charge(&self, usage: Option<Usage>) -> laravel::Result<Option<i64>> {
        match self.plan_token_limit() {
            Some(limit) => Ok(Some(
                plans::charge(self.run.id, self.reviewer_id(), limit, usage).await?,
            )),
            None => Ok(None),
        }
    }

    fn reviewer_id(&self) -> Option<u64> {
        self.reviewer.as_ref().map(|reviewer| reviewer.id)
    }
}

async fn refuse(
    caller: &Caller,
    request: &Request,
    path: &str,
    model: Option<String>,
    status: StatusCode,
    message: &str,
) -> laravel::Result<Response> {
    let method: String = request.method().as_str().chars().take(8).collect();
    let path: String = path.chars().take(255).collect();
    create!(GatewayRequest {
        agent_run_id: caller.run.id,
        reviewer_run_id: caller.reviewer_id(),
        method,
        path,
        model,
        status: i32::from(status.as_u16()),
        refused: message,
    })
    .await?;
    let kind = match status {
        StatusCode::FORBIDDEN => "permission_error",
        StatusCode::PAYMENT_REQUIRED => "budget_exhausted",
        StatusCode::BAD_REQUEST => "invalid_request_error",
        _ => "api_error",
    };
    Ok(error(status, kind, message))
}

fn error(status: StatusCode, kind: &str, message: &str) -> Response {
    Json(json!({ "type": "error", "error": { "type": kind, "message": message } }))
        .with_status(status)
        .into_response()
}

/// The tokens a response reports, from a JSON body or every event of a stream. Counts
/// can appear in several events (Anthropic sends input tokens first and a running
/// output count after; Google repeats running totals in each chunk), so the largest of
/// each wins. `None` if no usage is reported.
pub fn usage_of(body: &[u8], stream: bool) -> Option<Usage> {
    let documents: Vec<Value> = if stream {
        String::from_utf8_lossy(body)
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .filter_map(|data| serde_json::from_str(data.trim()).ok())
            .collect()
    } else {
        // Google streams a JSON array of chunks when it is not asked for events.
        match serde_json::from_slice(body) {
            Ok(Value::Array(chunks)) => chunks,
            Ok(document) => vec![document],
            Err(_) => Vec::new(),
        }
    };
    let mut found = false;
    let mut usage = Usage::default();
    for document in &documents {
        for candidate in [
            &document["usage"],
            &document["message"]["usage"],
            &document["response"]["usage"],
            &document["usageMetadata"],
        ] {
            if !candidate.is_object() {
                continue;
            }
            let count = |key: &str| candidate[key].as_u64().unwrap_or(0);
            // Google's prompt count already includes its cached tokens, and thinking is
            // billed as output.
            let input = count("input_tokens")
                + count("cache_creation_input_tokens")
                + count("cache_read_input_tokens")
                + count("prompt_tokens")
                + count("promptTokenCount")
                + count("toolUsePromptTokenCount");
            let output = count("output_tokens")
                + count("completion_tokens")
                + count("candidatesTokenCount")
                + count("thoughtsTokenCount");
            found = true;
            usage.input_tokens = usage.input_tokens.max(input);
            usage.output_tokens = usage.output_tokens.max(output);
        }
    }
    found.then_some(usage)
}

#[cfg(test)]
mod tests {
    use super::usage_of;

    #[test]
    fn usage_is_read_from_bodies_and_streams() {
        let anthropic = br#"{"id":"msg","usage":{"input_tokens":100,"cache_read_input_tokens":50,"output_tokens":20}}"#;
        let usage = usage_of(anthropic, false).unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens), (150, 20));

        let stream = b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":1200,\"output_tokens\":1}}}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":340}}\n\n";
        let usage = usage_of(stream, true).unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens), (1200, 340));

        let openai = b"data: {\"choices\":[]}\n\ndata: {\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":5}}\n\ndata: [DONE]\n\n";
        let usage = usage_of(openai, true).unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens), (10, 5));

        let google = br#"{"candidates":[],"usageMetadata":{"promptTokenCount":900,"cachedContentTokenCount":400,"toolUsePromptTokenCount":100,"candidatesTokenCount":40,"thoughtsTokenCount":60,"totalTokenCount":1100}}"#;
        let usage = usage_of(google, false).unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens), (1000, 100));
        let chunks = br#"[{"usageMetadata":{"promptTokenCount":50}},{"usageMetadata":{"promptTokenCount":50,"candidatesTokenCount":7}}]"#;
        let usage = usage_of(chunks, false).unwrap();
        assert_eq!((usage.input_tokens, usage.output_tokens), (50, 7));

        assert_eq!(usage_of(br#"{"id":"x"}"#, false), None);
        assert_eq!(usage_of(b"not json", false), None);
    }
}
