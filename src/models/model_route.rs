use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::routing::Route;
use tollgate_core::rules::DataClass;

use crate::models::organization::access;
use crate::models::{Organization, Role, User};

/// One way for an organization's agents to reach one model. The API key is never
/// stored: `credential` names where the gateway reads it, such as
/// `env:ANTHROPIC_API_KEY`.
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
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

impl ModelRoute {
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
}

impl ModelProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            ModelProvider::Anthropic => "anthropic",
            ModelProvider::Openai => "openai",
        }
    }

    /// The paths an agent may call, relative to the route's base URL.
    pub fn allows_path(self, path: &str) -> bool {
        match self {
            ModelProvider::Anthropic => matches!(path, "/v1/messages" | "/v1/messages/count_tokens"),
            ModelProvider::Openai => matches!(path, "/v1/chat/completions" | "/v1/responses"),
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
}

pub struct ModelRoutePolicy;

#[policy]
impl ModelRoutePolicy {
    /// Routes and budgets are managed by whoever manages integrations.
    pub async fn manage(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::manages_integrations).await
    }
}
