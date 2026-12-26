//! How far each run has got, step by step, read from its journal and status, and how many
//! runs are where, for the dashboard and the runs pages to draw. It decides nothing: the
//! workflow and the trust core do, and this only reports what they recorded.

use std::collections::BTreeMap;

use laravel::db::{self, Builder, col};
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;
use serde_json::Value;

use crate::actions::agents::Agent;
use crate::actions::teams;
use crate::integrations::OutcomeState;
use crate::models::{AgentRun, CodeHost, RunEvent, RunMode, RunStatus};

/// The journal entries that mark a step done, for loading only those.
pub const KINDS: [&str; 8] = [
    "sealed",
    "agent.finished",
    "team.started",
    "team.joined",
    "scope.checked",
    "verified",
    "approved",
    "delivered",
];

/// One step of a run.
#[derive(Debug, Serialize)]
pub struct Step {
    pub key: &'static str,
    pub label: &'static str,
    pub state: StepState,
    /// When it was done, or when it failed.
    pub at: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Done,
    /// The run is on this step now, or waiting on it: an approval, a merge.
    Current,
    /// The run stopped here.
    Failed,
    Waiting,
}

/// A run's steps for its mode. Analyze runs end after the scope check, assist runs after
/// verification, and build runs go on to approval, delivery and, on a code host, the merge.
/// A team plans before its agents start, and a test writer goes before whoever writes the code.
fn plan(run: &AgentRun, host: CodeHost) -> Vec<(&'static str, &'static str)> {
    const BUILD: [(&str, &str); 7] = [
        ("sealed", "Sealed"),
        ("agent", "Agent"),
        ("scope", "Scope check"),
        ("verified", "Verified"),
        ("approved", "Approved"),
        ("delivered", "Delivered"),
        ("merged", "Merged"),
    ];
    const ASSIST: [(&str, &str); 5] = [
        ("sealed", "Sealed"),
        ("agent", "Agent"),
        ("scope", "Scope check"),
        ("verified", "Verified"),
        ("finished", "Finished"),
    ];
    const ANALYZE: [(&str, &str); 4] = [
        ("sealed", "Sealed"),
        ("agent", "Agent"),
        ("scope", "Scope check"),
        ("finished", "Finished"),
    ];
    // An agent of a team ends once its part is made; the checks are for the whole change.
    const PART: [(&str, &str); 4] = [
        ("sealed", "Sealed"),
        ("agent", "Agent"),
        ("scope", "Scope check"),
        ("finished", "Ready to join"),
    ];
    let mut steps = match run.mode {
        _ if run.is_part() => PART.to_vec(),
        // Nothing tells Tollgate when the owner of a local repository merges a change. Its page
        // looks in the folder while it is open, see `take_home`.
        RunMode::Build if host == CodeHost::Local => BUILD[..6].to_vec(),
        RunMode::Build => BUILD.to_vec(),
        RunMode::Assist => ASSIST.to_vec(),
        RunMode::Analyze => ANALYZE.to_vec(),
    };
    if run.has_parts() {
        let plan = run.team.then_some(("plan", "Plan"));
        let tests = run.tests_first.then_some(("tests", "Tests"));
        let agents = ("agent", if run.team { "Agents" } else { "Code" });
        steps.splice(1..2, plan.into_iter().chain(tests).chain([agents]));
    }
    steps
}

/// The steps of `run` on a repository at `host`, from its journal entries in `events`
/// (others are ignored).
pub fn of(run: &AgentRun, host: CodeHost, events: &[RunEvent]) -> Vec<Step> {
    let first = |kind: &str| {
        events
            .iter()
            .filter(|event| event.agent_run_id == run.id && event.kind == kind)
            .min_by_key(|event| event.seq)
    };
    let passed = |event: &RunEvent| {
        serde_json::from_str::<Value>(&event.payload).is_ok_and(|payload| payload["passed"] != false)
    };
    let outcome = run.outcome.as_ref().map(|outcome| &outcome.0);

    // When the parts of the step that `is` picks were joined.
    let joined = |is: &dyn Fn(&Value) -> bool| {
        events
            .iter()
            .filter(|event| event.agent_run_id == run.id && event.kind == "team.joined")
            .find(|event| serde_json::from_str::<Value>(&event.payload).is_ok_and(|payload| is(&payload)))
            .map(|event| (StepState::Done, event.created_at))
    };

    // What the journal says of each step: done, failed, or not reached.
    let recorded = |key: &str| -> Option<(StepState, Option<Timestamp>)> {
        let checked = |kind: &str| {
            first(kind).map(|event| {
                let state = if passed(event) {
                    StepState::Done
                } else {
                    StepState::Failed
                };
                (state, event.created_at)
            })
        };
        match key {
            "sealed" => checked("sealed"),
            "plan" => checked("team.started"),
            "tests" => joined(&|payload| payload["step"] == teams::TESTS_STEP),
            "agent" if run.has_parts() => joined(&|payload| payload["last"] == true),
            "agent" => checked("agent.finished"),
            "scope" => checked("scope.checked"),
            "verified" => checked("verified"),
            "approved" => checked("approved"),
            "delivered" => checked("delivered"),
            "merged" => outcome.map(|outcome| {
                let state = if outcome.state == OutcomeState::Closed {
                    StepState::Failed
                } else {
                    StepState::Done
                };
                (state, Some(outcome.at))
            }),
            _ => (run.status == RunStatus::Completed).then_some((StepState::Done, Some(run.updated_at))),
        }
    };

    let stopped = matches!(
        run.status,
        RunStatus::Rejected
            | RunStatus::Failed
            | RunStatus::Blocked
            | RunStatus::Declined
            | RunStatus::SentBack
            | RunStatus::Stopped
    );
    let mut reached_end = false;
    plan(run, host)
        .into_iter()
        .map(|(key, label)| {
            let (state, at) = if reached_end {
                (StepState::Waiting, None)
            } else {
                match recorded(key) {
                    Some((StepState::Done, at)) => (StepState::Done, at),
                    Some((state, at)) => {
                        reached_end = true;
                        (state, at)
                    }
                    None => {
                        reached_end = true;
                        if stopped {
                            (StepState::Failed, Some(run.updated_at))
                        } else {
                            (StepState::Current, None)
                        }
                    }
                }
            };
            let updated = key == "merged" && outcome.is_some_and(|outcome| outcome.state == OutcomeState::Updated);
            Step {
                key,
                label: if updated { "Updated" } else { label },
                state,
                at,
            }
        })
        .collect()
}

