use laravel::auth::{Access, policy};
use laravel::crypt::Encrypted;
use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::organization::access;
use crate::models::{Organization, Role, User};

/// Where an organization's record goes: a SIEM's HTTPS event collector or an
/// S3-compatible bucket. Its credentials are encrypted at rest and never shown again.
/// Delivery follows two cursors, one over the organization's run journals and one over
/// its own journal, so a destination added later gets the whole record.
#[model]
pub struct ExportDestination {
    pub id: u64,
    pub organization_id: u64,
    pub kind: ExportKind,
    pub name: String,
    /// The collector's URL, or the bucket's S3 endpoint.
    pub endpoint: String,
    pub settings: Json<ExportSettings>,
    /// The collector's token or API key, or the bucket's secret access key.
    #[serde(skip)]
    pub credential: Option<Encrypted<String>>,
    /// What each HTTPS delivery is signed with, as webhooks are.
    #[serde(skip)]
    pub secret: Option<Encrypted<String>>,
    /// The last run event delivered, by ID.
    pub run_event_cursor: i64,
    /// The last organization event delivered, by ID.
    pub organization_event_cursor: i64,
    /// Records delivered so far.
    pub exported: i64,
    /// Failed deliveries in a row.
    pub failures: i64,
    /// Why the last delivery failed: a status or that the destination couldn't be
    /// reached, never what it answered.
    pub last_error: Option<String>,
    pub last_attempt_at: Option<Timestamp>,
    pub last_success_at: Option<Timestamp>,
    /// When a failed delivery is tried again; none when it is up to date.
    pub next_attempt_at: Option<Timestamp>,
    /// While one export holds it, so two never deliver at once.
    pub claimed_until: Option<Timestamp>,
    pub created_by_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ExportKind {
    /// Splunk's HTTP Event Collector.
    Splunk,
    /// Datadog's log intake.
    Datadog,
    /// Elasticsearch's bulk API.
    Elastic,
    /// Any endpoint that takes signed JSON.
    Webhook,
    /// An S3-compatible bucket.
    S3,
}

impl ExportKind {
    pub fn label(self) -> &'static str {
        match self {
            ExportKind::Splunk => "Splunk",
            ExportKind::Datadog => "Datadog",
            ExportKind::Elastic => "Elastic",
            ExportKind::Webhook => "Webhook",
            ExportKind::S3 => "S3-compatible bucket",
        }
    }
}

/// What a destination needs beyond its endpoint, none of it secret.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportSettings {
    /// The Elasticsearch index records are written to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<String>,
    /// Ends in `/` when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access_key_id: Option<String>,
    /// How objects are locked for the organization's retention period, where they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_lock: Option<ObjectLock>,
}

/// S3 Object Lock's two modes. Compliance can't be shortened by anyone, governance by
/// those the bucket's owner allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObjectLock {
    Governance,
    Compliance,
}

impl ObjectLock {
    /// The mode as S3 names it.
    pub fn mode(self) -> &'static str {
        match self {
            ObjectLock::Governance => "GOVERNANCE",
            ObjectLock::Compliance => "COMPLIANCE",
        }
    }
}

pub struct ExportDestinationPolicy;

#[policy]
impl ExportDestinationPolicy {
    /// Destinations hold credentials, so they are managed like integrations.
    pub async fn manage(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::manages_integrations).await
    }

    pub async fn update(user: &User, destination: &ExportDestination) -> laravel::Result<Access> {
        access(user, destination.organization_id, Role::manages_integrations).await
    }

    pub async fn destroy(user: &User, destination: &ExportDestination) -> laravel::Result<Access> {
        access(user, destination.organization_id, Role::manages_integrations).await
    }
}
