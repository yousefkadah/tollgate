use laravel::auth::{Access, policy};
use laravel::db::{Builder, Json};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::workflow::RunId;
use serde::{Deserialize, Serialize};
use tollgate_core::shortening::Shortening;

use crate::actions::studies;
use crate::integrations::{DeliveryRecord, Review, TicketSource};
use crate::models::organization::access_in;
use crate::models::{Project, Role, RouteConsidered, User};
use crate::support::artifacts::{RunSecurity, StoredChange, StoredReport};

/// One agent run, from ticket to delivered change. Not `Run`: that name belongs to the
/// workflow API.
#[model]
pub struct AgentRun {
    pub id: u64,
    pub project_id: u64,
    pub requested_by_id: u64,
    pub ticket: String,
    pub mode: RunMode,
    pub status: RunStatus,
    /// The rule versions in force when the run started, most general first.
    pub rule_version_ids: Json<Vec<u64>>,
    pub agent: String,
    /// The project's pinned image when the run started, for its agent and its checks.
    pub image: Option<String>,
    pub route: Option<String>,
    pub base_ref: String,
    pub base_commit: Option<String>,
    pub seal_hash: Option<String>,
    /// The paths in the base commit that link to other repositories. The sealed copy leaves
    /// them out and no change may touch them. `None` if there are none.
    pub submodules: Option<Json<Vec<String>>>,
    pub changes: Option<Json<Vec<StoredChange>>>,
    pub violations: Option<Json<Vec<String>>>,
    #[serde(skip)]
    pub patch: Option<Vec<u8>>,
    pub patch_hash: Option<String>,
    pub patch_tree: Option<String>,
    pub report: Option<Json<StoredReport>>,
    pub report_hash: Option<String>,
    pub rules_fingerprint: Option<String>,
    pub candidate_hash: Option<String>,
    pub findings: Option<String>,
    pub failure: Option<String>,
    #[default]
    pub budget_reserved_cents: i64,
    #[default]
    pub budget_spent_cents: i64,
    /// The most tokens it may use, when its requester's own plan pays for its calls.
    pub plan_token_limit: Option<i64>,
    pub workflow_run_id: Option<RunId>,
    /// The ticket the run was started from, if it came from a tracker.
    pub ticket_source: Option<Json<TicketSource>>,
    /// Code owners and branch rules, read before approval.
    pub review: Option<Json<Review>>,
    /// Where the approved change went on the code host.
    pub delivery: Option<Json<DeliveryRecord>>,
    /// Every model route and why it was or wasn't chosen.
    pub routing: Option<Json<Vec<RouteConsidered>>>,
    /// The budget month the reservation came from.
    pub budget_month: Option<String>,
    /// The SHA-256 of the token the agent uses at the model gateway, while it runs.
    #[serde(skip)]
    pub gateway_token_hash: Option<String>,
    /// When the reservation was settled against what the agent spent.
    pub settled_at: Option<Timestamp>,
    /// The signed in-toto statement for a delivered change.
    pub evidence: Option<Json<crate::actions::evidence::Envelope>>,
    /// What became of the delivered pull or merge request, once it ended.
    pub outcome: Option<Json<crate::integrations::Outcome>>,
    /// What became of the merged change on its branch, two weeks after the merge.
    pub audit: Option<Json<crate::support::artifacts::StoredAudit>>,
    pub audited_at: Option<Timestamp>,
    /// The kind of improvement the run was proposed as, whose paths narrow its scope.
    pub improvement: Option<crate::models::ImprovementKind>,
    /// Which attempt at the change this run is: 1, or more once earlier ones were sent back
    /// or failed their checks.
    #[default]
    pub attempt: i32,
    /// The attempt before this one: the one sent back, or the one whose checks failed.
    pub previous_run_id: Option<u64>,
    /// The notes an earlier attempt was sent back with, which this one answers.
    pub notes: Option<String>,
    /// Why Tollgate started the run by itself. `None` for one a person started.
    pub by_itself: Option<ByItself>,
    /// What the agent is told about the checks that failed on the previous attempt's
    /// change. It holds what they printed, so no reviewer and no journal gets it.
    pub failed_checks: Option<String>,
    /// What the delivered change's request was answered with, as Tollgate last read it.
    pub answers: Option<Json<RequestAnswers>>,
    /// The checks other services ran on the delivered commit, as Tollgate last read them.
    pub outside: Option<Json<OutsideChecks>>,
    /// The delivered run whose open request this attempt goes to, instead of a new one.
    pub updates_run_id: Option<u64>,
    /// An attempt at the change in another project this one waits for, so they merge in order.
    pub follows_run_id: Option<u64>,
    /// The run that was turned back and whose task a person tries again with this one. It
    /// starts afresh, unlike the next attempt at a change.
    pub tries_again_run_id: Option<u64>,
    /// The run whose report a person started this one from. Its next attempts keep it.
    pub report_run_id: Option<u64>,
    /// The points of that report it is about, by number. Empty for the whole report.
    pub report_points: Option<Json<Vec<u32>>>,
    /// The instruction file it shortens. Its agent finds the old text moved, and may change
    /// those two files and no other.
    pub shortens: Option<String>,
    /// What the run drew when its rules named a challenger.
    pub challenger: Option<Json<ChallengerDraw>>,
    /// Whether a team of agents shares the task. The run's own agent leads: it plans the
    /// parts, and each is a run of its own.
    #[default]
    pub team: bool,
    /// The run whose task this one does a part of. A part is never delivered by itself.
    pub team_run_id: Option<u64>,
    /// Which part of that run's plan it does, from 0.
    pub team_part: Option<i32>,
    /// Whether the agent finds the change of the attempt before this one in its copy. For a
    /// part, only its own side of that change.
    #[default]
    pub carries_on: bool,
    /// Whether another agent writes the tests before anyone writes the code. Also set on the
    /// parts of such a run.
    #[default]
    pub tests_first: bool,
    /// Whether its person works on it with their own Claude Code in a terminal, instead of
    /// starting it from the run's page: they chose to, or did so last.
    #[default]
    pub in_terminal: bool,
    /// The project's lessons as its agents were told them. `None` if there were none, and on
    /// a part, which was told its team's.
    pub lessons: Option<Json<Vec<crate::models::ToldLesson>>>,
    /// The security lists its agents were told, and those its change turned out to touch.
    /// `None` if there are none, and on a part, which was told its team's.
    #[serde(skip)]
    pub security: Option<Json<RunSecurity>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub project: BelongsTo<Project>,
    #[belongs_to]
    pub requested_by: BelongsTo<User>,
}

