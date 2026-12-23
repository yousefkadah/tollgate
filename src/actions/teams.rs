//! A team of agents on one task. The run's own agent leads: it reads the code and plans the
//! parts. Each part is a run of its own, with a sandbox, a budget and a journal, that ends
//! after its scope check. What the parts made is joined step by step, and the run goes on
//! with the joined tree as if one agent had made it: one scope check, one set of checks, one
//! approval.
//!
//! A test writer is such a part too. It goes before all the others, and may write nothing but
//! tests, which none of the others may touch. With one agent for the code there is no lead,
//! since there is nothing to plan. What it wrote is tried on the source without the code, for
//! whoever reads the change to see what the tests ask for.
//!
//! The trust core reads the plan, narrows each part to its paths and joins the parts. This
//! only calls it, and keeps what it said.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::task;
use laravel::validation::invalid;
use laravel::workflow::{self, Token};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tollgate_core::rules::{EffectiveScope, Mode};
use tollgate_core::scope;
use tollgate_core::seal::Seal;
use tollgate_core::team::{self, Done, Part, Plan};
use tollgate_core::test_writer::{self, Alone, Side, TestPlaces};
use tollgate_core::verify::Report;

use crate::actions::rules::{self, Rules};
use crate::actions::runs::{self, RunDirs, Sealed};
use crate::actions::{journal, notifications, plans, waiting};
use crate::models::{
    AgentRun, AgentRunPolicy, JobKind, JobStatus, RunEvent, RunMode, RunStatus, StoredPlan, TeamPlan, User, WorkerJob,
};
use crate::workers::{JobDone, coordinator};

/// The step a test writer works in. It is there alone.
pub const TESTS_STEP: u32 = 1;

/// What whoever starts a run asks of its team.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wanted {
    /// Whether they read the plan before anyone starts.
    pub see_first: bool,
}

/// What the lead's work came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Led {
    /// The run ended.
    Over,
    /// A person reads the plan first.
    Waits,
    /// The team starts at once.
    Starts,
}

/// What a person does with a plan that waits for them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    AsPlanned,
    /// One agent does the whole task.
    Alone,
    Changed(StoredPlan),
}

/// Wakes a run whose plan a person started.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Started {
    pub by: u64,
}

/// The token a run waits on until a person starts its plan.
pub fn plan_token(run_id: u64) -> Token<Started> {
    Token::new(format!("agent-runs.{run_id}.team-plan"))
}

/// The token a run hears on that one of its parts' jobs is done. One for all of them, so the
/// run can claim it when it starts, before it knows its parts.
pub fn parts_token(run_id: u64) -> Token<JobDone> {
    Token::new(format!("agent-runs.{run_id}.team-jobs"))
}

/// The plan of the run `run_id`, if several agents share its task.
pub async fn of(run_id: u64) -> laravel::Result<Option<TeamPlan>> {
    TeamPlan::first_where(TeamPlan::agent_run_id.eq(run_id)).await
}

async fn expect(run_id: u64) -> laravel::Result<TeamPlan> {
    of(run_id)
        .await?
        .ok_or_else(|| laravel::Error::msg(format!("run {run_id} has no team")))
}

/// The runs that each do a part of `run_id`'s task, in the plan's order.
pub async fn parts(run_id: u64) -> laravel::Result<Vec<AgentRun>> {
    AgentRun::query()
        .filter(AgentRun::team_run_id.eq(run_id))
        .order_by(AgentRun::team_part.asc())
        .get()
        .await
}

/// Refuses a team the rules don't allow, or one with nothing to share.
pub fn may_start(rules: &Rules, mode: RunMode) -> laravel::Result<()> {
    if !mode.core().verifies() {
        return Err(laravel::abort_with(
            422,
            "A team makes a change together, so it can’t only analyze.",
        ));
    }
    if rules.team_size < 2 {
        return Err(laravel::abort_with(422, "The rules let only one agent work on a task."));
    }
    Ok(())
}

/// Refuses a test writer whose tests the rules would refuse, or one with nothing to test.
pub fn may_write_tests(rules: &Rules, mode: RunMode) -> laravel::Result<()> {
    if !mode.core().verifies() {
        return Err(laravel::abort_with(
            422,
            "A run that only analyzes makes no change, so there are no tests to write for it.",
        ));
    }
    match rules.test_writer_refusal() {
        Some(refusal) => Err(laravel::abort_with(422, refusal)),
        None => Ok(()),
    }
}

/// Keeps what was asked of `run`'s team, before the run starts. Without a lead the plan is
/// there already: someone writes the tests, unless `tests_from` did, and someone the code.
pub async fn prepare(
    run: &AgentRun,
    rules: &Rules,
    wanted: Option<Wanted>,
    tests_from: Option<u64>,
) -> laravel::Result<()> {
    let plan = wanted.is_none().then(|| with_tests(Plan::alone(), run, rules));
    create!(TeamPlan {
        agent_run_id: run.id,
        see_first: wanted.is_some_and(|wanted| wanted.see_first),
        started_at: plan.is_some().then(laravel::now),
        plan: plan.as_ref().map(|plan| laravel::db::Json(StoredPlan::from(plan))),
        tests_run_id: tests_from,
    })
    .await
    .map(drop)
}

