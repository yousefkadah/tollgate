//! How far the required checks of a run are while they run, for whoever waits for them. It is
//! kept in the cache, since it is worth nothing once they are done: what they said is in their
//! report, which alone decides anything.

use std::collections::BTreeMap;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use laravel::cache;
use laravel::task;
use laravel::time::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use tollgate_core::verify::Checks;

use crate::actions::rules;
use crate::models::{AgentRun, JobKind, JobStatus, RunStatus, Worker, WorkerJob};

/// How often the checks are looked at while they run, and how often that is told when nothing
/// changed.
const LOOKS: Duration = Duration::from_secs(1);
const TELLS: Duration = Duration::from_secs(10);

/// How long nothing is heard before the page says so, and how long a check counts on without.
const SILENT_SECONDS: u64 = 60;
const COUNTS_ON_SECONDS: u64 = 15;

/// The least time a computer was away for that counts as sleep.
const SLEPT: Duration = Duration::from_secs(60);

/// How many of the last runs say how long each check takes.
const MEASURED: u64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Waiting,
    Running,
    Passed,
    Failed,
}

/// What the program that runs the checks last told.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Kept {
    pub heard_at: Timestamp,
    /// How long the computer slept since the checks began.
    pub asleep_ms: u64,
    pub checks: Vec<KeptCheck>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptCheck {
    pub name: String,
    pub state: State,
    /// How long it took, or ran so far. The time the computer slept doesn't count.
    pub took_ms: Option<u64>,
    /// How long it usually takes to pass here, if it ever did.
    pub usually_ms: Option<u64>,
}

/// How far they are, as pages show it.
#[derive(Debug, Serialize)]
pub struct Checking {
    pub checks: Vec<Check>,
    /// How many are done, whether they passed or failed.
    pub done: usize,
    /// About how long all of them still take. `None` when nobody can know: one never passed here
    /// before, or takes longer than it ever should.
    pub left_seconds: Option<u64>,
    /// How long nothing was heard from them, once that is longer than it should be.
    pub silent_seconds: Option<u64>,
    /// How long the computer slept meanwhile, which stopped them.
    pub asleep_seconds: u64,
    /// The worker that has them, if not this computer.
    pub worker: Option<OnWorker>,
}

#[derive(Debug, Serialize)]
pub struct Check {
    pub name: String,
    pub state: State,
    pub seconds: Option<u64>,
    pub usually_seconds: Option<u64>,
    /// Whether it runs much longer than it usually does.
    pub late: bool,
}

/// A worker says when it is done, and not how far it is.
#[derive(Debug, Serialize)]
pub struct OnWorker {
    /// Its name, once one took them.
    pub name: Option<String>,
    pub seconds: Option<u64>,
}

impl Checking {
    /// The check that runs now.
    pub fn now(&self) -> Option<&Check> {
        self.checks.iter().find(|check| check.state == State::Running)
    }

    /// The same in a line, for a terminal.
    pub fn says(&self) -> String {
        let Some(now) = self.now() else {
            return "The checks are getting ready…".into();
        };
        let which = format!("Check {} of {} runs: {}.", self.done + 1, self.checks.len(), now.name);
        match self.left_seconds {
            Some(left) => format!("{which} About {} left.", lasting(left)),
            None if now.late => format!("{which} It takes longer than usual."),
            None => which,
        }
    }
}

/// A length of time in the fewest words, such as `4 min` or `2 h 10 min`.
fn lasting(seconds: u64) -> String {
    match (seconds + 30) / 60 {
        0 => "a few seconds".into(),
        minutes if minutes < 60 => format!("{minutes} min"),
        minutes if minutes % 60 == 0 => format!("{} h", minutes / 60),
        minutes => format!("{} h {} min", minutes / 60, minutes % 60),
    }
}