impl AgentRun {
    /// Every run but the parts of a team, which belong to the run whose task they share.
    pub fn whole() -> Builder<AgentRun> {
        AgentRun::query().filter(AgentRun::team_run_id.is_null())
    }

    /// What it shortens, and where the old text goes.
    pub fn shortening(&self) -> Option<Shortening> {
        Shortening::of(self.shortens.as_deref()?)
    }

    /// Whether it does one part of a team's task.
    pub fn is_part(&self) -> bool {
        self.team_run_id.is_some()
    }

    /// Whether its task is split into parts, by a lead or between a test writer and whoever
    /// writes the code.
    pub fn has_parts(&self) -> bool {
        !self.is_part() && (self.team || self.tests_first)
    }

    /// The pinned image the run's agent and checks run in. `project` is the run's, and may
    /// have another image by now.
    pub fn image_in<'a>(&'a self, project: &'a Project) -> &'a str {
        self.image.as_deref().unwrap_or(&project.image)
    }

    /// Whether the person who started the run runs its agent, on their own computer.
    pub fn on_own_computer(&self) -> bool {
        self.agent == crate::actions::agents::Agent::OWN_COMPUTER
    }

    /// Whether the plan of the person who started the run pays for its agent, so what it
    /// cost the organization says nothing about what it used.
    pub fn on_own_plan(&self) -> bool {
        self.plan_token_limit.is_some() || self.on_own_computer()
    }

    /// The patch as text for review. Binary hunks are already base85 in a Git patch.
    pub fn patch_text(&self) -> Option<String> {
        self.patch
            .as_deref()
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
    }
}

/// Why Tollgate started a run by itself, as its rules let it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ByItself {
    /// Someone marked its ticket.
    MarkedTicket,
    /// The previous attempt's required checks failed.
    FailedChecks,
    /// The delivered change's pull or merge request was answered.
    AnsweredRequest,
}

/// The checks other services ran on a delivered change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideChecks {
    pub checks: Vec<OutsideCheck>,
    /// Checks the rules name that nothing reported yet.
    pub missing: Vec<String>,
    /// What Tollgate's own status on the request says of the checks the rules name and the
    /// change this one follows: `passed`, `waiting` or `failed`. `None` without either.
    pub standing: Option<String>,
    /// How the change this one follows stood: `merged`, `open` or `stopped`.
    #[serde(default)]
    pub followed: Option<String>,
    /// Why they couldn't be read.
    pub unread: Option<String>,
    /// When they were first and last read.
    pub since: Timestamp,
    pub read_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutsideCheck {
    pub name: String,
    /// `running`, `passed`, `failed` or `no_result`.
    pub state: String,
    pub url: Option<String>,
    /// Whether the run's rules want it to pass.
    pub needed: bool,
}