/// `plan`, with the test writer before it if `run` has one.
fn with_tests(plan: Plan, run: &AgentRun, rules: &Rules) -> Plan {
    match test_places(run, rules) {
        Some(places) => plan.after_tests(places),
        None => plan,
    }
}

/// Where `run`'s test writer writes, if it has one.
fn test_places<'a>(run: &AgentRun, rules: &'a Rules) -> Option<&'a TestPlaces> {
    run.tests_first.then_some(&rules.tests)
}

/// What the plan of `run` is read under: what the rules allow whoever writes its code.
fn planned_under(run: &AgentRun, rules: &Rules) -> EffectiveScope {
    match run.tests_first {
        true => rules.coder(),
        false => rules.scope.clone(),
    }
}

/// The part `run` does, read again from its team's plan. `rules` are the whole run's.
pub async fn part_of(run: &AgentRun, rules: &Rules) -> laravel::Result<Option<Part>> {
    let (Some(team), Some(index)) = (run.team_run_id, run.team_part) else {
        return Ok(None);
    };
    let plan = started_plan(&expect(team).await?, run, rules)?;
    usize::try_from(index)
        .ok()
        .and_then(|index| plan.parts().get(index).cloned())
        .map(Some)
        .ok_or_else(|| laravel::Error::msg(format!("run {} does a part its team's plan doesn't have", run.id)))
}

fn started_plan(team: &TeamPlan, run: &AgentRun, rules: &Rules) -> laravel::Result<Plan> {
    team.plan
        .as_ref()
        .ok_or_else(|| laravel::Error::msg("the team has no plan"))?
        .started(&planned_under(run, rules), test_places(run, rules))
}

/// The paths of `tree` that `run`'s agent may only read: all of them for a lead, everything
/// outside its part for an agent of a team, and what the rules protect for any other.
pub async fn read_only(run: &AgentRun, rules: &Rules, tree: PathBuf) -> laravel::Result<Vec<String>> {
    let mode = if run.team { Mode::Analyze } else { run.mode.core() };
    let (part, scope) = (rules.part.clone(), rules.scope.clone());
    Ok(task::spawn_blocking(move || match part {
        Some(part) => part.read_only(&scope, &tree),
        None => scope::read_only_paths(mode, &scope, &tree),
    })
    .await??)
}

/// What the lead of `run` is asked, for the task its team shares.
pub fn lead_task(run: &AgentRun, task: &str, rules: &Rules) -> String {
    team::plan_task(
        task,
        &planned_under(run, rules),
        rules.team_size,
        test_places(run, rules),
    )
}

/// Keeps what the lead answered.
pub(crate) async fn answered(run: &AgentRun, answer: Option<&str>) -> laravel::Result<()> {
    update!(TeamPlan::query().filter(TeamPlan::agent_run_id.eq(run.id)) {
        answer: answer.map(str::to_string),
    })
    .await
    .map(drop)
}

/// Whether nobody sits beside `run`'s agent, even on their own computer: it is one of several
/// that write code, or it writes the tests.
pub async fn unattended(run: &AgentRun) -> laravel::Result<bool> {
    let Some(team) = run.team_run_id else { return Ok(false) };
    let Some(plan) = expect(team).await?.plan else {
        return Ok(false);
    };
    let writes_tests = place_of(run)
        .and_then(|place| plan.parts.get(place))
        .is_some_and(|part| part.tests);
    Ok(writes_tests || plan.parts.iter().filter(|part| !part.tests).count() > 1)
}

/// Where the plan is, if the lead's step had already got that far when the server went away.
async fn led(run_id: u64) -> laravel::Result<Option<Led>> {
    let run = AgentRun::find_or_fail(run_id).await?;
    let team = expect(run_id).await?;
    Ok(match (run.status, team.started_at.is_some()) {
        (RunStatus::Running, true) if !team.see_first => Some(Led::Starts),
        (RunStatus::Running, true) | (RunStatus::AwaitingPlan, _) => Some(Led::Waits),
        _ => None,
    })
}

/// Has the lead plan here.
pub async fn lead(run_id: u64) -> laravel::Result<Led> {
    if let Some(led) = led(run_id).await? {
        return Ok(led);
    }
    if !runs::run_agent(run_id).await? {
        return Ok(Led::Over);
    }
    read_plan(run_id).await
}

/// The same, once a worker or the person's own computer did.
pub async fn finish_lead(run_id: u64, job_id: u64) -> laravel::Result<Led> {
    if let Some(led) = led(run_id).await? {
        return Ok(led);
    }
    if !coordinator::finish_agent(run_id, job_id).await? {
        return Ok(Led::Over);
    }
    read_plan(run_id).await
}

