//! What the live map draws beyond a run's own steps: the loop its rules set, and where
//! every run is now beside the systems it goes through. Like [`progress`], it decides
//! nothing and only reports what the rules, the journal and the code host said.

use std::collections::BTreeMap;

use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;
use tollgate_core::rules::{ALWAYS_PROTECTED, EffectiveScope};

use crate::actions::checking::{self, Checking};
use crate::actions::progress::{self, Step, StepState};
use crate::actions::rules::{self, Rules};
use crate::actions::{audits, studies, waiting};
use crate::integrations::OutcomeState;
use crate::models::{
    AgentRun, CodeHost, Improvement, ImprovementState, Integration, JobKind, JobStatus, Organization, Project,
    Provider, RunStatus, TicketWatch, WorkerJob,
};

/// How many runs of a kind are placed, newest first.
const PLACED: u64 = 50;

/// How many runs that were turned back are shown.
const TURNED_BACK: u64 = 6;

/// How many agents stand on the map: the ones that worked last.
const AGENTS: usize = 3;

/// How many of the last runs say which agents those are.
const LOOKED_AT: u64 = 100;

/// The systems work comes from: trackers, then production signals. Azure DevOps and
/// Bitbucket only host code here.
const SOURCES: [Provider; 7] = [
    Provider::Github,
    Provider::Gitlab,
    Provider::Jira,
    Provider::Linear,
    Provider::Sentry,
    Provider::Pagerduty,
    Provider::Datadog,
];

/// What a run's rules make of its loop, in the terms its page shows.
#[derive(Debug, Serialize)]
pub struct LoopRules {
    /// The paths no change may touch: the rules' own, then the ones Tollgate always protects.
    pub protected: Vec<String>,
    /// Where the run's agent may write, one list for each level that limits it. A path needs a
    /// place in every list. `None` when they leave it nowhere.
    pub writable: Option<Vec<Vec<String>>>,
    pub max_changed_files: Option<u32>,
    /// The checks every change must pass, by name.
    pub checks: Vec<String>,
    /// The AI reviewers that read every change, by name.
    pub reviewers: Vec<String>,
    /// Every agent the rules have read a change once its checks passed, in the order they do.
    pub readers: Vec<Reader>,
    pub requester_may_approve: bool,
    /// How many attempts a change gets, the first included.
    pub attempts: u32,
    /// Whether a change whose required checks failed is tried again by itself.
    pub retries_checks: bool,
    /// How many agents may share a task.
    pub team_size: usize,
    /// Whether they leave a test writer somewhere to write.
    pub test_writer: bool,
}

