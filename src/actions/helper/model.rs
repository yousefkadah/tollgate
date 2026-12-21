//! Which model answers, and one call to it: held, sent, metered and settled.

use laravel::http::client::{self, Response};
use laravel::model::{create, update};
use laravel::time::ToSpan;
use serde_json::{Value, json};
use tollgate_core::gateway;
use tollgate_core::plan::Standing;
use tollgate_core::routing::{self, Need, Passed, Usage};
use tollgate_core::rules::DataClass;

use crate::actions::plans::{self, NoToken};
use crate::actions::{budgets, rules};
use crate::http::handlers::gateway::usage_of;
use crate::integrations::chatgpt;
use crate::models::{HelperCall, ModelProvider, ModelRoute, Organization, User};

/// The most tokens one answer may have. OpenAI doesn't let a call on a person's plan say
/// so; there it is what is held for the answer.
const REPLY_TOKENS: u64 = 8_000;

/// What an answer usually takes, to find the cheapest route by.
const USUAL: Usage = Usage {
    input_tokens: 8_000,
    output_tokens: 500,
};

/// How long an answer may take.
const ANSWER_SECONDS: i64 = 180;

/// How long until a call that never ended is taken for lost.
const LOST_AFTER_MINUTES: i64 = 15;

/// The route that answers `user`: the cheapest the organization's rules allow, so their
/// own plan if they have one ready. `Err` says what to do when there is none.
pub async fn choose(organization: &Organization, user: &User) -> laravel::Result<Result<ModelRoute, String>> {
    let routes = ModelRoute::query()
        .filter(ModelRoute::organization_id.eq(organization.id))
        .order_by(ModelRoute::name.asc())
        .get()
        .await?;
    if routes.is_empty() {
        return Ok(Err(
            "Connect an AI first: your ChatGPT plan on your accounts page, or an API key on the Models page.".into(),
        ));
    }
    let (usable, keyless): (Vec<ModelRoute>, Vec<ModelRoute>) = routes
        .into_iter()
        .partition(|route| route.on_own_plan() || route.api_key().is_some());

    let plan = if usable.iter().any(ModelRoute::on_own_plan) {
        plans::standing(user.id).await?
    } else {
        Standing::NotConnected
    };
    let rules = rules::of_organization(organization.id).await?;
    let core: Vec<_> = usable.iter().map(ModelRoute::core).collect();
    let decision = routing::choose(
        &core,
        &Need {
            // What Tollgate is set up like is the organization's own business.
            data_class: DataClass::Internal,
            models: rules.models.as_deref(),
            estimate: USUAL,
            budget_cents: None,
            provider: None,
            plan,
        },
    );
    if let Some(chosen) = &decision.chosen
        && let Some(route) = usable.into_iter().find(|route| route.name == *chosen)
    {
        return Ok(Ok(route));
    }

    let mut reasons: Vec<String> = decision
        .considered
        .iter()
        .filter_map(|considered| {
            let passed = considered.passed.as_ref()?;
            Some(match passed {
                Passed::PlanUnavailable { standing } => plan_problem(*standing).to_string(),
                _ => format!("The model route {} can't answer: {passed}.", considered.route),
            })
        })
        .collect();
    reasons.extend(keyless.iter().map(|route| {
        format!(
            "The model route {} has no key: {} is not set on this server.",
            route.name, route.credential
        )
    }));
    reasons.dedup();
    Ok(Err(reasons.join(" ")))
}

fn plan_problem(standing: Standing) -> &'static str {
    match standing {
        Standing::NotConnected => "Connect your ChatGPT plan on your accounts page, and the helper can answer.",
        Standing::SignInExpired => "Your ChatGPT sign-in ended. Sign in again on your accounts page.",
        Standing::WeekUsed => {
            "Tollgate used as much of your ChatGPT plan as you allow it in a week. You can raise that on your accounts page."
        }
        Standing::Ready => "Your ChatGPT plan is ready.",
    }
}

/// One message of the conversation, as the model reads it.
pub struct Turn {
    pub from_person: bool,
    pub text: String,
}

/// Who asks, about what, and which model answers.
pub struct Asking<'a> {
    pub organization: &'a Organization,
    pub user: &'a User,
    pub talk: &'a str,
    pub route: &'a ModelRoute,
    pub instructions: &'a str,
}