/// Reads the plan in the lead's answer, and starts it or has a person read it first. Nothing
/// else of the lead's work is kept.
async fn read_plan(run_id: u64) -> laravel::Result<Led> {
    if runs::is_over(run_id).await? {
        return Ok(Led::Over);
    }
    let run = AgentRun::find_or_fail(run_id).await?;
    let mut team = expect(run_id).await?;
    let rules = rules::for_run(&run).await?;
    let work = RunDirs::of(run_id).work;
    task::spawn_blocking(move || runs::remove(&work)).await??;

    let read = Plan::read(
        team.answer.as_deref().unwrap_or_default(),
        &planned_under(&run, &rules),
        rules.team_size,
    )
    .map(|plan| with_tests(plan, &run, &rules));
    match &read {
        Ok(plan) => {
            let said = json!({ "plan": plan.hash().to_hex(), "parts": plan.parts().len(), "steps": plan.steps() });
            journal::record(&run, "team.planned", said).await?;
        }
        Err(why) => journal::record(&run, "team.unplanned", json!({ "reason": why }))
            .await
            .map(drop)?,
    }
    update!(team {
        plan: read.as_ref().ok().map(|plan| laravel::db::Json(StoredPlan::from(plan))),
        failure: read.as_ref().err().cloned(),
    })
    .await?;

    if !team.see_first {
        // Nobody waits to be asked, and one agent can always do the task.
        let plan = read.unwrap_or_else(|_| with_tests(Plan::alone(), &run, &rules));
        set_off(&run, team, &plan, None, false).await?;
        return Ok(Led::Starts);
    }
    let going = AgentRun::query().filter(AgentRun::id.eq(run_id) & AgentRun::status.eq(RunStatus::Running));
    if update!(going {
        status: RunStatus::AwaitingPlan
    })
    .await?
        == 0
    {
        return Ok(Led::Over);
    }
    notifications::plan_waiting(&run).await;
    Ok(Led::Waits)
}

/// Starts the team of `run`, whose plan waits for a person. Callers authorize. The trust core
/// holds a changed plan to what it holds the lead's to.
pub async fn begin(run: &AgentRun, by: &User, choice: Choice) -> laravel::Result<()> {
    let gone = || laravel::abort_with(409, "This plan is not waiting for anyone any more.");
    if run.status != RunStatus::AwaitingPlan {
        return Err(gone());
    }
    let team = expect(run.id).await?;
    let rules = rules::for_run(run).await?;
    let planned = team.plan.as_ref().map(|plan| plan.0.clone());
    let read = |plan: &StoredPlan| plan.read(&planned_under(run, &rules), rules.team_size, test_places(run, &rules));
    let read = match (choice, &planned) {
        (Choice::Alone, _) => Ok(with_tests(Plan::alone(), run, &rules)),
        (Choice::Changed(plan), _) => read(&plan),
        (Choice::AsPlanned, Some(plan)) => read(plan),
        (Choice::AsPlanned, None) => Err("there is none to start".into()),
    };
    let plan = match read {
        Ok(plan) => plan,
        Err(why) => invalid!(plan => format!("This plan can’t start: {why}.")),
    };
    let going = AgentRun::query().filter(AgentRun::id.eq(run.id) & AgentRun::status.eq(RunStatus::AwaitingPlan));
    if update!(going {
        status: RunStatus::Running
    })
    .await?
        == 0
    {
        return Err(gone());
    }
    let changed = planned.as_ref() != Some(&StoredPlan::from(&plan));
    let begun = async {
        set_off(run, team, &plan, Some(by), changed).await?;
        let (id, started) = (run.id, Started { by: by.id });
        let wake = async move { workflow::resume(plan_token(id), started).await.map(drop) };
        // The `sync` queue runs the whole team right here, and nobody's browser waits that long.
        if laravel::config().queue.default == "sync" && !run.on_own_computer() {
            return task::background(wake);
        }
        wake.await
    };
    if let Err(error) = begun.await {
        // Nobody was woken, so the plan can be started again.
        let stuck = AgentRun::query().filter(AgentRun::id.eq(run.id) & AgentRun::status.eq(RunStatus::Running));
        update!(stuck {
            status: RunStatus::AwaitingPlan
        })
        .await?;
        return Err(error);
    }
    Ok(())
}

async fn set_off(
    run: &AgentRun,
    mut team: TeamPlan,
    plan: &Plan,
    by: Option<&User>,
    changed: bool,
) -> laravel::Result<()> {
    let stored = StoredPlan::from(plan);
    let who: Vec<_> = stored
        .parts
        .iter()
        .map(|part| json!({ "title": part.title, "paths": part.paths, "step": part.step }))
        .collect();
    update!(team {
        plan: Some(laravel::db::Json(stored)),
        changed,
        started_by_id: by.map(|by| by.id),
        started_at: Some(laravel::now()),
    })
    .await?;
    journal::record(
        run,
        "team.started",
        json!({
            "by": by.map(|by| format!("user:{}", by.id)),
            "plan": plan.hash().to_hex(),
            "changed": changed,
            "parts": who,
        }),
    )
    .await
    .map(drop)
}