/// An agent that reads changes, by the name a run gives one.
#[derive(Debug, Serialize)]
pub struct Reader {
    pub does: Reads,
    /// What a reviewer's findings are known by.
    pub name: Option<String>,
    pub agent: String,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reads {
    Review,
    /// Only a change that touches one of the security lists.
    Security,
    Guide,
}

impl LoopRules {
    pub fn of(rules: &Rules) -> LoopRules {
        let reviewers = rules.reviewers.iter().map(|named| Reader {
            does: Reads::Review,
            name: Some(named.name.clone()),
            agent: named.agent.clone(),
        });
        let reader = |does: Reads, agent: &str| Reader {
            does,
            name: None,
            agent: agent.to_string(),
        };
        let checker = rules.security.iter().map(|named| reader(Reads::Security, &named.agent));
        let writer = rules.guide.iter().map(|named| reader(Reads::Guide, &named.agent));
        let mut protected = distinct(rules.scope.protected().map(|(_, pattern)| pattern.as_str().to_string()));
        protected.sort_by_key(|pattern| ALWAYS_PROTECTED.contains(&pattern.as_str()));
        LoopRules {
            protected,
            writable: writable(&rules.scope),
            max_changed_files: rules.scope.max_changed_files(),
            checks: rules.checks.iter().map(|check| check.name.clone()).collect(),
            reviewers: rules.review.reviewers().into_iter().map(str::to_string).collect(),
            readers: reviewers.chain(checker).chain(writer).collect(),
            requester_may_approve: rules.requester_may_approve,
            attempts: rules.review.attempts(),
            retries_checks: rules.automatic.retries_checks(),
            team_size: rules.team_size,
            test_writer: rules.test_writer_refusal().is_none(),
        }
    }
}

/// The lists that limit where an agent may write. One that lets it write everywhere is none.
fn writable(scope: &EffectiveScope) -> Option<Vec<Vec<String>>> {
    let levels: Vec<Vec<String>> = scope
        .writable()
        .map(|patterns| patterns.iter().map(|pattern| pattern.as_str().to_string()).collect())
        .collect();
    if levels.is_empty() || levels.iter().any(Vec::is_empty) {
        return None;
    }
    let limits = levels
        .into_iter()
        .filter(|paths| !paths.iter().any(|path| path == "**"));
    Some(distinct(limits))
}

/// Every run where it is now, and the systems around it.
#[derive(Debug, Serialize)]
pub struct Map {
    /// The connected systems work comes from: trackers and production signals.
    pub sources: Vec<Provider>,
    /// Where the projects' code lives.
    pub hosts: Vec<CodeHost>,
    /// The agents that worked last, latest first.
    pub agents: Vec<String>,
    /// How many proposals nobody has started or dismissed.
    pub proposals: u64,
    /// What Tollgate starts by itself in some project.
    pub autopilot: Autopilot,
    pub runs: Vec<Placed>,
    /// The runs that were turned back this week and not tried again, latest first.
    pub stopped: Vec<Stopped>,
}

/// Whether some project has marked tickets start by themselves, and failed checks tried
/// again, as its rules and its people set it now.
#[derive(Debug, Default, Serialize)]
pub struct Autopilot {
    pub starts: bool,
    pub retries: bool,
}

async fn autopilot(projects: &[Project]) -> laravel::Result<Autopilot> {
    let watched: Vec<u64> = TicketWatch::query()
        .filter(TicketWatch::project_id.is_in(projects.iter().map(|project| project.id).collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|watch| watch.project_id)
        .collect();
    let mut found = Autopilot::default();
    for project in projects {
        // Rules that no longer read start nothing; the project's own pages say why.
        let Ok(rules) = rules::in_force(project)
            .await
            .and_then(|levels| rules::combine(&levels))
        else {
            continue;
        };
        found.retries |= rules.automatic.retries_checks();
        found.starts |= watched.contains(&project.id) && rules.automatic.marked().is_some();
    }
    Ok(found)
}

/// One run on the map.
#[derive(Debug, Serialize)]
pub struct Placed {
    pub id: u64,
    pub title: String,
    pub project: Option<String>,
    pub project_id: u64,
    pub agent: String,
    pub attempt: i32,
    pub status: RunStatus,
    /// The step it is on, or `reviewers` while they read its change, or `audit` once it
    /// is merged and its audit is still to come.
    pub at: &'static str,
    /// Since when it is there.
    pub since: Timestamp,
    /// Whether it still waits for its person to open Claude Code on their computer.
    pub unopened: bool,
    /// How many files it changed, once its agent is done.
    pub files: Option<usize>,
    /// How many seconds this step usually takes here, once enough runs have shown it.
    pub usually: Option<i64>,
    /// How far its checks are, while they run.
    pub checks: Option<ChecksSoFar>,
}

#[derive(Debug, Serialize)]
pub struct ChecksSoFar {
    pub done: usize,
    pub of: usize,
    /// The one that runs now. A worker doesn't say.
    pub now: Option<String>,
    pub left_seconds: Option<u64>,
}

impl From<Checking> for ChecksSoFar {
    fn from(checking: Checking) -> Self {
        ChecksSoFar {
            done: checking.done,
            of: checking.checks.len(),
            now: checking.now().map(|check| check.name.clone()),
            left_seconds: checking.left_seconds,
        }
    }
}

/// A run that ended before anything was delivered, with what can be done about it.
#[derive(Debug, Serialize)]
pub struct Stopped {
    pub id: u64,
    pub title: String,
    pub project_id: u64,
    pub agent: String,
    pub attempt: i32,
    pub status: RunStatus,
    /// What stopped it, as its page says.
    pub why: Option<String>,
    pub at: Timestamp,
    /// The ticket its task came from, which is read again before another try.
    pub ticket: Option<Ticket>,
    /// Whether its task can be tried again. A study's can't: it is asked for on its own page.
    pub again: bool,
}

#[derive(Debug, Serialize)]
pub struct Ticket {
    pub provider: Provider,
    pub reference: String,
}

/// The map of `projects`, all of them in `organizations`.
pub async fn of(organizations: &[Organization], projects: &[Project]) -> laravel::Result<Map> {
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let connected = Integration::query()
        .filter(Integration::organization_id.is_in(organizations.iter().map(|o| o.id).collect::<Vec<_>>()))
        .pluck(Integration::provider)
        .await?;
    let latest = AgentRun::whole()
        .filter(AgentRun::project_id.is_in(ids.clone()))
        .latest(AgentRun::id)
        .limit(LOOKED_AT)
        .pluck(AgentRun::agent)
        .await?;
    let mut agents = distinct(latest);
    agents.truncate(AGENTS);

    let autopilot = autopilot(projects).await?;
    Ok(Map {
        autopilot,
        sources: SOURCES
            .into_iter()
            .filter(|source| connected.contains(source))
            .collect(),
        hosts: distinct(projects.iter().map(|project| project.code_host)),
        agents,
        proposals: Improvement::query()
            .filter(Improvement::project_id.is_in(ids.clone()) & Improvement::state.eq(ImprovementState::Proposed))
            .count()
            .await?,
        runs: placed(projects, &ids).await?,
        stopped: stopped(&ids).await?,
    })
}

/// The runs of `projects` that were turned back in the last week and not tried again.
async fn stopped(projects: &[u64]) -> laravel::Result<Vec<Stopped>> {
    let week = (laravel::now() - 7.days()).timestamp();
    let runs = progress::turned_back(projects, week)
        .latest(AgentRun::id)
        .limit(TURNED_BACK)
        .get()
        .await?;
    let mut stopped = Vec::new();
    for run in runs {
        stopped.push(Stopped {
            title: waiting::title(&run),
            again: studies::done_by(&run).await?.is_none(),
            ticket: run.ticket_source.map(|source| Ticket {
                provider: source.0.provider,
                reference: source.0.reference,
            }),
            id: run.id,
            project_id: run.project_id,
            agent: run.agent,
            attempt: run.attempt,
            status: run.status,
            why: run.failure,
            at: run.updated_at,
        });
    }
    Ok(stopped)
}

/// The runs under way or waiting, then the requests open for review, then the merged
/// changes whose audit is still to come. Newest first in each.
async fn placed(projects: &[Project], ids: &[u64]) -> laravel::Result<Vec<Placed>> {
    let of_projects = || AgentRun::whole().filter(AgentRun::project_id.is_in(ids.to_vec()));
    let active = of_projects()
        .filter(AgentRun::status.is_in([
            RunStatus::Queued,
            RunStatus::Running,
            RunStatus::AwaitingPlan,
            RunStatus::AwaitingApproval,
            RunStatus::Approved,
        ]))
        .latest(AgentRun::id)
        .limit(PLACED)
        .get()
        .await?;
    // A change for a folder on this computer has no request, so it ends when it is delivered.
    let requested =
        || of_projects().filter(AgentRun::status.eq(RunStatus::Delivered) & AgentRun::delivery.is_not_null());
    let open = requested()
        .filter(AgentRun::outcome.is_null())
        .latest(AgentRun::id)
        .limit(PLACED)
        .get()
        .await?;
    let ended = requested()
        .filter(AgentRun::outcome.is_not_null() & AgentRun::audit.is_null())
        .latest(AgentRun::id)
        .limit(PLACED)
        .get()
        .await?;

    let hosts: BTreeMap<u64, CodeHost> = projects.iter().map(|p| (p.id, p.code_host)).collect();
    let steps = progress::of_each(&active, &hosts).await?;
    let unopened = WorkerJob::query()
        .filter(
            WorkerJob::agent_run_id.is_in(active.iter().map(|run| run.id).collect::<Vec<_>>())
                & WorkerJob::kind.eq(JobKind::Person)
                & WorkerJob::status.eq(JobStatus::Queued),
        )
        .pluck(WorkerJob::agent_run_id)
        .await?;
    let place = |run: &AgentRun, at: &'static str, since: Timestamp| Placed {
        id: run.id,
        title: waiting::title(run),
        project: projects.iter().find(|p| p.id == run.project_id).map(|p| p.name.clone()),
        project_id: run.project_id,
        agent: run.agent.clone(),
        attempt: run.attempt,
        status: run.status,
        at,
        since,
        unopened: unopened.contains(&run.id),
        files: run.changes.as_ref().map(|changes| changes.0.len()),
        usually: None,
        checks: None,
    };

    let mut placed: Vec<Placed> = active
        .iter()
        .filter_map(|run| {
            let steps = steps.get(&run.id)?;
            let current = steps.iter().position(|step| step.state == StepState::Current)?;
            let since = current.checked_sub(1).and_then(|before| steps[before].at);
            Some(place(
                run,
                station(run, &steps[current]),
                since.unwrap_or(run.created_at),
            ))
        })
        .collect();
    let mut paces = BTreeMap::new();
    for run in &active {
        let Some(place) = placed.iter_mut().find(|place| place.id == run.id) else {
            continue;
        };
        if place.at == "verified" {
            place.checks = checking::of(run).await?.map(ChecksSoFar::from);
        }
        if run.has_parts() {
            continue;
        }
        let key = (run.project_id, run.agent.clone(), place.at);
        place.usually = match paces.get(&key) {
            Some(known) => *known,
            None => {
                let pace = progress::usually(run.project_id, &run.agent, place.at).await?;
                paces.insert(key, pace);
                pace
            }
        };
    }
    placed.extend(open.iter().map(|run| place(run, "merged", run.updated_at)));
    let oldest = (laravel::now() - audits::UNTIL_DAYS.days()).timestamp();
    placed.extend(ended.iter().filter_map(|run| {
        let outcome = &run.outcome.as_ref()?.0;
        let watched = outcome.state == OutcomeState::Merged && outcome.at >= oldest;
        watched.then(|| place(run, "audit", outcome.at))
    }));
    Ok(placed)
}

/// Where a run on `step` is. Its reviewers read the change after its checks passed and
/// before anyone is asked to approve it.
fn station(run: &AgentRun, step: &Step) -> &'static str {
    match step.key {
        "approved" if run.status == RunStatus::Running => "reviewers",
        "plan" => "agent",
        key => key,
    }
}

fn distinct<T: PartialEq>(items: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut seen = Vec::new();
    for item in items {
        if !seen.contains(&item) {
            seen.push(item);
        }
    }
    seen
}
