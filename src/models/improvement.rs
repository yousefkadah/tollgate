use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::improvement::Kind;

use crate::models::organization::access_in;
use crate::models::{Project, Provider, Role, User};

/// An improvement Tollgate proposes from a production signal: a regression test for an
/// error that was resolved, an alert for an incident people noticed first, or a runbook.
/// Its task is what the agent will read, written by the trust core; it is never edited,
/// and a person starts or dismisses it once.
#[model]
pub struct Improvement {
    pub id: u64,
    pub project_id: u64,
    pub kind: ImprovementKind,
    /// The service the signal came from.
    pub provider: Provider,
    /// The signal's ID there, which is proposed once per project.
    pub external_id: String,
    /// What the project heard from there, such as a PagerDuty service. A follow-up asks there.
    pub place: Option<String>,
    /// Its reference there, such as `API-3F`.
    pub reference: String,
    pub url: String,
    pub title: String,
    /// The task, exactly as the agent will receive it.
    pub task: String,
    /// Hidden text removed from the signal, described for the person reading it.
    pub hidden: Json<Vec<String>>,
    /// The trust core's digest of the task and its hidden parts.
    pub digest: String,
    pub state: ImprovementState,
    pub agent_run_id: Option<u64>,
    /// Who started or dismissed it.
    pub decided_by_id: Option<u64>,
    pub decided_at: Option<Timestamp>,
    /// Whether the signal came back, asked once two weeks after the change merged.
    pub outcome: Option<ImprovementOutcome>,
    pub followed_up_at: Option<Timestamp>,
    /// When the source saw it again: the error's last event, the later incident's
    /// opening, or the monitor's last firing.
    pub came_back_at: Option<Timestamp>,
    /// For a runbook from an incident: minutes the original took to resolve.
    pub resolve_minutes_before: Option<i64>,
    /// And minutes the first incident like it after the merge took.
    pub resolve_minutes_after: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub project: BelongsTo<Project>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ImprovementKind {
    Test,
    Alert,
    Doc,
}

impl ImprovementKind {
    pub const ALL: [ImprovementKind; 3] = [ImprovementKind::Test, ImprovementKind::Alert, ImprovementKind::Doc];

    pub fn core(self) -> Kind {
        match self {
            ImprovementKind::Test => Kind::Test,
            ImprovementKind::Alert => Kind::Alert,
            ImprovementKind::Doc => Kind::Doc,
        }
    }

    pub fn from_core(kind: Kind) -> ImprovementKind {
        match kind {
            Kind::Test => ImprovementKind::Test,
            Kind::Alert => ImprovementKind::Alert,
            Kind::Doc => ImprovementKind::Doc,
        }
    }
}

/// What became of a proposal's signal after its change merged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ImprovementOutcome {
    /// The source saw it again after the merge.
    CameBack,
    /// It wasn't seen again by the time it was followed up.
    StayedAway,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ImprovementState {
    Proposed,
    Started,
    Dismissed,
}

pub struct ImprovementPolicy;

#[policy]
impl ImprovementPolicy {
    /// Anyone in the project's organization may read a proposal.
    pub async fn view(user: &User, improvement: &Improvement) -> laravel::Result<Access> {
        let project = Project::find_or_fail(improvement.project_id).await?;
        access_in(user, &project, |_| true).await
    }

    /// Starting or dismissing one is for people who start runs.
    pub async fn decide(user: &User, improvement: &Improvement) -> laravel::Result<Access> {
        let project = Project::find_or_fail(improvement.project_id).await?;
        access_in(user, &project, Role::starts_runs).await
    }
}
