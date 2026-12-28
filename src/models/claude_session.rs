use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{AgentRun, User};

/// A person's own Claude Code at work on a run with nobody beside it, started from the run's
/// page. Each time they start it is another one.
#[model]
pub struct ClaudeSession {
    pub id: u64,
    /// The run as its person started it: the whole one, if a team shares it.
    pub agent_run_id: u64,
    pub started_by_id: u64,
    /// What they add to the task.
    pub note: Option<String>,
    /// Whether it starts from the source, without what is in the folder already.
    #[default]
    pub afresh: bool,
    /// When Tollgate's program for it had the run to itself.
    pub began_at: Option<Timestamp>,
    pub asked_to_stop_at: Option<Timestamp>,
    pub ended_at: Option<Timestamp>,
    /// Why it ended before its work was done, if it did.
    pub stopped: Option<SessionEnd>,
    /// The part of a team that is about.
    pub agent_title: Option<String>,
    /// More about it, such as what the rules refuse.
    pub detail: Option<String>,
    /// What Claude Code said last.
    pub said: Option<String>,
    /// The files it had changed by then, as it told itself.
    pub changed: Option<Json<Vec<String>>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub agent_run: BelongsTo<AgentRun>,

    #[belongs_to]
    pub started_by: BelongsTo<User>,
}

/// Why a session ended before its work was done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum SessionEnd {
    /// Its person stopped it.
    Asked,
    /// The share of the plan its person set is used.
    Share,
    /// The plan has nothing left for now.
    NothingLeft,
    /// Nobody is signed in to Claude Code.
    SignedOut,
    /// It took longer than an agent may.
    TooLong,
    /// The rules refuse what it changed.
    Refused,
    /// It ended without a change.
    Nothing,
    /// Claude Code itself went wrong.
    Failed,
    /// Tollgate's program for it is gone without a word, as when the computer was switched off.
    Gone,
}
