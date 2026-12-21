use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::rules::DataClass;

use crate::models::{AgentRun, Organization};

/// A machine that runs agents and checks for one organization. It authenticates with a
/// token whose hash is all Tollgate keeps, and sees only code up to `max_data_class`.
#[model]
pub struct Worker {
    pub id: u64,
    pub organization_id: u64,
    pub name: String,
    pub location: WorkerLocation,
    pub max_data_class: String,
    #[serde(skip)]
    pub token_hash: String,
    /// The sandbox it said it runs, when it last asked for a job.
    pub sandbox: Option<String>,
    pub last_seen_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

impl Worker {
    /// Whether the worker may see code of `class`. An unreadable limit admits nothing
    /// above public, as for model routes.
    pub fn may_see(&self, class: DataClass) -> bool {
        class.within(Some(
            DataClass::parse(&self.max_data_class).unwrap_or(DataClass::Public),
        ))
    }
}

/// Where a worker runs. Recorded with every job it takes, so a run's journal says where
/// its code went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum WorkerLocation {
    /// On the control plane's own machine.
    Local,
    /// On a machine in the organization's own network.
    Private,
    /// On a machine the organization runs at a cloud provider.
    Cloud,
}

impl WorkerLocation {
    pub fn parse(name: &str) -> Option<WorkerLocation> {
        match name {
            "local" => Some(WorkerLocation::Local),
            "private" => Some(WorkerLocation::Private),
            "cloud" => Some(WorkerLocation::Cloud),
            _ => None,
        }
    }
}

/// One piece of a run that a worker does: running the agent, the checks or the reviewers.
#[model]
pub struct WorkerJob {
    pub id: u64,
    pub agent_run_id: u64,
    pub organization_id: u64,
    pub kind: JobKind,
    pub status: JobStatus,
    pub worker_id: Option<u64>,
    /// The sandbox the worker said it runs when it took the job.
    pub sandbox: Option<String>,
    pub claimed_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    /// What the worker sent back, without the changes themselves.
    pub result: Option<Json<serde_json::Value>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub agent_run: BelongsTo<AgentRun>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    Agent,
    Checks,
    Review,
    /// The agent again, but run by the person who started the run, on their own computer.
    /// No worker is ever given it.
    Person,
}

impl JobKind {
    pub fn as_str(self) -> &'static str {
        match self {
            JobKind::Agent => "agent",
            JobKind::Checks => "checks",
            JobKind::Review => "review",
            JobKind::Person => "person",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    /// Waiting for a worker.
    Queued,
    /// A worker took it and hasn't answered yet.
    Claimed,
    /// The worker answered.
    Done,
    /// No answer came in time, so the run stopped.
    Expired,
}