/// How many steps the team that started takes.
pub async fn steps(run_id: u64) -> laravel::Result<u32> {
    let run = AgentRun::find_or_fail(run_id).await?;
    let rules = rules::for_run(&run).await?;
    Ok(started_plan(&expect(run_id).await?, &run, &rules)?.steps())
}

/// Makes the runs of the parts in `step`, each with a sealed copy of what the team made so
/// far. With `elsewhere`, each waits as a job for whoever runs it, and the jobs are returned;
/// without, their runs are. Nothing is returned once the team's run is over. A step that was
/// cut short and runs again goes on with the parts it had made.
pub async fn open_step(run_id: u64, step: u32, elsewhere: Option<JobKind>) -> laravel::Result<Vec<u64>> {
    let opened = open_parts(run_id, step, elsewhere).await;
    // Whoever stopped the team meanwhile ended only the parts there were then.
    if runs::is_over(run_id).await? {
        run_ended(&AgentRun::find_or_fail(run_id).await?).await?;
        return Ok(Vec::new());
    }
    opened
}

async fn open_parts(run_id: u64, step: u32, elsewhere: Option<JobKind>) -> laravel::Result<Vec<u64>> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let team = expect(run_id).await?;
    let rules = rules::for_run(&run).await?;
    let plan = started_plan(&team, &run, &rules)?;
    let children = parts(run_id).await?;
    let kept = kept_tests(&team).await?;
    let said: Vec<(usize, &str)> = children
        .iter()
        .chain(&kept)
        .filter_map(|child| Some((place_of(child)?, child.findings.as_deref()?)))
        .collect();
    let (dirs, sealed) = so_far(&run, &team)?;
    // Only a test writer and one agent for the code go on from an earlier attempt.
    let previous = match run.previous_run_id.filter(|_| run.carries_on && run.tests_first) {
        Some(previous) => Some(AgentRun::find_or_fail(previous).await?),
        None => None,
    };

    let mut opened = Vec::new();
    for (index, part) in plan.in_step(step) {
        if runs::is_over(run_id).await? {
            break;
        }
        if part.writes_tests() && kept.is_some() {
            continue;
        }
        let side = match part.writes_tests() {
            true => Side::Tests,
            false => Side::Code,
        };
        let before = previous.as_ref().filter(|previous| {
            let mut changed = previous.changes.iter().flat_map(|changes| changes.iter());
            changed.any(|change| rules.tests.side(&change.path) == side)
        });
        let child = match children.iter().find(|child| place_of(child) == Some(index)) {
            Some(child) => {
                // Its job is queued once its source is laid out, and someone may be at work on it.
                if let Some(kind) = elsewhere
                    && let Some(job) =
                        WorkerJob::first_where(WorkerJob::agent_run_id.eq(child.id) & WorkerJob::kind.eq(kind)).await?
                {
                    opened.push(job.id);
                    continue;
                }
                child.clone()
            }
            None => {
                let task = match side {
                    Side::Tests => test_writer::writer_task(
                        &runs::task_with_notes(&run),
                        &rules.tests,
                        &rules.scope,
                        &rules.checks,
                        before.is_some(),
                    ),
                    Side::Code => team::part_task(&runs::coding_task(&run).await?, &plan, index, &said)
                        .ok_or_else(|| laravel::Error::msg("the plan lost a part"))?,
                };
                let recorded = runs::record_part(&run, &rules, index, task, &sealed.hash, before.is_some());
                match Box::pin(recorded).await {
                    Ok(child) => child,
                    Err(error) => {
                        let failure = format!("The part “{}” could not start: {error}", part.title());
                        runs::end(&mut run, RunStatus::Failed, &failure).await?;
                        return Ok(Vec::new());
                    }
                }
            }
        };
        let (from, sealed) = (dirs.clone(), sealed.clone());
        let own = RunDirs::of(child.id);
        let before = match before {
            Some(previous) => Some((runs::stored_patch(previous)?, runs::sealed(&run)?, rules.tests.clone())),
            None => None,
        };
        let source = RunDirs::of(run.id);
        task::spawn_blocking(move || -> laravel::Result<()> {
            runs::fresh(&own.root)?;
            let base = runs::load_seal(&from, &sealed)?;
            base.restore(&own.sealed)?;
            if let Some((change, sealed, places)) = before {
                let source = runs::load_seal(&source, &sealed)?;
                let carried = test_writer::carried(&source, &change, &base, &places, side, &own.scratch)?;
                own.carry(&carried)?;
            }
            Ok(())
        })
        .await??;
        opened.push(match elsewhere {
            Some(kind) => coordinator::queue(child.id, kind).await?,
            None => child.id,
        });
    }
    Ok(opened)
}

/// Which part of its team's plan `child` does.
fn place_of(child: &AgentRun) -> Option<usize> {
    child.team_part.and_then(|place| usize::try_from(place).ok())
}

