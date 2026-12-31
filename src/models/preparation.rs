use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{CodeHost, User};

/// A person's own Claude Code at work on how the changes of a project they want to add are
/// checked. It is gone once there is a suggestion for them to read.
#[model]
pub struct Preparation {
    pub id: u64,
    pub organization_id: u64,
    pub asked_by_id: u64,
    /// What the project will be called.
    pub name: String,
    /// The branch it starts reading at.
    pub branch: String,
    /// Where the code is: in a folder here, or on a code host and read through an account there.
    pub folder: Option<String>,
    pub code_host: Option<CodeHost>,
    pub host_repo: Option<String>,
    pub integration_id: Option<u64>,
    /// What there is of it so far.
    pub project_suggestion_id: Option<u64>,
    /// Which answer of Claude Code it is at, from 1.
    pub attempt: i32,
    /// When Tollgate's program for it began.
    pub began_at: Option<Timestamp>,
    pub asked_to_stop_at: Option<Timestamp>,
    pub ended_at: Option<Timestamp>,
    /// Why there is nothing to read, if it ended without that.
    pub problem: Option<String>,
    /// What Claude Code said last, if that says more.
    pub said: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub asked_by: BelongsTo<User>,
}
