//! A team of agents on one task. The run's own agent leads: it reads the code and plans the
//! parts. Each part is a run of its own, with a sandbox, a budget and a journal, that ends
//! after its scope check. What the parts made is joined step by step, and the run goes on
//! with the joined tree as if one agent had made it: one scope check, one set of checks, one
//! approval.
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

use crate::actions::rules::{self, Rules};
use crate::actions::runs::{self, RunDirs, Sealed};
use crate::actions::{journal, notifications, plans, waiting};
use crate::models::{
    AgentRun, AgentRunPolicy, JobKind, JobStatus, RunMode, RunStatus, StoredPlan, TeamPlan, User, WorkerJob,
};
use crate::workers::{JobDone, coordinator};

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

/// The plan of the run `run_id`, if a team shares its task.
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

/// Keeps what was asked of `run`'s team, before the run starts.
pub async fn prepare(run: &AgentRun, wanted: Wanted) -> laravel::Result<()> {
    create!(TeamPlan {
        agent_run_id: run.id,
        see_first: wanted.see_first,
    })
    .await
    .map(drop)
}

/// The part `run` does, read again from its team's plan. `scope` is what the rules allow the
/// whole run.
pub async fn part_of(run: &AgentRun, scope: &EffectiveScope) -> laravel::Result<Option<Part>> {
    let (Some(team), Some(index)) = (run.team_run_id, run.team_part) else {
        return Ok(None);
    };
    let plan = started_plan(&expect(team).await?, scope)?;
    usize::try_from(index)
        .ok()
        .and_then(|index| plan.parts().get(index).cloned())
        .map(Some)
        .ok_or_else(|| laravel::Error::msg(format!("run {} does a part its team's plan doesn't have", run.id)))
}

fn started_plan(team: &TeamPlan, scope: &EffectiveScope) -> laravel::Result<Plan> {
    team.plan
        .as_ref()
        .ok_or_else(|| laravel::Error::msg("the team has no plan"))?
        .started(scope)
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

/// What a lead is asked, for the task its team shares.
pub fn lead_task(task: &str, rules: &Rules) -> String {
    team::plan_task(task, &rules.scope, rules.team_size)
}

/// Keeps what the lead answered.
pub(crate) async fn answered(run: &AgentRun, answer: Option<&str>) -> laravel::Result<()> {
    update!(TeamPlan::query().filter(TeamPlan::agent_run_id.eq(run.id)) {
        answer: answer.map(str::to_string),
    })
    .await
    .map(drop)
}

/// Whether nobody sits beside `run`'s agent, even on their own computer: it is one of several.
pub async fn unattended(run: &AgentRun) -> laravel::Result<bool> {
    let Some(team) = run.team_run_id else { return Ok(false) };
    Ok(expect(team).await?.plan.is_some_and(|plan| plan.parts.len() > 1))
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
        &rules.scope,
        rules.team_size,
    );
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
        let plan = read.unwrap_or_else(|_| Plan::alone());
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
    let read = match (choice, &planned) {
        (Choice::Alone, _) => Ok(Plan::alone()),
        (Choice::Changed(plan), _) => plan.read(&rules.scope, rules.team_size),
        (Choice::AsPlanned, Some(plan)) => plan.read(&rules.scope, rules.team_size),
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
    Ok(started_plan(&expect(run_id).await?, &rules.scope)?.steps())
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
    let plan = started_plan(&team, &rules.scope)?;
    let children = parts(run_id).await?;
    let said: Vec<(usize, &str)> = children
        .iter()
        .filter_map(|child| Some((place_of(child)?, child.findings.as_deref()?)))
        .collect();
    let (dirs, sealed) = so_far(&run, &team)?;

    let mut opened = Vec::new();
    for (index, part) in plan.in_step(step) {
        if runs::is_over(run_id).await? {
            break;
        }
        let child = match children.iter().find(|child| place_of(child) == Some(index)) {
            Some(child) => {
                // Its job is queued once its source is laid out, and someone may be at work on it.
                if let Some(job) = WorkerJob::first_where(WorkerJob::agent_run_id.eq(child.id)).await? {
                    opened.push(job.id);
                    continue;
                }
                child.clone()
            }
            None => {
                let task = team::part_task(&run.ticket, &plan, index, &said)
                    .ok_or_else(|| laravel::Error::msg("the plan lost a part"))?;
                match Box::pin(runs::record_part(&run, &rules, index, task, &sealed.hash)).await {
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
        task::spawn_blocking(move || -> laravel::Result<()> {
            runs::fresh(&own.root)?;
            Ok(runs::load_seal(&from, &sealed)?.restore(&own.sealed).map(drop)?)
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

/// Has the agents of `children`, the parts of one step, work here at the same time.
pub async fn work(children: Vec<u64>) -> laravel::Result<()> {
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
    let handles: Vec<_> = agents.iter().map(|agent| agent.abort_handle()).collect();
    let _let_go = AtLast(move || handles.iter().for_each(|agent| agent.abort()));
    for agent in agents {
        agent.await??;
    }
    Ok(())
}

/// Takes back a part whose agent worked elsewhere. Returns whether the team goes on.
pub async fn finish_part(job_id: u64) -> laravel::Result<bool> {
    let child = WorkerJob::find_or_fail(job_id).await?.agent_run_id;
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
    let plan = started_plan(&team, &rules.scope)?;
    let children = parts(run_id).await?;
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
    if !run.team {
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

/// Every run whose agent had a hand in `run`'s change: its own, a team's parts, and the
/// attempts whose change it went on from.
pub async fn makers(run: &AgentRun) -> laravel::Result<Vec<u64>> {
    let mut makers = Vec::new();
    let mut at = Some(run.clone());
    while let Some(run) = at {
        makers.push(run.id);
        if let Some(team) = run.team_run_id {
            makers.push(team);
        }
        let whole = run.team_run_id.unwrap_or(run.id);
        makers.extend(parts(whole).await?.iter().map(|part| part.id));
        at = match run.previous_run_id.filter(|_| run.carries_on) {
            Some(previous) if !makers.contains(&previous) => AgentRun::find(previous).await?,
            _ => None,
        };
    }
    Ok(makers)
}

/// How many agents share the task of each of `runs`, for those a team does.
pub async fn sizes(runs: &[AgentRun]) -> laravel::Result<BTreeMap<u64, usize>> {
    let teams: Vec<u64> = runs.iter().filter(|run| run.team).map(|run| run.id).collect();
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
    if !run.team {
        return Ok(None);
    }
    let team = expect(run.id).await?;
    let children = parts(run.id).await?;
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
                let child = children.iter().find(|child| place_of(child) == Some(index));
                let state = child.map_or(PartState::Later, |child| state_of(child, &queued));
                json!({
                    "title": part.title,
                    "task": part.task,
                    "paths": part.paths,
                    "step": part.step,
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
        "see_first": team.see_first,
        "plan": plan,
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
        "number": index + 1,
        "of": plan.as_ref().map(|plan| plan.parts.len()),
    })))
}
