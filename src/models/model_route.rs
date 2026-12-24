use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::gateway::Api;
use tollgate_core::model_key::{KeyHosts, Refusal};
use tollgate_core::plan;
use tollgate_core::routing::{Payer, Route};
use tollgate_core::rules::DataClass;

use crate::actions::model_routes::{self, RouteValues};
use crate::config::tollgate::Tollgate;
use crate::models::organization::access;
use crate::models::{Organization, Role, User};

/// One way for an organization's agents to reach one model. The API key is never
/// stored: `credential` names where the gateway reads it, such as
/// `env:ANTHROPIC_API_KEY`, or says that whoever starts the run pays with their own plan
/// ([`ModelRoute::OWN_PLAN`]).
#[model]
pub struct ModelRoute {
    pub id: u64,
    pub organization_id: u64,
    pub name: String,
    pub provider: ModelProvider,
    pub model: String,
    pub base_url: String,
    /// Micro-dollars per million input tokens.
    pub input_price: i64,
    /// Micro-dollars per million output tokens.
    pub output_price: i64,
    pub max_data_class: String,
    pub credential: String,
    /// The most tokens one run may use, on a route people's own plans pay for.
    pub run_token_limit: Option<i64>,
    /// Whether it carries calls. One that never got its second approval doesn't.
    #[default]
    pub in_force: bool,
    /// What someone asked to change about it, until a second person agrees.
    pub asked: Option<Json<RouteValues>>,
    pub asked_by_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

impl ModelRoute {
    /// The credential of a route paid by the ChatGPT plan of whoever starts the run.
    pub const OWN_PLAN: &str = "plan:chatgpt";

    /// Whether whoever starts the run pays, with their own plan.
    pub fn on_own_plan(&self) -> bool {
        self.credential == ModelRoute::OWN_PLAN
    }

    /// The API the trust core checks this route's calls against.
    pub fn api(&self) -> Api {
        if self.on_own_plan() {
            Api::ChatgptPlan
        } else {
            self.provider.api()
        }
    }

    /// Where the gateway sends this route's calls. People's sign-ins only ever go to
    /// OpenAI, whatever address the route was saved with.
    pub fn upstream(&self) -> &str {
        if self.on_own_plan() {
            plan::UPSTREAM
        } else {
            self.base_url.trim_end_matches('/')
        }
    }

    /// The most tokens one run may use on people's own plans. A plan route without a
    /// readable limit lets nothing through.
    pub fn plan_token_limit(&self) -> Option<u64> {
        self.on_own_plan().then(|| {
            self.run_token_limit
                .and_then(|limit| u64::try_from(limit).ok())
                .unwrap_or(0)
        })
    }

    /// The route as the trust core sees it.
    pub fn core(&self) -> Route {
        Route {
            name: self.name.clone(),
            provider: self.provider.as_str().into(),
            model: self.model.clone(),
            input_price: u64::try_from(self.input_price).unwrap_or(u64::MAX),
            output_price: u64::try_from(self.output_price).unwrap_or(u64::MAX),
            // An unreadable class admits nothing above public.
            max_data_class: DataClass::parse(&self.max_data_class).unwrap_or(DataClass::Public),
            payer: if self.on_own_plan() {
                Payer::Requester
            } else {
                Payer::Organization
            },
            key_refused: self.key_refused(),
        }
    }

    /// Why this route's calls may not carry the key it names, if they may not.
    pub fn key_refused(&self) -> Option<Refusal> {
        (!self.on_own_plan()).then(|| self.variable().err()).flatten()
    }

    /// The provider key, read from where `credential` points, when the gateway needs it.
    /// Asked for every call, so a route saved before the server's settings changed, or
    /// changed in the database, gets no key they don't allow.
    pub fn api_key(&self) -> Result<String, NoKey> {
        let name = self.variable().map_err(NoKey::Refused)?;
        key_in(name).ok_or_else(|| NoKey::NotSet(name.into()))
    }

    fn variable(&self) -> Result<&str, Refusal> {
        model_keys().variable(&self.credential, self.upstream())
    }
}

/// Which keys model routes may use on this server, and where each may go.
pub fn model_keys() -> KeyHosts {
    laravel::config().section::<Tollgate>().model_keys()
}

/// The key the variable `name` holds, if it holds one.
pub fn key_in(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|key| !key.is_empty())
}

/// Why a route has no key to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoKey {
    /// Its calls may not carry the key it names.
    Refused(Refusal),
    /// The variable it names is empty or missing.
    NotSet(String),
}

/// In words that fit inside a sentence.
impl std::fmt::Display for NoKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoKey::Refused(refusal) => f.write_str(&refusal.reason()),
            NoKey::NotSet(name) => write!(f, "{name} is not set on this server"),
        }
    }
}

/// Which API a route speaks. The gateway forwards only that API's model endpoints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ModelProvider {
    Anthropic,
    Openai,
    Google,
}

impl ModelProvider {
    pub fn as_str(self) -> &'static str {
        self.api().as_str()
    }

    /// The API the trust core checks this route's calls against.
    pub fn api(self) -> Api {
        match self {
            ModelProvider::Anthropic => Api::Anthropic,
            ModelProvider::Openai => Api::Openai,
            ModelProvider::Google => Api::Google,
        }
    }
}

/// How one route fared when a run was routed, as the run page shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RouteConsidered {
    pub route: String,
    pub estimate_cents: u64,
    /// Why it was passed over; `None` for the chosen route.
    pub passed: Option<String>,
    /// Whether the requester's own plan would pay.
    #[serde(default)]
    pub own_plan: bool,
}

pub struct ModelRoutePolicy;

#[policy]
impl ModelRoutePolicy {
    /// Routes and budgets are managed by whoever manages integrations.
    pub async fn manage(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::manages_integrations).await
    }

    /// Whoever approves rules reads where code goes, since they are the second person for it.
    pub async fn view(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::approves_rules).await
    }

    /// Whoever could agree may say no, and so may whoever asked.
    pub async fn decline(user: &User, route: &ModelRoute) -> laravel::Result<Access> {
        access(user, route.organization_id, Role::approves_rules).await
    }

    pub async fn approve(user: &User, route: &ModelRoute) -> laravel::Result<Access> {
        let allowed = access(user, route.organization_id, Role::approves_rules).await?;
        if !allowed.allowed() || route.asked.is_none() {
            return Ok(allowed);
        }
        Ok(match model_routes::may_approve(route, user).await? {
            Ok(()) => Access::allow(),
            Err(refusal) => Access::deny(refusal.to_string()),
        })
    }
}