/// The steps of each of `runs`, by the run's ID. `hosts` holds the code host of each of
/// their projects.
pub async fn of_each(runs: &[AgentRun], hosts: &BTreeMap<u64, CodeHost>) -> laravel::Result<BTreeMap<u64, Vec<Step>>> {
    let ids: Vec<u64> = runs.iter().map(|run| run.id).collect();
    let events = RunEvent::query()
        .filter(RunEvent::agent_run_id.is_in(ids) & RunEvent::kind.is_in(KINDS))
        .get()
        .await?;
    Ok(runs
        .iter()
        .map(|run| (run.id, of(run, hosts[&run.project_id], &events)))
        .collect())
}

/// How many of the last runs say how long a step takes, and how few of them say nothing yet.
const MEASURED: u64 = 20;
const TOO_FEW: usize = 2;

/// How many seconds the `step` usually took, `agent` or `verified`, when `agent` last worked in
/// `project`: the middle one of its last runs. `None` for any other step, while too few runs
/// got through it, and for an agent on someone's own computer, whose person sets the pace.
pub async fn usually(project: u64, agent: &str, step: &str) -> laravel::Result<Option<i64>> {
    let (from, to) = match step {
        "agent" if agent != Agent::OWN_COMPUTER => ("sealed", "agent.finished"),
        "verified" => ("scope.checked", "verified"),
        _ => return Ok(None),
    };
    let ended = [DONE.as_slice(), AWAITING.as_slice(), STOPPED.as_slice()].concat();
    // Agents that share a task take turns, which says nothing of one that works alone.
    let runs = among(&[project], &ended)
        .filter(AgentRun::agent.eq(agent) & AgentRun::team.eq(false) & AgentRun::tests_first.eq(false))
        .latest(AgentRun::id)
        .limit(MEASURED)
        .pluck(AgentRun::id)
        .await?;
    let events = RunEvent::query()
        .filter(RunEvent::agent_run_id.is_in(runs.clone()) & RunEvent::kind.is_in([from, to]))
        .get()
        .await?;
    let at = |run: u64, kind: &str| {
        events
            .iter()
            .find(|event| event.agent_run_id == run && event.kind == kind)
            .and_then(|event| event.created_at)
    };
    let mut took: Vec<i64> = runs
        .into_iter()
        .filter_map(|run| Some(at(run, to)?.as_second() - at(run, from)?.as_second()))
        .collect();
    took.sort_unstable();
    Ok((took.len() > TOO_FEW).then(|| took[took.len() / 2]))
}

/// The runs that need nobody now: queued, at work, or approved and being delivered.
pub const IN_PROGRESS: [RunStatus; 3] = [RunStatus::Queued, RunStatus::Running, RunStatus::Approved];
const AWAITING: [RunStatus; 2] = [RunStatus::AwaitingApproval, RunStatus::AwaitingPlan];
const DONE: [RunStatus; 2] = [RunStatus::Delivered, RunStatus::Completed];
/// The runs a rule, a check, an error or a person ended before anything was delivered.
pub const STOPPED: [RunStatus; 5] = [
    RunStatus::Rejected,
    RunStatus::Failed,
    RunStatus::Blocked,
    RunStatus::Declined,
    RunStatus::Stopped,
];

/// What is in progress and waiting now, and what was done or stopped in the last week.
#[derive(Debug, Serialize)]
pub struct Counts {
    pub in_progress: u64,
    /// Changes that wait for an approval, and plans that wait for someone to start them.
    pub awaiting_approval: u64,
    pub done_this_week: u64,
    /// Those that nobody tried again so far.
    pub stopped_this_week: u64,
}

