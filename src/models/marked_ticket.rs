use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::organization::access;
use crate::models::{AgentRun, Project, Provider, Role, User};

/// A project whose marked tickets start by themselves. Someone who may start runs switched
/// it on in their own name, so they asked for every run it starts: their budget pays and,
/// where the rules say so, someone else approves. The rules decide whether it may start
/// anything at all.
#[model]
pub struct TicketWatch {
    pub id: u64,
    pub project_id: u64,
    pub started_by_id: u64,
    /// The tracker whose tickets are read.
    pub provider: Provider,
    /// Where in it: `owner/repo` on GitHub and GitLab, a project's or team's key on Jira
    /// and Linear.
    pub place: String,
    pub agent: String,
    pub checked_at: Option<Timestamp>,
    /// Why the last check started nothing it could have, if something was wrong.
    pub problem: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub project: BelongsTo<Project>,
    #[belongs_to]
    pub started_by: BelongsTo<User>,
}

pub struct TicketWatchPolicy;

#[policy]
impl TicketWatchPolicy {
    /// Anyone who may start runs in the project may stop it from starting them.
    pub async fn stop(user: &User, watch: &TicketWatch) -> laravel::Result<Access> {
        let project = Project::find_or_fail(watch.project_id).await?;
        access(user, project.organization_id, Role::starts_runs).await
    }
}

/// A marked ticket Tollgate found. Each one starts at most once by itself.
#[model]
pub struct MarkedTicket {
    pub id: u64,
    pub project_id: u64,
    pub provider: Provider,
    pub reference: String,
    pub url: String,
    pub title: String,
    pub state: MarkedTicketState,
    /// Why it hasn't started, if it hasn't.
    pub reason: Option<String>,
    pub agent_run_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub project: BelongsTo<Project>,
    #[belongs_to]
    pub agent_run: BelongsTo<Option<AgentRun>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum MarkedTicketState {
    /// It starts once there is room, or once what stopped it is put right.
    Waiting,
    /// It needs a person: it doesn't start by itself as it is.
    Held,
    /// Its run started.
    Started,
}
