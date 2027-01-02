use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::organization::access_in;
use crate::models::{Project, Role, User};
use crate::support::artifacts::StoredTopic;

/// One reading of an organization's projects, by the Claude Code of the person who asked for
/// it or by the agent the rules name: how they are built, or how one of them keeps its users
/// safe. It decides nothing.
#[model]
pub struct Study {
    pub id: u64,
    pub organization_id: u64,
    pub requested_by_id: u64,
    #[default]
    pub kind: StudyKind,
    /// The security lists a check-up goes through, every word of them.
    #[serde(skip)]
    pub asked: Option<Json<Vec<StoredTopic>>>,
    pub projects: Json<Vec<StudiedProject>>,
    /// The wish it plans tasks for, if it does that.
    pub wish_id: Option<u64>,
    /// The run that does it in the sandbox. `None` for one on the person's own computer.
    pub agent_run_id: Option<u64>,
    /// The agent's answer, which the trust core reads again wherever it is used.
    #[serde(skip)]
    pub answer: Option<String>,
    /// Why there is no study, if there is none.
    pub failure: Option<String>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// What a study is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StudyKind {
    /// How the projects are built.
    #[default]
    Structure,
    /// A check-up of one project against security lists.
    Security,
    /// A plan of tasks for a wish.
    Wish,
}

/// A project as a study read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudiedProject {
    pub id: u64,
    /// The folder it was read in, which is also what the agent calls it.
    pub folder: String,
    /// The commit that was read.
    pub commit: Option<String>,
    /// The versions of its rules a study in the sandbox runs under.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rule_version_ids: Vec<u64>,
}

/// A change to one project that a study suggests, or a security point it found open. A person
/// starts it as an ordinary run, or turns it down.
#[model]
pub struct Suggestion {
    pub id: u64,
    pub study_id: u64,
    pub project_id: u64,
    pub title: String,
    pub why: String,
    pub change: String,
    /// `small`, `medium` or `large`, as the trust core names them. Empty for a security point,
    /// which has a weight instead.
    pub size: String,
    /// The key of the security point it is about, such as `login.tries`.
    pub point: Option<String>,
    /// How bad it is without that point: `medium`, `high` or `critical`.
    pub weight: Option<String>,
    pub places: Json<Vec<SuggestedPlace>>,
    pub state: SuggestionState,
    /// Why it was turned down, in the person's words. The next study is told.
    pub reason: Option<String>,
    pub agent_run_id: Option<u64>,
    pub decided_by_id: Option<u64>,
    pub decided_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestedPlace {
    pub path: String,
    pub line: Option<u32>,
    /// Whether it is a folder rather than a file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folder: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum SuggestionState {
    Open,
    Started,
    TurnedDown,
    /// Still open when a later study read the same project.
    Replaced,
}

pub struct SuggestionPolicy;

#[policy]
impl SuggestionPolicy {
    /// Starting one or turning it down is for people who start runs.
    pub async fn decide(user: &User, suggestion: &Suggestion) -> laravel::Result<Access> {
        let project = Project::find_or_fail(suggestion.project_id).await?;
        access_in(user, &project, Role::starts_runs).await
    }
}
