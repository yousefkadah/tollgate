use laravel::model::model;
use laravel::time::Timestamp;
use serde_json::Value;

/// One message between a person and the setup helper. Nobody else sees it.
#[model]
pub struct HelperMessage {
    pub id: u64,
    pub organization_id: u64,
    pub user_id: u64,
    /// The conversation it belongs to.
    pub talk: String,
    pub from_person: bool,
    /// Whether the person's own Claude Code handed it in, rather than the chat's model.
    #[default]
    pub by_claude_code: bool,
    pub text: String,
    /// The form the model asked to fill in, as it wrote it, for it to read again.
    pub suggestion: Option<Value>,
    /// The form as the person sees it, filled in.
    pub draft: Option<Value>,
    /// Why Tollgate held a suggestion back.
    pub refused: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// One call the setup helper made to a model, and what it cost. Kept when the
/// conversation is started over.
#[model]
pub struct HelperCall {
    pub id: u64,
    pub organization_id: u64,
    pub user_id: u64,
    pub talk: String,
    pub route: String,
    pub model: String,
    pub status: i32,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    /// The month whose budget it is paid from; `None` when the person's own plan pays.
    pub month: Option<String>,
    /// What was held of that budget while it was under way.
    #[default]
    pub held_cents: i64,
    pub cost_cents: Option<i64>,
    /// The tokens counted against the person's own plan, when that pays.
    pub plan_tokens: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl HelperCall {
    /// The status of a call not answered yet.
    pub const IN_FLIGHT: i32 = 0;
}
