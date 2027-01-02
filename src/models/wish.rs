use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::integrations::TicketSource;
use crate::models::organization::access;
use crate::models::{Project, Role, StudiedProject, User};

/// What someone wants from several projects at once. An agent that can change nothing reads them
/// and plans tasks, its person corrects the plan, and once they say yes each task becomes a run.
#[model]
pub struct Wish {
    pub id: u64,
    pub organization_id: u64,
    pub asked_by_id: u64,
    /// The wish as its person wrote it.
    pub words: String,
    /// The ticket it was taken from.
    pub ticket_source: Option<Json<TicketSource>>,
    pub files: Json<Vec<WishFile>>,
    /// The projects it may touch, each at the commit the plan was made from.
    pub projects: Json<Vec<StudiedProject>>,
    /// Where the agent that plans works.
    pub place: ReadingPlace,

    /// How often an agent was asked for a plan. What one from before answers counts for nothing.
    #[default]
    pub readings: i32,
    /// When it was last asked, and how that went.
    pub asked_at: Timestamp,
    pub began_at: Option<Timestamp>,
    pub asked_to_stop_at: Option<Timestamp>,
    pub ended_at: Option<Timestamp>,
    /// Why there is no new plan, if there is none.
    pub problem: Option<String>,
    /// What the agent said last, if that says more.
    pub said: Option<String>,
    /// The answer with the plan, which the trust core reads again wherever it is used. The one
    /// before stays until there is another.
    #[serde(skip)]
    pub answer: Option<String>,
    /// The places it names that aren't in the projects, which a person couldn't look at.
    #[serde(skip)]
    pub absent: Option<Json<Vec<String>>>,
    /// What its person corrects, for the plan that is being made or, after their yes, for good.
    pub chosen: Option<Json<Corrections>>,

    /// Who said yes, and to which agent.
    pub started_by_id: Option<u64>,
    pub agent: Option<String>,
    pub started_at: Option<Timestamp>,
    /// When the last of its changes was merged.
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub asked_by: BelongsTo<User>,
}

/// Where the agent that plans works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ReadingPlace {
    /// On the computer of the wish's person, as their own Claude Code.
    OwnComputer,
    /// In the sandbox, as the agent the rules name for studies.
    Sandbox,
}

/// A file that belongs to a wish. It is kept by its number, so its name is only a name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WishFile {
    pub name: String,
    pub bytes: u64,
    /// The ticket it holds the text of, where it isn't a file someone had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<TicketSource>,
}

/// What a person makes of a plan (`tollgate_core::wish::Chosen`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Corrections {
    #[serde(default)]
    pub answers: Vec<String>,
    #[serde(default)]
    pub without: Vec<usize>,
    #[serde(default)]
    pub added: Vec<usize>,
    #[serde(default)]
    pub note: Option<String>,
}

/// One change to one project, which a person said yes to. It becomes a run once the ones it waits
/// for are merged.
#[model]
pub struct WishTask {
    pub id: u64,
    pub wish_id: u64,
    pub project_id: u64,
    /// Its place in the plan, from 1.
    pub number: i32,
    pub title: String,
    /// Everything its agent is told.
    #[serde(skip)]
    pub task: String,
    /// The tasks that have to be merged first, by number.
    pub waits_for: Json<Vec<i32>>,
    /// The latest run started for it. Attempts after that one follow it.
    pub agent_run_id: Option<u64>,
    /// When a program of Tollgate's took it to start it, so that no other does.
    pub claimed_at: Option<Timestamp>,
    /// Why it didn't start, for its person to read and start it again.
    pub problem: Option<String>,
    /// When Tollgate saw that its change was merged.
    pub merged_at: Option<Timestamp>,
    /// When its person went on without it.
    pub left_out_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct WishPolicy;

#[policy]
impl WishPolicy {
    /// A wish says something about each project it reads, so it takes someone who sees them all.
    pub async fn view(user: &User, wish: &Wish) -> laravel::Result<Access> {
        let seen = Project::ids_seen_by(user).await?;
        if !wish.projects.iter().all(|project| seen.contains(&project.id)) {
            return Ok(Access::deny_as_not_found());
        }
        access(user, wish.organization_id, |_| true).await
    }

    /// Correcting its plan, and saying yes to it, is for people who start runs.
    pub async fn decide(user: &User, wish: &Wish) -> laravel::Result<Access> {
        let seen = WishPolicy::view(user, wish).await?;
        if !seen.allowed() {
            return Ok(seen);
        }
        access(user, wish.organization_id, Role::starts_runs).await
    }
}
