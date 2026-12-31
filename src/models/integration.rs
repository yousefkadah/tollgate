use laravel::auth::{Access, policy};
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::organization::access;
use crate::models::{Organization, Role, User};

/// A connection to a code host, a ticket system or an error tracker. Its token is encrypted at rest and is
/// never sent to a browser or an API client.
#[model]
pub struct Integration {
    pub id: u64,
    pub organization_id: u64,
    pub provider: Provider,
    pub settings: serde_json::Value,
    #[serde(skip)]
    pub token: Option<Encrypted<String>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

pub struct IntegrationPolicy;

#[policy]
impl IntegrationPolicy {
    pub async fn manage(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::manages_integrations).await
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Github,
    Gitlab,
    Jira,
    Linear,
    /// The tasks in a system the organization built itself, such as its own CRM.
    OwnSystem,
    AzureDevops,
    Bitbucket,
    /// Errors seen in production, read to propose improvements.
    Sentry,
    /// Incidents, read to propose alerts and runbooks.
    Pagerduty,
    /// Monitors, read to propose runbooks.
    Datadog,
}