/// The tree the team has made so far, which its next step starts from: the source, or what
/// the last step's parts were joined into.
fn so_far(run: &AgentRun, team: &TeamPlan) -> laravel::Result<(RunDirs, Sealed)> {
    let dirs = RunDirs::of(run.id);
    let sealed = runs::sealed(run)?;
    Ok(match &team.tree_hash {
        None => (dirs, sealed),
        Some(hash) => (
            RunDirs {
                sealed: joined_tree(&dirs, team.joined_steps),
                ..dirs
            },
            Sealed {
                hash: hash.clone(),
                ..sealed
            },
        ),
    })
}

fn joined_tree(dirs: &RunDirs, step: i32) -> PathBuf {
    dirs.root.join(format!("joined-{step}"))
}

/// Does something once nobody holds it any more.
struct AtLast<F: Fn()>(F);

impl<F: Fn()> Drop for AtLast<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// Has the agents of `children`, the parts of one step of `run_id`, work here at the same
/// time. With `tries_tests`, the tests are tried without their code meanwhile.
pub async fn work(run_id: u64, children: Vec<u64>, tries_tests: bool) -> laravel::Result<()> {
    let tried = tries_tests.then(|| task::spawn(try_tests(run_id)));
    let agents = children.into_iter().map(|id| {
        task::spawn(async move {
            let worked = async { Ok(runs::run_agent(id).await? && runs::inspect(id).await?) };
            if let Err(error) = worked.await {
                let error: laravel::Error = error;
                runs::fail(id, &error.to_string()).await?;
            }
            part_over(id).await
        })
    });
    let agents: Vec<_> = agents.collect();
    // If this step is cut short it runs again, and two agents would share a folder.
    let handles: Vec<_> = agents
        .iter()
        .map(|agent| agent.abort_handle())
        .chain(tried.iter().map(|tried| tried.abort_handle()))
        .collect();
    let _let_go = AtLast(move || handles.iter().for_each(|agent| agent.abort()));
    for agent in agents {
        agent.await??;
    }
    match tried {
        Some(tried) => tried.await?,
        None => Ok(()),
    }
}

/// The run whose tests `team` keeps from an earlier attempt, if it does.
async fn kept_tests(team: &TeamPlan) -> laravel::Result<Option<AgentRun>> {
    match team.tests_run_id {
        Some(id) => AgentRun::find_or_fail(id).await.map(Some),
        None => Ok(None),
    }
}

/// The run that wrote the tests of `run`: a part of it, or one of an earlier attempt.
async fn tests_part(run: &AgentRun) -> laravel::Result<Option<AgentRun>> {
    if !run.tests_first {
        return Ok(None);
    }
    match kept_tests(&expect(run.id).await?).await? {
        Some(kept) => Ok(Some(kept)),
        // It goes before every other part.
        None => AgentRun::first_where(AgentRun::team_run_id.eq(run.id) & AgentRun::team_part.eq(0)).await,
    }
}

/// The run whose tests the attempt after `run` keeps, if it had some that a test writer may
/// have written under `rules`, the ones in force now.
pub(crate) async fn tests_of(run: &AgentRun, rules: &Rules) -> laravel::Result<Option<u64>> {
    let Some(tests) = tests_part(run).await? else {
        return Ok(None);
    };
    if tests.status != RunStatus::Completed {
        return Ok(None);
    }
    let allowed = scope::check(&rules.writer(), &rules::stored_changes(&tests)?).passed();
    Ok(allowed.then_some(tests.id))
}

/// The tests of `run_id` that nobody has tried yet, if its test writer wrote any.
async fn untried_tests(run: &AgentRun) -> laravel::Result<Option<AgentRun>> {
    Ok(tests_part(run).await?.filter(|tests| {
        let wrote = tests.changes.as_ref().is_some_and(|changes| !changes.is_empty());
        tests.team_run_id == Some(run.id) && tests.status == RunStatus::Completed && wrote && tests.report.is_none()
    }))
}

/// Runs the required checks here on the source with only the new tests in it, and keeps what
/// they said. It is there to read: no run stops, or waits longer, because it couldn't be done.
pub async fn try_tests(run_id: u64) -> laravel::Result<()> {
    let run = AgentRun::find_or_fail(run_id).await?;
    let Some(mut tests) = untried_tests(&run).await? else {
        return Ok(());
    };
    let report = match runs::check_tests_alone(&run, &tests).await {
        Ok(report) => report,
        Err(error) => Err(error.to_string()),
    };
    keep_trial(&run, &mut tests, report).await
}

/// The same, on the computer of whoever writes the code meanwhile. The `sync` queue would have
/// them wait for it.
pub async fn try_tests_aside(run_id: u64) -> laravel::Result<()> {
    match laravel::config().queue.default == "sync" {
        true => task::background(try_tests(run_id)),
        false => try_tests(run_id).await,
    }
}

/// The same, as a job for a worker. Returns the job, if there is anything to try.
pub async fn queue_trial(run_id: u64) -> laravel::Result<Option<u64>> {
    let run = AgentRun::find_or_fail(run_id).await?;
    match untried_tests(&run).await? {
        Some(tests) if !runs::is_over(run_id).await? => coordinator::queue(tests.id, JobKind::Checks).await.map(Some),
        _ => Ok(None),
    }
}