/// How far the checks of `run` are, while they run.
pub async fn of(run: &AgentRun) -> laravel::Result<Option<Checking>> {
    if run.status != RunStatus::Running {
        return Ok(None);
    }
    if let Some(kept) = cache::get::<Kept>(&key(run.id)).await? {
        return Ok(Some(shown(kept)));
    }
    let open = [JobStatus::Queued, JobStatus::Claimed];
    let job = WorkerJob::first_where(
        WorkerJob::agent_run_id.eq(run.id) & WorkerJob::kind.eq(JobKind::Checks) & WorkerJob::status.is_in(open),
    )
    .await?;
    match job {
        Some(job) => on_worker(run, &job).await.map(Some),
        None => Ok(None),
    }
}

fn shown(kept: Kept) -> Checking {
    let quiet = since(kept.heard_at);
    let checks: Vec<Check> = kept
        .checks
        .into_iter()
        .map(|check| {
            let running = check.state == State::Running;
            let seconds = check
                .took_ms
                .map(|took| took / 1000 + if running { quiet.min(COUNTS_ON_SECONDS) } else { 0 });
            let usually_seconds = check.usually_ms.map(|usually| usually / 1000);
            let late = running
                && usually_seconds
                    .zip(seconds)
                    .is_some_and(|(usually, seconds)| seconds > (usually * 2).max(usually + 60));
            Check {
                name: check.name,
                state: check.state,
                seconds,
                usually_seconds,
                late,
            }
        })
        .collect();
    let left_seconds = checks
        .iter()
        .map(|check| match check.state {
            State::Passed | State::Failed => Some(0),
            State::Waiting => check.usually_seconds,
            State::Running if check.late => None,
            State::Running => Some(check.usually_seconds?.saturating_sub(check.seconds.unwrap_or(0))),
        })
        .sum();
    Checking {
        done: checks
            .iter()
            .filter(|check| matches!(check.state, State::Passed | State::Failed))
            .count(),
        checks,
        left_seconds,
        silent_seconds: (quiet >= SILENT_SECONDS).then_some(quiet),
        asleep_seconds: kept.asleep_ms / 1000,
        worker: None,
    }
}

/// The checks that a worker has or will take, by the clock.
async fn on_worker(run: &AgentRun, job: &WorkerJob) -> laravel::Result<Checking> {
    let checks = kept_checks(run, &rules::for_run(run).await?.checks).await?;
    let taken = job.claimed_at.map(since);
    let all: Option<u64> = checks.iter().map(|check| check.usually_ms).sum();
    let name = match job.worker_id {
        Some(id) => Worker::find(id).await?.map(|worker| worker.name),
        None => None,
    };
    Ok(Checking {
        checks: checks
            .into_iter()
            .map(|check| Check {
                name: check.name,
                state: State::Waiting,
                seconds: None,
                usually_seconds: check.usually_ms.map(|usually| usually / 1000),
                late: false,
            })
            .collect(),
        done: 0,
        left_seconds: taken.zip(all).and_then(|(taken, all)| (all / 1000).checked_sub(taken)),
        silent_seconds: None,
        asleep_seconds: 0,
        worker: Some(OnWorker { name, seconds: taken }),
    })
}

fn since(at: Timestamp) -> u64 {
    let now = laravel::now().timestamp().as_second();
    u64::try_from(now - at.as_second()).unwrap_or(0)
}

/// `checks` before any of them ran, each with how long it usually takes to pass in the run's
/// project: the middle one of the last runs that ran the same command.
async fn kept_checks(run: &AgentRun, checks: &Checks) -> laravel::Result<Vec<KeptCheck>> {
    let reports = AgentRun::query()
        .filter(AgentRun::project_id.eq(run.project_id) & AgentRun::report.is_not_null())
        .latest(AgentRun::id)
        .limit(MEASURED)
        .pluck(AgentRun::report)
        .await?;
    let mut took: BTreeMap<(&str, &[String]), Vec<u64>> = BTreeMap::new();
    for check in reports.iter().flatten().flat_map(|report| &report.checks) {
        // One that failed may have stopped early.
        if check.passed {
            let times = took.entry((&check.name, &check.command)).or_default();
            times.push(check.duration_ms);
        }
    }
    Ok(checks
        .iter()
        .map(|check| KeptCheck {
            name: check.name.clone(),
            state: State::Waiting,
            took_ms: None,
            usually_ms: took.get_mut(&(check.name.as_str(), &check.command[..])).map(|times| {
                times.sort_unstable();
                times[times.len() / 2]
            }),
        })
        .collect())
}

