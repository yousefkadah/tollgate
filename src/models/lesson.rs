use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::organization::access;
use crate::models::{Project, Role, User};

/// Something worth knowing about a project, which an agent left at the end of its run or a
/// person wrote. Every agent on the project is told the kept ones.
#[model]
pub struct Lesson {
    pub id: u64,
    pub project_id: u64,
    /// The run it came from. `None` for one a person wrote.
    pub agent_run_id: Option<u64>,
    /// Which part of that run left it, where several agents shared the task.
    pub part_run_id: Option<u64>,
    pub text: String,
    /// The file or folder it is about.
    pub path: Option<String>,
    pub state: LessonState,
    /// Whether a person changed what the agent wrote.
    #[default]
    pub edited: bool,
    /// The person who wrote it, if no agent did.
    pub written_by_id: Option<u64>,
    /// Who last kept it, dismissed it or retired it.
    pub decided_by_id: Option<u64>,
    pub decided_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum LessonState {
    /// An agent left it. A person decides once its change is delivered.
    Proposed,
    /// Agents are told it.
    Kept,
    /// A person turned it down.
    Dismissed,
    /// It was kept, and no longer is.
    Retired,
}

/// What a later agent said of a lesson it was told: that it no longer holds, and why.
#[model]
pub struct LessonDoubt {
    pub id: u64,
    pub lesson_id: u64,
    pub agent_run_id: u64,
    pub part_run_id: Option<u64>,
    pub why: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A lesson as a run was told it, whatever becomes of the lesson later.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToldLesson {
    pub id: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

pub struct LessonPolicy;

#[policy]
impl LessonPolicy {
    /// What every agent on a project is told is for the people who approve its changes.
    pub async fn decide(user: &User, lesson: &Lesson) -> laravel::Result<Access> {
        let project = Project::find_or_fail(lesson.project_id).await?;
        access(user, project.organization_id, Role::approves_changes).await
    }
}