async fn keep_trial(run: &AgentRun, tests: &mut AgentRun, report: Result<Report, String>) -> laravel::Result<()> {
    // Whatever it left on disk after the run ended goes too.
    if runs::is_over(run.id).await? {
        return Ok(());
    }
    let kept = match report {
        Ok(report) => runs::keep_tests_alone(run, tests, &report).await?.map(|()| report),
        Err(why) => Err(why),
    };
    let (kind, entry) = match kept {
        Ok(report) => (
            "tests.tried",
            json!({
                "run": tests.id,
                "report": tests.report_hash,
                "isolated": report.isolated,
                "failed": match test_writer::alone(&report) {
                    Alone::Asks(checks) => checks,
                    Alone::Nothing | Alone::Unclear => Vec::new(),
                },
            }),
        ),
        Err(why) => ("tests.untried", json!({ "run": tests.id, "reason": why })),
    };
    journal::record(run, kind, entry).await.map(drop)
}

/// Takes back a part whose agent worked elsewhere, or what a worker's checks said of the
/// tests alone. Returns whether the team goes on.
pub async fn finish_part(job_id: u64) -> laravel::Result<bool> {
    let job = WorkerJob::find_or_fail(job_id).await?;
    let child = job.agent_run_id;
    if job.kind == JobKind::Checks {
        let report = coordinator::finish_trial(job_id).await?;
        let mut tests = AgentRun::find_or_fail(child).await?;
        if let Some(team) = tests.team_run_id {
            keep_trial(&AgentRun::find_or_fail(team).await?, &mut tests, report).await?;
        }
        return part_over(child).await;
    }
    if coordinator::finish_agent(child, job_id).await? {
        runs::inspect(child).await?;
    }
    part_over(child).await
}