impl Asking<'_> {
    /// The model's next message after `turns`, or why there is none, in words for the
    /// person. What the call may cost is held first, and settled whatever happens.
    pub async fn next(&self, turns: &[Turn]) -> laravel::Result<Result<String, String>> {
        settle_lost(self.organization.id).await?;

        let route = self.route;
        let (path, body) = self.request(turns);
        let sent = serde_json::to_vec(&body)?;
        let call = match gateway::check(route.api(), "POST", &path, None, &sent, &route.model) {
            Ok(call) => call,
            Err(refusal) => return Ok(Err(refusal.to_string())),
        };
        let key = match self.key().await? {
            Ok(key) => key,
            Err(why) => return Ok(Err(why)),
        };

        // A token is at least a byte, so this is more than the call can take.
        let most = Usage {
            input_tokens: u64::try_from(sent.len()).unwrap_or(u64::MAX),
            output_tokens: REPLY_TOKENS,
        };
        let held = route.core().cost_cents(most);
        let month = (!route.on_own_plan()).then(budgets::current_month);
        if let Some(month) = &month
            && !budgets::try_reserve(self.organization.id, month, held).await?
        {
            return Ok(Err(
                "The organization's model budget for this month can't cover another answer.".into(),
            ));
        }
        let logged = create!(HelperCall {
            organization_id: self.organization.id,
            user_id: self.user.id,
            talk: self.talk,
            route: &route.name,
            model: &route.model,
            status: HelperCall::IN_FLIGHT,
            month,
            held_cents: as_i64(held),
            plan_tokens: route.on_own_plan().then(|| as_i64(total(most))),
        })
        .await?;

        let mut upstream = client::base_url(route.upstream())
            .timeout(ANSWER_SECONDS.seconds())
            .header("content-type", "application/json");
        upstream = match route.provider {
            ModelProvider::Anthropic => upstream
                .header("x-api-key", key.as_str())
                .header("anthropic-version", "2023-06-01"),
            ModelProvider::Openai => upstream.token(&key),
            ModelProvider::Google => upstream.header("x-goog-api-key", key.as_str()),
        };
        let Ok(response) = upstream.post(&call.upstream).json(&body).await else {
            // The provider may have billed an answer that was lost on the way.
            settle(&logged, 502, None, route).await?;
            return Ok(Err("The AI could not be reached. Try again in a moment.".into()));
        };
        let status = response.status();
        let usage = if response.successful() {
            usage_of(response.bytes(), streams(route))
        } else {
            Some(Usage::default())
        };
        settle(&logged, i32::from(status.as_u16()), usage, route).await?;

        let refused = route
            .on_own_plan()
            .then(|| chatgpt::refusal(status, response.bytes()))
            .flatten();
        if route.on_own_plan() {
            plans::heard(self.user.id, refused, status.as_u16() == 401).await?;
        }
        if !response.successful() {
            return Ok(Err(match (refused, status.as_u16()) {
                (Some(why), _) => why.to_string(),
                (None, 401 | 403) => format!("The AI's provider did not accept the key in {}.", route.credential),
                (None, 429) => "The AI's provider is over its limit. Try again in a moment.".into(),
                (None, code) => format!("The AI's provider answered with an error ({code}). Try again in a moment."),
            }));
        }
        Ok(said(route, &response).ok_or_else(|| "The AI's answer was cut off. Ask again.".into()))
    }

    /// The call's path and body, in the route's own API. Without a tool in any of them:
    /// a form comes back as text, so every provider's answer is read the same way.
    fn request(&self, turns: &[Turn]) -> (String, Value) {
        let model = &self.route.model;
        let messages = |other: &str| -> Vec<Value> {
            turns
                .iter()
                .map(|turn| json!({ "role": if turn.from_person { "user" } else { other }, "content": turn.text }))
                .collect()
        };
        match self.route.provider {
            ModelProvider::Anthropic => (
                "/v1/messages".into(),
                json!({
                    "model": model,
                    "max_tokens": REPLY_TOKENS,
                    "system": self.instructions,
                    "messages": messages("assistant"),
                }),
            ),
            ModelProvider::Openai => {
                let mut body = json!({
                    "model": model,
                    "instructions": self.instructions,
                    "input": messages("assistant"),
                    "store": false,
                    "stream": true,
                });
                // A call on a person's plan may not name a limit.
                if !self.route.on_own_plan() {
                    body["max_output_tokens"] = json!(REPLY_TOKENS);
                }
                ("/v1/responses".into(), body)
            }
            ModelProvider::Google => {
                let contents: Vec<Value> = turns
                    .iter()
                    .map(|turn| {
                        json!({
                            "role": if turn.from_person { "user" } else { "model" },
                            "parts": [{ "text": turn.text }],
                        })
                    })
                    .collect();
                (
                    format!("/v1beta/models/{model}:generateContent"),
                    json!({
                        "systemInstruction": { "parts": [{ "text": self.instructions }] },
                        "contents": contents,
                        "generationConfig": { "maxOutputTokens": REPLY_TOKENS },
                    }),
                )
            }
        }
    }

    async fn key(&self) -> laravel::Result<Result<String, String>> {
        if !self.route.on_own_plan() {
            return Ok(self
                .route
                .api_key()
                .ok_or_else(|| format!("{} is not set on this server.", self.route.credential)));
        }
        Ok(plans::access_token(self.user.id).await?.map_err(|none| match none {
            NoToken::NotConnected => plan_problem(Standing::NotConnected).to_string(),
            NoToken::SignInAgain => plan_problem(Standing::SignInExpired).to_string(),
            NoToken::NotNow => none.to_string(),
        }))
    }
}

