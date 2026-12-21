use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::gateway::Api;
use tollgate_core::plan;
use tollgate_core::routing::{Payer, Route};
use tollgate_core::rules::DataClass;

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
        }
    }

    /// The provider key, read from where `credential` points, when the gateway needs it.
    pub fn api_key(&self) -> Option<String> {
        let name = self.credential.strip_prefix("env:")?;
        std::env::var(name).ok().filter(|key| !key.is_empty())
    }

    /// Whether `credential` is a reference Tollgate can read: `env:` and a variable name.
    pub fn valid_credential(credential: &str) -> bool {
        credential.strip_prefix("env:").is_some_and(|name| {
            name.bytes().next().is_some_and(|b| b.is_ascii_uppercase() || b == b'_')
                && name
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
        })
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
}