/// Ends the team because nobody ran the agents of `jobs` in time. Returns whether it goes on
/// after all: every answer may have come in at the last moment.
pub async fn out_of_time(jobs: Vec<u64>) -> laravel::Result<bool> {
    for job in jobs {
        if !finish_part(job).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// After a part ended: a team whose part didn't work out stops at once, so the others spend
/// nothing more. Returns whether the team goes on.
async fn part_over(child_id: u64) -> laravel::Result<bool> {
    let child = AgentRun::find_or_fail(child_id).await?;
    let Some(team) = child.team_run_id else {
        return Ok(false);
    };
    let mut run = AgentRun::find_or_fail(team).await?;
    if runs::is_finished(run.status) {
        return Ok(false);
    }
    if child.status == RunStatus::Completed {
        return Ok(true);
    }
    let title = title_of(&child).await?.unwrap_or_default();
    let why = child.failure.unwrap_or_default();
    let failure = format!("The part “{title}” didn’t work out, so the team stopped. {why}");
    runs::end(&mut run, RunStatus::Failed, &failure).await?;
    Ok(false)
}

/// What the plan calls the part `run` does.
pub async fn title_of(run: &AgentRun) -> laravel::Result<Option<String>> {
    let (Some(team), Some(index)) = (run.team_run_id, run.team_part) else {
        return Ok(None);
    };
    let plan = expect(team).await?.plan;
    Ok(plan.and_then(|plan| {
        let part = plan.parts.get(usize::try_from(index).ok()?)?;
        Some(part.title.clone())
    }))
}

/// Joins what the parts of `step` made, for the next step or, after the last, for the run's
/// own scope check. Returns whether the run goes on.
pub async fn join(run_id: u64, step: u32) -> laravel::Result<bool> {
    if runs::is_over(run_id).await? {
        return Ok(false);
    }
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let mut team = expect(run_id).await?;
    let joined_steps = i32::try_from(step).unwrap_or(i32::MAX);
    if team.joined_steps >= joined_steps {
        // It was cut short right after.
        return Ok(true);
    }
    let rules = rules::for_run(&run).await?;
    let plan = started_plan(&team, &run, &rules)?;
    let mut children = parts(run_id).await?;
    children.extend(kept_tests(&team).await?);
    let mut made: Vec<(Part, tollgate_core::patch::Patch)> = Vec::new();
    let mut named = Vec::new();
    for (index, part) in plan.in_step(step) {
        let child = children
            .iter()
            .find(|child| place_of(child) == Some(index))
            .filter(|child| child.status == RunStatus::Completed)
            .ok_or_else(|| laravel::Error::msg(format!("the part {:?} is not done", part.title())))?;
        made.push((part.clone(), runs::stored_patch(child)?));
        named.push(json!({ "part": index, "run": child.id, "patch": child.patch_hash }));
    }

    let (dirs, sealed) = so_far(&run, &team)?;
    let before = (team.tree_hash.is_some()).then(|| dirs.sealed.clone());
    let last = step == plan.steps();
    let out = joined_tree(&dirs, joined_steps);
    let joined = task::spawn_blocking(move || -> laravel::Result<Result<String, String>> {
        let seal = runs::load_seal(&dirs, &sealed)?;
        runs::remove(&out)?;
        runs::remove(&dirs.scratch)?;
        let hash = match join_trees(&seal, &made, &out, &dirs.scratch) {
            Ok(hash) => hash,
            Err(refused) => return Ok(Err(refused.to_string())),
        };
        if last {
            runs::remove(&dirs.work)?;
            fs::rename(&out, &dirs.work)?;
        }
        Ok(Ok(hash))
    })
    .await??;
    let tree = match joined {
        Ok(tree) => tree,
        Err(refused) => {
            runs::end(
                &mut run,
                RunStatus::Failed,
                &format!("What the agents made could not become one change: {refused}."),
            )
            .await?;
            return Ok(false);
        }
    };
    let entry = json!({ "step": step, "last": last, "tree": tree, "parts": named });
    journal::record(&run, "team.joined", entry).await?;
    update!(team {
        joined_steps,
        tree_hash: Some(tree),
    })
    .await?;
    // Only now, since this step would need it again if it were cut short before.
    if let Some(before) = before {
        task::spawn_blocking(move || runs::remove(&before)).await??;
    }
    Ok(true)
}

fn join_trees(
    base: &Seal,
    made: &[(Part, tollgate_core::patch::Patch)],
    out: &Path,
    scratch: &Path,
) -> tollgate_core::Result<String> {
    let done: Vec<Done<'_>> = made.iter().map(|(part, patch)| Done { part, patch }).collect();
    Ok(team::join(base, &done, out, scratch)?.tree_hash().to_hex())
}

/// Ends the parts still open when their team's run ended.
pub(crate) async fn run_ended(run: &AgentRun) -> laravel::Result<()> {
    if !run.has_parts() {
        return Ok(());
    }
    for mut child in parts(run.id).await? {
        coordinator::call_off(&child).await?;
        // Also removes what a part that is over left behind while it was being made.
        if !runs::is_over(child.id).await? && runs::claim(&child, RunStatus::Stopped).await? {
            Box::pin(runs::close(&mut child, RunStatus::Stopped, "The team stopped.")).await?;
        }
    }
    Ok(())
}

/// Every run whose agent had a hand in `run`'s change: its own, a team's parts, the attempts
/// whose change it went on from and the ones whose tests it keeps.
pub async fn makers(run: &AgentRun) -> laravel::Result<Vec<u64>> {
    let mut makers = Vec::new();
    let mut wholes = vec![run.team_run_id.unwrap_or(run.id)];
    while let Some(whole) = wholes.pop() {
        if makers.contains(&whole) {
            continue;
        }
        makers.push(whole);
        makers.extend(parts(whole).await?.iter().map(|part| part.id));
        let whole = AgentRun::find_or_fail(whole).await?;
        wholes.extend(whole.previous_run_id.filter(|_| whole.carries_on));
        if let Some(tests) = tests_part(&whole).await? {
            wholes.extend(tests.team_run_id);
        }
    }
    Ok(makers)
}

/// How many agents share the task of each of `runs`, for those more than one does.
pub async fn sizes(runs: &[AgentRun]) -> laravel::Result<BTreeMap<u64, usize>> {
    let teams: Vec<u64> = runs.iter().filter(|run| run.has_parts()).map(|run| run.id).collect();
    let plans = TeamPlan::query()
        .filter(TeamPlan::agent_run_id.is_in(teams))
        .get()
        .await?;
    Ok(plans
        .iter()
        .filter_map(|team| Some((team.agent_run_id, team.plan.as_ref()?.parts.len())))
        .collect())
}

/// Where one part is, for the picture of its team.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PartState {
    /// Its step hasn't begun.
    Later,
    /// An earlier attempt's tests, as they were.
    Kept,
    /// It waits for a worker, or for its person to open Claude Code.
    Waiting,
    Working,
    Done,
    /// It didn't work out, so the team stopped.
    Failed,
    /// It was called off.
    Stopped,
}

/// The team of `run` for its page: the plan, and what became of each part.
pub async fn shown(run: &AgentRun, user: &User) -> laravel::Result<Option<Value>> {
    if !run.has_parts() {
        return Ok(None);
    }
    let team = expect(run.id).await?;
    let children = parts(run.id).await?;
    let kept = kept_tests(&team).await?;
    let queued = WorkerJob::query()
        .filter(
            WorkerJob::agent_run_id.is_in(children.iter().map(|child| child.id).collect::<Vec<_>>())
                & WorkerJob::status.eq(JobStatus::Queued),
        )
        .pluck(WorkerJob::agent_run_id)
        .await?;
    let ids: Vec<u64> = children.iter().map(|child| child.id).chain([run.id]).collect();
    let tokens = plans::used_by_runs(&ids).await?;

    let plan = team.plan.as_ref().map(|plan| {
        let parts: Vec<Value> = plan
            .parts
            .iter()
            .enumerate()
            .map(|(index, part)| {
                let kept = kept.as_ref().filter(|_| part.tests);
                let own = children.iter().find(|child| place_of(child) == Some(index));
                let state = match (kept, own) {
                    (Some(_), _) => PartState::Kept,
                    (None, Some(child)) => state_of(child, &queued),
                    (None, None) => PartState::Later,
                };
                let child = kept.or(own);
                json!({
                    "title": part.title,
                    "task": part.task,
                    "paths": part.paths,
                    "step": part.step,
                    "tests": part.tests,
                    "state": state,
                    "run": child.map(|child| child.id),
                    "since": child.map(|child| child.created_at),
                    "until": child.filter(|child| runs::is_finished(child.status)).map(|child| child.updated_at),
                    "files": child.and_then(|child| child.changes.as_ref()).map(|changes| changes.len()),
                    "said": child.and_then(|child| child.findings.as_ref()),
                    "failure": child.and_then(|child| child.failure.as_ref()),
                    "spent_cents": child.map(|child| child.budget_spent_cents),
                })
            })
            .collect();
        json!({ "summary": plan.summary, "parts": parts })
    });
    let started_by = match team.started_by_id {
        Some(id) => User::find(id).await?.map(|user| user.name),
        None => None,
    };
    let rules = rules::for_run(run).await.ok();
    Ok(Some(json!({
        "led": run.team,
        "see_first": team.see_first,
        "plan": plan,
        "tests": tests_shown(run).await?,
        "failure": team.failure,
        "changed": team.changed,
        "started_at": team.started_at,
        "started_by": started_by,
        "joined_steps": team.joined_steps,
        "most": rules.map_or(1, |rules| rules.team_size),
        "can_start": run.status == RunStatus::AwaitingPlan && user.can(AgentRunPolicy::plan, run).await?,
        "spent_cents": run.budget_spent_cents + children.iter().map(|child| child.budget_spent_cents).sum::<i64>(),
        "plan_tokens": tokens.values().sum::<i64>(),
    })))
}

/// What became of the tests on their own, before there was any code for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TestsState {
    /// The test writer wrote none.
    None,
    Trying,
    /// Some checks failed on them, as they should: they ask for something new.
    Asks,
    /// Every check passed without the code, so they prove nothing about it.
    Nothing,
    /// The checks didn't finish.
    Unclear,
    /// Nobody could try them.
    Untried,
}