fn streams(route: &ModelRoute) -> bool {
    route.provider == ModelProvider::Openai
}

/// The text of a finished answer, or `None` if it isn't whole.
fn said(route: &ModelRoute, response: &Response) -> Option<String> {
    if streams(route) {
        return said_in_stream(&String::from_utf8_lossy(response.bytes()));
    }
    let body: Value = serde_json::from_slice(response.bytes()).ok()?;
    let texts = |parts: &Value| -> String {
        parts
            .as_array()
            .into_iter()
            .flatten()
            // Google marks what the model thought before it answered.
            .filter(|part| part["thought"] != true)
            .filter_map(|part| part["text"].as_str())
            .collect()
    };
    let (text, ended) = match route.provider {
        ModelProvider::Anthropic => (texts(&body["content"]), &body["stop_reason"]),
        _ => {
            let answer = &body["candidates"][0];
            (texts(&answer["content"]["parts"]), &answer["finishReason"])
        }
    };
    let cut_off = matches!(ended.as_str(), Some("max_tokens" | "MAX_TOKENS"));
    (!cut_off).then_some(text)
}

/// The text of an OpenAI stream that reached its `response.completed`.
fn said_in_stream(stream: &str) -> Option<String> {
    let mut text = String::new();
    for data in stream.lines().filter_map(|line| line.strip_prefix("data:")) {
        let Ok(event) = serde_json::from_str::<Value>(data.trim()) else {
            continue;
        };
        match event["type"].as_str() {
            Some("response.output_text.delta") => text.push_str(event["delta"].as_str().unwrap_or_default()),
            Some("response.completed") => return Some(text),
            _ => {}
        }
    }
    None
}

/// Ends a call once: records what it used, and turns what was held into what it cost.
/// Use that isn't known costs all of it.
async fn settle(call: &HelperCall, status: i32, usage: Option<Usage>, route: &ModelRoute) -> laravel::Result<()> {
    let cost = usage.map(|usage| route.core().cost_cents(usage));
    end(call, status, usage, cost).await
}

async fn end(call: &HelperCall, status: i32, usage: Option<Usage>, cost: Option<u64>) -> laravel::Result<()> {
    let held = u64::try_from(call.held_cents).unwrap_or_default();
    let charged = routing::settlement(held, cost);
    let ended = update!(
        HelperCall::query().filter(HelperCall::id.eq(call.id) & HelperCall::status.eq(HelperCall::IN_FLIGHT)) {
            status,
            input_tokens: usage.map(|usage| as_i64(usage.input_tokens)),
            output_tokens: usage.map(|usage| as_i64(usage.output_tokens)),
            cost_cents: call.month.as_ref().map(|_| as_i64(charged)),
            plan_tokens: call.plan_tokens.map(|held| usage.map_or(held, |usage| as_i64(total(usage)))),
        }
    )
    .await?;
    if ended > 0
        && let Some(month) = &call.month
    {
        budgets::charge(call.organization_id, month, held, charged).await?;
    }
    Ok(())
}

/// Ends the organization's calls that a stopped server left under way, at all they held.
async fn settle_lost(organization_id: u64) -> laravel::Result<()> {
    let lost = HelperCall::query()
        .filter(
            HelperCall::organization_id.eq(organization_id)
                & HelperCall::status.eq(HelperCall::IN_FLIGHT)
                & HelperCall::created_at.lt(laravel::now() - LOST_AFTER_MINUTES.minutes()),
        )
        .get()
        .await?;
    for call in lost {
        end(&call, 504, None, None).await?;
    }
    Ok(())
}

fn total(usage: Usage) -> u64 {
    usage.input_tokens.saturating_add(usage.output_tokens)
}

fn as_i64(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::said_in_stream;

    #[test]
    fn a_stream_that_stops_early_is_no_answer() {
        let started = "data: {\"type\":\"response.output_text.delta\",\"delta\":\"Add a\"}\n\n";
        assert_eq!(said_in_stream(started), None);
        let failed = format!("{started}data: {{\"type\":\"response.incomplete\"}}\n\n");
        assert_eq!(said_in_stream(&failed), None);
        let whole = format!(
            "{started}data: {{\"type\":\"response.output_text.delta\",\"delta\":\" project.\"}}\n\ndata: {{\"type\":\"response.completed\"}}\n\n"
        );
        assert_eq!(said_in_stream(&whole).as_deref(), Some("Add a project."));
    }
}