/// What a delivered change's pull or merge request was answered with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestAnswers {
    /// The checks that failed there.
    pub failed: Vec<AnsweredCheck>,
    /// Comments on its code no earlier attempt was told.
    pub comments: Vec<RequestComment>,
    /// Whether some checks hadn't ended.
    pub running: bool,
    /// Why no attempt answers them, or not yet.
    pub waiting: Option<String>,
    /// Why the checks couldn't be read.
    pub unread: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnsweredCheck {
    pub name: String,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestComment {
    /// Which comment it is on its host.
    pub id: String,
    pub by: String,
    /// The file and line it is about.
    pub place: Option<String>,
    pub url: Option<String>,
    /// What it says, unless it was held.
    pub text: Option<String>,
    /// Why the agent isn't told it.
    pub held: Option<String>,
}

/// What a build run drew when its rules named a challenger. Every attempt of a change
/// keeps the draw of its first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengerDraw {
    /// The level of the rules that names the challenger, such as `org` or `repo:api`.
    pub level: String,
    /// The challenger's agent, if it names one.
    pub agent: Option<String>,
    /// The challenger's model route, if it names one.
    pub route: Option<String>,
    /// The percent of build runs it takes.
    pub share: u8,
    /// Whether the change was drawn for the challenger.
    pub drawn: bool,
    /// Why a change drawn for the challenger took its usual route instead.
    pub refused: Option<String>,
    /// The agent the change runs on its usual route.
    pub usual_agent: String,
}

impl ChallengerDraw {
    /// Whether the run is the challenger's: drawn for it, and allowed to run it.
    pub fn ran(&self) -> bool {
        self.drawn && self.refused.is_none()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RunMode {
    Analyze,
    Assist,
    Build,
}

impl RunMode {
    pub fn core(self) -> tollgate_core::rules::Mode {
        match self {
            RunMode::Analyze => tollgate_core::rules::Mode::Analyze,
            RunMode::Assist => tollgate_core::rules::Mode::Assist,
            RunMode::Build => tollgate_core::rules::Mode::Build,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Queued,
    Running,
    /// A team's lead has a plan, and a person reads it before the team starts.
    AwaitingPlan,
    /// The change broke a scope rule.
    Rejected,
    /// The agent or a required check failed, or Tollgate refused a step.
    Failed,
    /// An analyze or assist run finished.
    Completed,
    AwaitingApproval,
    Approved,
    Delivered,
    /// Delivery found the stored artifacts no longer match the approval.
    Blocked,
    /// A person declined the change that was waiting for approval.
    Declined,
    /// A person sent the change back to its agent with notes; the next attempt is another run.
    SentBack,
    /// A person stopped the run while it was queued or at work.
    Stopped,
}

/// One entry in a run's hash-chained journal.
#[model]
pub struct RunEvent {
    pub id: u64,
    pub agent_run_id: u64,
    pub seq: i64,
    pub kind: String,
    pub payload: String,
    pub prev_hash: String,
    pub hash: String,
    pub created_at: Option<Timestamp>,
}

/// A human approval, bound to one candidate hash.
#[model]
pub struct Approval {
    pub id: u64,
    pub agent_run_id: u64,
    pub approver_id: u64,
    pub candidate_hash: String,
    pub created_at: Option<Timestamp>,

    #[belongs_to]
    pub approver: BelongsTo<User>,
}

pub struct AgentRunPolicy;

#[policy]
impl AgentRunPolicy {
    /// A study is a run of one project that says something about each it read, so it takes
    /// someone who sees them all.
    pub async fn view(user: &User, run: &AgentRun) -> laravel::Result<Access> {
        if let Some(study) = studies::done_by(run).await? {
            let seen = Project::ids_seen_by(user).await?;
            if !study.projects.iter().all(|project| seen.contains(&project.id)) {
                return Ok(Access::deny_as_not_found());
            }
        }
        access_in(user, &Project::find_or_fail(run.project_id).await?, |_| true).await
    }

    pub async fn approve(user: &User, run: &AgentRun) -> laravel::Result<Access> {
        access_in(
            user,
            &Project::find_or_fail(run.project_id).await?,
            Role::approves_changes,
        )
        .await
    }

    /// Whoever started a run may stop it, and so may anyone who could decline its change.
    pub async fn stop(user: &User, run: &AgentRun) -> laravel::Result<Access> {
        if run.requested_by_id == user.id {
            return AgentRunPolicy::view(user, run).await;
        }
        AgentRunPolicy::approve(user, run).await
    }

    /// Whoever started a run says how a team splits it, and so may anyone else who starts
    /// runs in its project. A plan never allows more than the rules do.
    pub async fn plan(user: &User, run: &AgentRun) -> laravel::Result<Access> {
        access_in(user, &Project::find_or_fail(run.project_id).await?, Role::starts_runs).await
    }
}

#[factory(AgentRun)]
pub struct AgentRunFactory;

impl AgentRunFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<AgentRun> {
        create!(AgentRun {
            project: Project::factory(),
            requested_by: User::factory(),
            ticket: fake.sentence(),
            mode: RunMode::Build,
            status: RunStatus::Queued,
            rule_version_ids: Vec::<u64>::new(),
            agent: "command",
            base_ref: "main",
        })
    }
}
