use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::AgentRun;
use crate::support::artifacts::StoredTopic;

/// One AI reviewer's pass over a run's verified change. It holds its own gateway token
/// and budget while it runs, and keeps what it answered: the trust core reads that
/// answer again whenever the run's approvals are counted.
#[model]
pub struct ReviewerRun {
    pub id: u64,
    pub agent_run_id: u64,
    /// The reviewer's name in the rules.
    pub name: String,
    /// The agent that reviewed.
    pub agent: String,
    /// The patched tree it was given, which must be the verified patch's.
    pub tree: String,
    pub route: Option<String>,
    pub budget_month: Option<String>,
    #[default]
    pub budget_reserved_cents: i64,
    #[default]
    pub budget_spent_cents: i64,
    /// The most tokens it may use, when the requester's own plan pays for its calls.
    pub plan_token_limit: Option<i64>,
    /// The SHA-256 of the token it uses at the model gateway, while it runs.
    #[serde(skip)]
    pub gateway_token_hash: Option<String>,
    pub settled_at: Option<Timestamp>,
    /// Where it ran and how it ended, as for the run's agent.
    pub sandbox: Option<String>,
    pub exit: Option<String>,
    pub duration_ms: Option<i64>,
    /// The security lists a check was asked to go through, every word of them.
    #[serde(skip)]
    pub asked: Option<Json<Vec<StoredTopic>>>,
    /// Its answer, with its gateway token removed.
    pub answer: Option<String>,
    /// Why it didn't finish, if it didn't.
    pub failure: Option<String>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub agent_run: BelongsTo<AgentRun>,
}