/// Where the sandbox marks each check as it begins and ends.
pub struct Board {
    run_id: u64,
    began: (Timestamp, Instant),
    checks: Mutex<Vec<Marked>>,
}

struct Marked {
    check: KeptCheck,
    command: Vec<String>,
    since: Option<Instant>,
}

impl Board {
    pub async fn of(run: &AgentRun, checks: &Checks) -> laravel::Result<Arc<Board>> {
        let commands = checks.iter().map(|check| check.command.clone());
        let marked = kept_checks(run, checks).await?.into_iter().zip(commands);
        Ok(Arc::new(Board {
            run_id: run.id,
            began: (Timestamp::now(), Instant::now()),
            checks: Mutex::new(
                marked
                    .map(|(check, command)| Marked {
                        check,
                        command,
                        since: None,
                    })
                    .collect(),
            ),
        }))
    }

    fn checks(&self) -> MutexGuard<'_, Vec<Marked>> {
        self.checks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The first check that waits with `command` begins.
    pub fn begins(&self, command: &[String]) {
        let mut checks = self.checks();
        let next = checks
            .iter_mut()
            .find(|marked| marked.check.state == State::Waiting && marked.command == command);
        if let Some(marked) = next {
            marked.check.state = State::Running;
            marked.since = Some(Instant::now());
        }
    }

    /// The check that runs is done.
    pub fn ends(&self, passed: bool) {
        for marked in self.checks().iter_mut() {
            if let Some(since) = marked.since.take() {
                marked.check.state = if passed { State::Passed } else { State::Failed };
                marked.check.took_ms = Some(millis(since.elapsed()));
            }
        }
    }

    fn told(&self) -> Kept {
        let (at, since) = self.began;
        let passed = Timestamp::now().as_millisecond() - at.as_millisecond();
        let passed = Duration::from_millis(u64::try_from(passed).unwrap_or(0));
        Kept {
            heard_at: laravel::now().timestamp(),
            asleep_ms: millis(asleep(passed, since.elapsed())),
            checks: self
                .checks()
                .iter()
                .map(|marked| KeptCheck {
                    took_ms: marked
                        .since
                        .map_or(marked.check.took_ms, |since| Some(millis(since.elapsed()))),
                    ..marked.check.clone()
                })
                .collect(),
        }
    }

    fn states(&self) -> Vec<State> {
        self.checks().iter().map(|marked| marked.check.state).collect()
    }
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// How long the computer slept, of the time that `passed`. A program's own clock, which counted
/// `awake`, stands still meanwhile.
pub fn asleep(passed: Duration, awake: Duration) -> Duration {
    let away = passed.saturating_sub(awake);
    if away < SLEPT { Duration::ZERO } else { away }
}

/// Waits for `working`, the checks that `board` watches, and tells how far they are.
pub async fn followed<T>(board: &Board, working: impl Future<Output = T>) -> T {
    let mut working = pin!(working);
    let mut told: Option<(Vec<State>, Instant)> = None;
    loop {
        let states = board.states();
        if told
            .as_ref()
            .is_none_or(|(before, at)| *before != states || at.elapsed() >= TELLS)
        {
            // Whoever waits sees less without it. The checks don't need it.
            if let Err(error) = keep(board.run_id, &board.told()).await {
                tracing::warn!(%error, run = board.run_id, "could not tell how far the checks are");
            }
            told = Some((states, Instant::now()));
        }
        task::select! {
            done = &mut working => {
                if let Err(error) = cache::forget(&key(board.run_id)).await {
                    tracing::warn!(%error, run = board.run_id, "could not forget how far the checks were");
                }
                return done;
            }
            () = task::sleep(LOOKS) => {}
        }
    }
}

pub async fn keep(run_id: u64, kept: &Kept) -> laravel::Result<()> {
    cache::put(&key(run_id), kept, 1.day()).await
}

fn key(run_id: u64) -> String {
    format!("tollgate:checking:{run_id}")
}
