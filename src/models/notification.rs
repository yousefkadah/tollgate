use laravel::auth::{Access, policy};
use laravel::crypt::Encrypted;
use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::organization::access;
use crate::models::{Organization, Role, User};

/// Something people may need to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Enum)]
pub enum NotificationEvent {
    /// A change waits for someone who may approve it.
    #[serde(rename = "run.awaiting_approval")]
    RunAwaitingApproval,
    /// A run waits for its person: to read its team's plan, or to open their own Claude Code
    /// for one Tollgate prepared by itself.
    #[serde(rename = "run.waiting_for_person")]
    RunWaitingForPerson,
    /// A rule version waits for a second admin.
    #[serde(rename = "rule_version.awaiting_approval")]
    RuleVersionAwaitingApproval,
    /// A proposal waits for someone to start or dismiss it.
    #[serde(rename = "proposal.waiting")]
    ProposalWaiting,
    /// A run failed.
    #[serde(rename = "run.failed")]
    RunFailed,
    /// A run broke a scope rule, or delivery found its change altered.
    #[serde(rename = "run.blocked")]
    RunBlocked,
    /// A limit of a person's own Claude plan is reached.
    #[serde(rename = "plan.limit_reached")]
    PlanLimitReached,
    /// That limit has reset.
    #[serde(rename = "plan.limit_reset")]
    PlanLimitReset,
}

impl NotificationEvent {
    pub const ALL: [NotificationEvent; 8] = [
        NotificationEvent::RunAwaitingApproval,
        NotificationEvent::RunWaitingForPerson,
        NotificationEvent::RuleVersionAwaitingApproval,
        NotificationEvent::ProposalWaiting,
        NotificationEvent::RunFailed,
        NotificationEvent::RunBlocked,
        NotificationEvent::PlanLimitReached,
        NotificationEvent::PlanLimitReset,
    ];

    /// Those of `chosen` that a shared channel may hear about, once each and in their usual
    /// order.
    pub fn shared(chosen: &[NotificationEvent]) -> Vec<NotificationEvent> {
        NotificationEvent::ALL
            .into_iter()
            .filter(|event| !event.is_private() && chosen.contains(event))
            .collect()
    }

    /// Whether it is about a person's own plan, which nobody else hears about.
    pub fn is_private(self) -> bool {
        matches!(
            self,
            NotificationEvent::PlanLimitReached | NotificationEvent::PlanLimitReset
        )
    }

    /// The name webhooks and the console use, such as `run.awaiting_approval`.
    pub fn name(self) -> &'static str {
        match self {
            NotificationEvent::RunAwaitingApproval => "run.awaiting_approval",
            NotificationEvent::RunWaitingForPerson => "run.waiting_for_person",
            NotificationEvent::RuleVersionAwaitingApproval => "rule_version.awaiting_approval",
            NotificationEvent::ProposalWaiting => "proposal.waiting",
            NotificationEvent::RunFailed => "run.failed",
            NotificationEvent::RunBlocked => "run.blocked",
            NotificationEvent::PlanLimitReached => "plan.limit_reached",
            NotificationEvent::PlanLimitReset => "plan.limit_reset",
        }
    }
}

/// The events a person hears about on each of their channels.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choices {
    #[serde(default)]
    pub email: Vec<NotificationEvent>,
    #[serde(default)]
    pub slack: Vec<NotificationEvent>,
    #[serde(default)]
    pub teams: Vec<NotificationEvent>,
}

impl Choices {
    /// What someone who never chose hears: every event, by email.
    pub fn standard() -> Self {
        Choices {
            email: NotificationEvent::ALL.to_vec(),
            ..Choices::default()
        }
    }
}

/// One person's choices, with their own Slack and Teams incoming webhooks. The
/// addresses are secrets: encrypted at rest, never sent to a browser.
#[model]
pub struct NotificationSetting {
    pub id: u64,
    pub user_id: u64,
    pub choices: Json<Choices>,
    #[serde(skip)]
    pub slack_webhook: Option<Encrypted<String>>,
    /// What that channel is called, where they chose it at Slack.
    pub slack_channel: Option<String>,
    #[serde(skip)]
    pub teams_webhook: Option<Encrypted<String>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    Slack,
    Teams,
    /// A signed HTTPS request to another system.
    Webhook,
}

/// A Slack or Teams channel, or another system, that hears about an organization's or one
/// team's events. Its address and signing secret are encrypted at rest and never shown
/// again once saved; `hint` names it without them.
#[model]
pub struct NotificationChannel {
    pub id: u64,
    pub organization_id: u64,
    pub kind: ChannelKind,
    pub name: String,
    /// Only this team's projects and rule sets, or the whole organization when empty.
    pub team: Option<String>,
    #[serde(skip)]
    pub url: Encrypted<String>,
    #[serde(skip)]
    pub secret: Option<Encrypted<String>>,
    pub hint: String,
    pub events: Json<Vec<NotificationEvent>>,
    pub created_by_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl NotificationChannel {
    /// Whether the channel hears about `event` for something in `team`.
    pub fn hears(&self, event: NotificationEvent, team: Option<&str>) -> bool {
        self.events.contains(&event) && self.team.as_deref().is_none_or(|own| Some(own) == team)
    }
}

pub struct NotificationChannelPolicy;

#[policy]
impl NotificationChannelPolicy {
    /// Shared channels hold secrets, so they are managed like integrations.
    pub async fn manage(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::manages_integrations).await
    }

    pub async fn destroy(user: &User, channel: &NotificationChannel) -> laravel::Result<Access> {
        access(user, channel.organization_id, Role::manages_integrations).await
    }
}
