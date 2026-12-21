use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{AgentRun, Organization};

/// An organization's model spend for one calendar month (UTC). Runs reserve from it
/// when they start and settle when their agent finishes; the reservation is one
/// conditional `UPDATE`, so concurrent runs can never reserve past the limit together.
#[model]
pub struct Budget {
    pub id: u64,
    pub organization_id: u64,
    /// `YYYY-MM`.
    pub month: String,
    /// `None` when the organization sets no monthly limit; spend is still recorded.
    pub limit_cents: Option<i64>,
    #[default]
    pub reserved_cents: i64,
    #[default]
    pub spent_cents: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

/// One request an agent or reviewer sent through the model gateway, forwarded or refused.
#[model]
pub struct GatewayRequest {
    pub id: u64,
    pub agent_run_id: u64,
    /// The reviewer that sent it, if not the run's agent.
    pub reviewer_run_id: Option<u64>,
    pub method: String,
    pub path: String,
    pub model: Option<String>,
    pub status: i32,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    /// `None` until the response's usage is read, and for ever if it can't be.
    pub cost_cents: Option<i64>,
    /// Why the gateway refused to forward it, if it did.
    pub refused: Option<String>,
    /// Whose own plan paid for it, if not the organization.
    pub plan_user_id: Option<u64>,
    /// The tokens counted against that plan, once the request ends.
    pub plan_tokens: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub agent_run: BelongsTo<AgentRun>,
}

impl GatewayRequest {
    /// The status of a request forwarded and not yet answered.
    pub const IN_FLIGHT: i32 = 0;
}
