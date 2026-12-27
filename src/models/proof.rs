use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::AgentRun;
use crate::support::artifacts::StoredProof;

/// A try at showing the bug a run fixes, on the code before its change and with it. A run may
/// have several, and each stays: whoever tries until one pleases them can't hide the others.
#[model]
pub struct Proof {
    pub id: u64,
    pub agent_run_id: u64,
    /// The agent that wrote the steps.
    pub agent: String,
    /// The steps and what came out of them. The trust core reads here what they say.
    pub proof: Option<Json<StoredProof>>,
    /// Why there are no steps, if there are none.
    pub why_not: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub agent_run: BelongsTo<AgentRun>,
}