/// What the checks said of `run`'s tests alone, once its test writer is done.
pub(crate) async fn tests_shown(run: &AgentRun) -> laravel::Result<Option<Value>> {
    let Some(tests) = tests_part(run)
        .await?
        .filter(|tests| tests.status == RunStatus::Completed)
    else {
        return Ok(None);
    };
    let mut checks = Vec::new();
    let mut why = None;
    let state = if let Some(stored) = &tests.report {
        match test_writer::alone(&Report::try_from(&**stored)?) {
            Alone::Asks(failed) => {
                checks = failed;
                TestsState::Asks
            }
            Alone::Nothing => TestsState::Nothing,
            Alone::Unclear => TestsState::Unclear,
        }
    } else if tests.changes.as_ref().is_none_or(|changes| changes.is_empty()) {
        TestsState::None
    } else {
        // An earlier attempt's tests were tried there, or not at all.
        let whole = tests.team_run_id.unwrap_or(run.id);
        let gave_up = RunEvent::query()
            .filter(RunEvent::agent_run_id.eq(whole) & RunEvent::kind.eq("tests.untried"))
            .first()
            .await?;
        why = gave_up
            .as_ref()
            .and_then(|event| serde_json::from_str::<Value>(&event.payload).ok())
            .map(|entry| entry["reason"].clone());
        match gave_up.is_none() && whole == run.id && run.status == RunStatus::Running {
            true => TestsState::Trying,
            false => TestsState::Untried,
        }
    };
    Ok(Some(
        json!({ "state": state, "checks": checks, "reason": why, "run": tests.id }),
    ))
}

fn state_of(child: &AgentRun, queued: &[u64]) -> PartState {
    match child.status {
        RunStatus::Completed => PartState::Done,
        RunStatus::Stopped => PartState::Stopped,
        status if runs::is_finished(status) => PartState::Failed,
        _ if queued.contains(&child.id) => PartState::Waiting,
        _ => PartState::Working,
    }
}

/// Which part of which team `run` does, for its page.
pub async fn part_shown(run: &AgentRun) -> laravel::Result<Option<Value>> {
    let (Some(team), Some(index)) = (run.team_run_id, run.team_part) else {
        return Ok(None);
    };
    let whole = AgentRun::find_or_fail(team).await?;
    let plan = expect(team).await?.plan;
    let part = plan
        .as_ref()
        .and_then(|plan| plan.parts.get(usize::try_from(index).ok()?));
    Ok(Some(json!({
        "run": team,
        "task": waiting::title(&whole),
        "title": part.map(|part| &part.title),
        "paths": part.map(|part| &part.paths),
        "tests": part.is_some_and(|part| part.tests),
        "tested": whole.tests_first,
        "number": index + 1,
        "of": plan.as_ref().map(|plan| plan.parts.len()),
    })))
}