pub async fn counts(projects: &[u64]) -> laravel::Result<Counts> {
    let week = (laravel::now() - 7.days()).timestamp();
    Ok(Counts {
        in_progress: among(projects, &IN_PROGRESS).count().await?,
        awaiting_approval: among(projects, &AWAITING).count().await?,
        done_this_week: done(projects, week).await?.len() as u64,
        stopped_this_week: turned_back(projects, week).count().await?,
    })
}

/// The runs of `projects` that stopped since `since` and that nobody tried again. One that was
/// lives on in the run that does.
pub fn turned_back(projects: &[u64], since: Timestamp) -> Builder<AgentRun> {
    let next = AgentRun::query()
        .filter(AgentRun::previous_run_id.is_not_null())
        .select_column(AgentRun::previous_run_id);
    let anew = AgentRun::query()
        .filter(AgentRun::tries_again_run_id.is_not_null())
        .select_column(AgentRun::tries_again_run_id);
    among(projects, &STOPPED)
        .filter(AgentRun::updated_at.ge(since) & AgentRun::id.is_not_in(next) & AgentRun::id.is_not_in(anew))
}

fn among(projects: &[u64], statuses: &[RunStatus]) -> Builder<AgentRun> {
    AgentRun::whole().filter(AgentRun::project_id.is_in(projects.to_vec()) & AgentRun::status.is_in(statuses.to_vec()))
}

/// The project of every run of `projects` in one of `statuses`, once for each such run.
pub async fn projects_among(projects: &[u64], statuses: &[RunStatus]) -> laravel::Result<Vec<u64>> {
    among(projects, statuses).pluck(AgentRun::project_id).await
}

/// How many runs were done and stopped in the quarter hour that starts at `at`. The
/// browser adds them up into days, since only it knows when the person's day starts.
#[derive(Debug, Serialize)]
pub struct Quarter {
    pub at: Timestamp,
    pub done: u32,
    pub stopped: u32,
}

const QUARTER_SECONDS: i64 = 15 * 60;

/// The quarter hours since `since` in which runs of `projects` were done or stopped,
/// oldest first. A delivery counts when it was made, whatever happened to it later.
pub async fn history(projects: &[u64], since: Timestamp) -> laravel::Result<Vec<Quarter>> {
    let done = done(projects, since).await?;
    let stopped = ended(projects, &STOPPED, since).await?;

    let mut quarters: BTreeMap<i64, (u32, u32)> = BTreeMap::new();
    let start = |at: &Timestamp| at.as_second().div_euclid(QUARTER_SECONDS) * QUARTER_SECONDS;
    for at in &done {
        quarters.entry(start(at)).or_default().0 += 1;
    }
    for at in &stopped {
        quarters.entry(start(at)).or_default().1 += 1;
    }
    Ok(quarters
        .into_iter()
        .filter_map(|(second, (done, stopped))| {
            let at = Timestamp::from_second(second).ok()?;
            Some(Quarter { at, done, stopped })
        })
        .collect())
}

/// When each run of `projects` that is done since `since` was: a delivery when it was made, as
/// the journal says, since what is read about its request later is written to the run too.
async fn done(projects: &[u64], since: Timestamp) -> laravel::Result<Vec<Timestamp>> {
    let delivered = among(projects, &[RunStatus::Delivered]).select_column(AgentRun::id);
    let mut done: Vec<Timestamp> = RunEvent::query()
        .filter(
            RunEvent::agent_run_id.is_in(delivered) & RunEvent::kind.eq("delivered") & RunEvent::created_at.ge(since),
        )
        .pluck(RunEvent::created_at)
        .await?
        .into_iter()
        .flatten()
        .collect();
    done.extend(ended(projects, &[RunStatus::Completed], since).await?);
    Ok(done)
}

/// When something last happened in each of `runs`, by their journals.
pub async fn last_happened(runs: &[AgentRun]) -> laravel::Result<BTreeMap<u64, Timestamp>> {
    #[derive(db::FromRow)]
    struct Last {
        agent_run_id: u64,
        at: Option<Timestamp>,
    }
    let ids: Vec<u64> = runs.iter().map(|run| run.id).collect();
    let events: Vec<Last> = db::table("run_events")
        .filter(col("agent_run_id").is_in(ids))
        .select(("agent_run_id", col("created_at").max().alias("at")))
        .group_by(["agent_run_id"])
        .get()
        .await?;
    let mut last: BTreeMap<u64, Timestamp> = runs.iter().map(|run| (run.id, run.created_at)).collect();
    last.extend(
        events
            .into_iter()
            .filter_map(|event| Some((event.agent_run_id, event.at?))),
    );
    Ok(last)
}

async fn ended(projects: &[u64], statuses: &[RunStatus], since: Timestamp) -> laravel::Result<Vec<Timestamp>> {
    among(projects, statuses)
        .filter(AgentRun::updated_at.ge(since))
        .pluck(AgentRun::updated_at)
        .await
}
