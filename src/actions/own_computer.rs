//! Claude Code on the computer of whoever started a run, signed in as them.
//!
//! `tollgate:claude` lays a run's sealed source out in a folder, starts the person's own
//! Claude Code there with the task, and takes the change back when they leave it. Tollgate
//! never reads, keeps or passes on their sign-in, and their Claude Code gets none of
//! Tollgate's own secrets. What comes back is worth no more than a worker's answer: the
//! control plane rebuilds it on its own seal, checks its scope and verifies it.
//!
//! While it runs, Claude Code's status line says how much of the person's five hours and
//! week is used. Its hooks stop it once either reaches the share the person set. Both only
//! move files in a folder beside the source; the decision is the trust core's. The person
//! is told when a limit is reached, and when it has reset.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::os::unix::fs::{DirBuilderExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use laravel::db::Builder;
use laravel::model::{create, update};
use laravel::task;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use tollgate_core::bundle::Bundle;
use tollgate_core::hash::sha256;
use tollgate_core::lesson::{self, Where};
use tollgate_core::own_computer::{self as core, PlanUse, Window};
use tollgate_core::review::MAX_ANSWER;
use tollgate_core::sandbox::Exit;
use tollgate_core::scope::{self, Inspection};
use tollgate_core::tree::{Manifest, remove_tree};

use crate::actions::agents::Agent;
use crate::actions::runs::{self, AgentRan, RunDirs};
use crate::actions::{guides, journal, lessons, notifications, proofs, rules, teams};
use crate::models::{
    AgentRun, ByItself, ClaudeAccount, JobKind, JobStatus, ModelRoute, Project, RunStatus, Study, TeamPlan, User,
    WorkerJob, resets_in,
};
use crate::support::artifacts::exit_code;
use crate::support::{apart, program_here};
use crate::workers::coordinator;

/// What Claude Code and the system leave in a folder that is never part of a change.
const LEFTOVERS: [&str; 2] = [".claude/settings.local.json", ".DS_Store"];

/// What Claude Code is started with when nobody sits beside it: to print one answer, with
/// reading and editing inside the folder it starts in, and nothing else.
const EDITS_ONLY: [&str; 6] = [
    "--print",
    "--restricted",
    "--strict-mcp-config",
    "--no-session-persistence",
    "--permission-mode=acceptEdits",
    "--tools=Read,Grep,Glob,Edit,Write",
];

/// Said when a session is opened again with nothing done in it. Claude Code may stop before
/// it has begun, for example when it restarts itself, and would then only wait.
const GO_ON: &str = "Nothing has changed in this folder yet. Go on with the task.";

/// Tollgate's own settings that hold secrets, withheld wherever they were set.
const SECRETS: [&str; 4] = ["APP_KEY", "APP_PREVIOUS_KEYS", "DATABASE_URL", "SSO_CLIENT_SECRET"];

/// A run laid out on this computer for its person's Claude Code.
pub struct Session {
    pub run: AgentRun,
    pub project: Project,
    /// The source, where Claude Code works.
    pub folder: PathBuf,
    /// Everything of this run on this computer; removed once it is handed over.
    root: PathBuf,
    /// Where Claude Code's status line and hooks exchange files with Tollgate.
    control: PathBuf,
    job: WorkerJob,
}

/// What a session made, ready to hand over.
pub struct Made {
    /// The change as the control plane will inspect it, with what the rules refuse.
    pub inspection: Inspection,
    /// Git repositories inside the folder, which can't be part of a change.
    pub repositories: Vec<String>,
    /// What Claude Code wrote to the file for lessons, which is no part of the change.
    lessons: Option<String>,
    changes: Vec<u8>,
}

/// What a person makes of a team's plan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decided {
    /// The team starts as planned.
    Start,
    /// One agent does the whole task.
    Alone,
    /// Nothing starts yet.
    Later,
}

/// What a person does once they leave Claude Code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    HandOver,
    GoOn,
    Later,
    GiveUp,
}

/// What the agents of a team, all on their person's computer, need from them now.
pub enum Turn {
    /// The lead's job: to read the code and plan.
    Lead,
    /// Someone reads the plan and decides about it.
    Decide(Box<TeamPlan>),
    /// The agents of these parts work, at the same time.
    Work(Vec<AgentRun>),
    /// Tollgate is busy with what was handed over.
    Wait,
    /// No agent has anything left to do.
    Done,
}

/// The runs waiting for their person, oldest first. A team waits as one, also with a plan
/// nobody has read.
pub async fn waiting() -> laravel::Result<Vec<AgentRun>> {
    let mut runs = waiting_in(AgentRun::query()).await?;
    let plans = AgentRun::query()
        .filter(AgentRun::agent.eq(Agent::OWN_COMPUTER) & AgentRun::status.eq(RunStatus::AwaitingPlan))
        .get()
        .await?;
    runs.extend(plans);
    runs.sort_by_key(|run| run.id);
    Ok(runs)
}

/// The ones that wait for `user`.
pub async fn waiting_for(user: &User) -> laravel::Result<Vec<AgentRun>> {
    waiting_in(AgentRun::query().filter(AgentRun::requested_by_id.eq(user.id))).await
}

async fn waiting_in(runs: Builder<AgentRun>) -> laravel::Result<Vec<AgentRun>> {
    let jobs = WorkerJob::query()
        .filter(WorkerJob::kind.eq(JobKind::Person) & WorkerJob::status.is_in([JobStatus::Queued, JobStatus::Claimed]))
        .order_by(WorkerJob::id.asc())
        .get()
        .await?;
    let ids: Vec<u64> = jobs.iter().map(|job| job.agent_run_id).collect();
    let at_work = AgentRun::query()
        .filter(AgentRun::id.is_in(ids) & AgentRun::status.eq(RunStatus::Running))
        .get()
        .await?;
    let whole: Vec<u64> = at_work.iter().map(|run| run.team_run_id.unwrap_or(run.id)).collect();
    runs.filter(AgentRun::id.is_in(whole))
        .order_by(AgentRun::id.asc())
        .get()
        .await
}

/// A team that this terminal alone works on, until this is dropped.
pub struct Held(fs::File);

impl Drop for Held {
    /// Closing the file isn't enough: a program that is just being started has a copy of it for a
    /// moment, and the lock would last as long.
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// Has this terminal alone work on the team of `run`. `None` if another one does.
pub fn hold(run: &AgentRun) -> laravel::Result<Option<Held>> {
    let held = fs::File::open(RunDirs::of(run.id).root)?;
    match held.try_lock() {
        Ok(()) => Ok(Some(Held(held))),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(error)) => Err(error.into()),
    }
}

/// Whose turn it is in the team of `run`.
pub async fn turn(run: &AgentRun) -> laravel::Result<Turn> {
    let Some(team) = teams::of(run.id).await? else {
        return Ok(Turn::Done);
    };
    match run.status {
        RunStatus::AwaitingPlan => return Ok(Turn::Decide(Box::new(team))),
        RunStatus::Queued => return Ok(Turn::Wait),
        RunStatus::Running => {}
        _ => return Ok(Turn::Done),
    }
    if coordinator::persons_job(run).await?.is_some() {
        return Ok(Turn::Lead);
    }
    let mut open = Vec::new();
    for part in teams::parts(run.id).await? {
        if coordinator::persons_job(&part).await?.is_some() {
            open.push(part);
        }
    }
    if !open.is_empty() {
        return Ok(Turn::Work(open));
    }
    let steps = team
        .plan
        .as_ref()
        .and_then(|plan| plan.parts.iter().map(|part| part.step).max());
    let joined = u32::try_from(team.joined_steps).unwrap_or_default();
    Ok(match steps {
        Some(steps) if joined >= steps => Turn::Done,
        _ => Turn::Wait,
    })
}

/// The attempt Tollgate prepared by itself after run `id` failed its checks, if it waits for
/// its person.
pub async fn next_attempt(id: u64) -> laravel::Result<Option<AgentRun>> {
    let next = AgentRun::first_where(AgentRun::previous_run_id.eq(id) & AgentRun::by_itself.eq(ByItself::FailedChecks))
        .await?;
    Ok(match next {
        Some(next) if open_job(&next).await?.is_some() => Some(next),
        _ => None,
    })
}

/// The job of `run` that waits for its person, or the first one among its parts.
async fn open_job(run: &AgentRun) -> laravel::Result<Option<WorkerJob>> {
    if let Some(job) = coordinator::persons_job(run).await? {
        return Ok(Some(job));
    }
    if run.has_parts() {
        for part in teams::parts(run.id).await? {
            if let Some(job) = coordinator::persons_job(&part).await? {
                return Ok(Some(job));
            }
        }
    }
    Ok(None)
}

/// The ones of `projects` whose rules in force let people run Claude Code themselves.
pub async fn allowed_in(projects: Vec<Project>) -> laravel::Result<Vec<Project>> {
    let mut allowed = Vec::new();
    for project in projects {
        let levels = rules::in_force(&project).await?;
        // Rules that contradict each other start nothing, as the New run page says.
        if rules::combine(&levels).is_ok_and(|rules| rules.own_computer && rules.allows_agent(Agent::OWN_COMPUTER)) {
            allowed.push(project);
        }
    }
    Ok(allowed)
}

/// The version of the person's Claude Code, or `None` if this computer has none.
pub fn version() -> Option<String> {
    let output = Command::new(runs::settings().claude).arg("--version").output().ok()?;
    let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && !version.is_empty()).then(|| version.chars().take(100).collect())
}

/// Lays the run's source out for its person, or finds it as they left it. Refuses a run
/// that isn't waiting for them. Once a share they set is reached, it opens only a run
/// with a change to hand over.
pub async fn open(run_id: u64, claude_version: &str) -> laravel::Result<Session> {
    let run = AgentRun::find(run_id)
        .await?
        .ok_or_else(|| laravel::abort_with(404, format!("There is no run {run_id}.")))?;
    let Some(mut job) = coordinator::persons_job(&run).await? else {
        return Err(laravel::abort_with(
            409,
            format!("Run {run_id} is not waiting for Claude Code on a person's computer."),
        ));
    };
    let project = Project::find_or_fail(run.project_id).await?;
    let root = own_dir()?.join(folder_name(&run)?);
    let session = Session {
        folder: root.join(plain_name(&project.name)),
        control: root.join(".tollgate"),
        root,
        run,
        project,
        job: job.clone(),
    };
    let account = account(session.run.requested_by_id).await?;
    if let Some(account) = account.filter(ClaudeAccount::stopped)
        && session.left().await?.is_none()
    {
        return Err(laravel::abort_with(409, stop_reason(&account)));
    }
    session.lay_out().await?;

    if job.status == JobStatus::Queued {
        update!(job {
            status: JobStatus::Claimed,
            sandbox: Some(core::NAME.to_string()),
            claimed_at: Some(laravel::now()),
        })
        .await?;
        journal::record(
            &session.run,
            "own_computer.opened",
            json!({ "job": job.id, "claude_code": claude_version }),
        )
        .await?;
    }
    Ok(session)
}

impl Session {
    async fn lay_out(&self) -> laravel::Result<()> {
        let rules = rules::for_run(&self.run).await?;
        let sealed = runs::sealed(&self.run)?;
        let before = runs::change_before(&self.run).await?;
        let dirs = RunDirs::of(self.run.id);
        let (root, folder, control) = (self.root.clone(), self.folder.clone(), self.control.clone());
        task::spawn_blocking(move || -> laravel::Result<()> {
            // Source code, so for this person's eyes only.
            fs::DirBuilder::new().recursive(true).mode(0o700).create(&root)?;
            fs::create_dir_all(&control)?;
            if fs::symlink_metadata(&folder).is_err() {
                runs::lay_out(&runs::load_seal(&dirs, &sealed)?, before.as_ref(), &folder)?;
            }
            Ok(())
        })
        .await??;
        let read_only = teams::read_only(&self.run, &rules, self.folder.clone()).await?;

        let unattended = teams::unattended(&self.run).await?;
        // Nobody records what is said to a person, so what it learned goes to a file.
        let place = if unattended { Where::Answer } else { Where::File };
        let mut task = runs::agent_task(&self.run).await?;
        task.push_str(&lessons::ask(&self.run, &rules, place).await?);
        fs::write(
            self.control.join("task.md"),
            prompt(&self.run, &self.project, &read_only, &task, unattended),
        )?;
        fs::write(
            self.control.join("settings.json"),
            self.settings(&read_only)?.to_string(),
        )?;
        let control = quoted(&self.control);
        fs::write(
            self.control.join("status.sh"),
            format!(
                "d={control}\ncat > \"$d/status.$$\" && mv -f \"$d/status.$$\" \"$d/status.json\"\ncat \"$d/line\" 2>/dev/null\nexit 0\n"
            ),
        )?;
        for (script, answer) in [("on-tool.sh", "stop-tool.json"), ("on-prompt.sh", "stop-prompt.json")] {
            fs::write(
                self.control.join(script),
                format!("cat {control}/{answer} 2>/dev/null\nexit 0\n"),
            )?;
        }
        Ok(())
    }

    /// What Tollgate asks of this session, on top of the person's own settings: report what is
    /// used, stop at their limits, keep to the paths the rules allow, stay out of Tollgate's
    /// own files, and use Claude Code's own sandbox for commands. None of it is what the
    /// change is judged by.
    fn settings(&self, read_only: &[String]) -> laravel::Result<Value> {
        let run = |script: &str| json!({ "type": "command", "command": format!("sh {}", quoted(&self.control.join(script))) });
        let folder = fs::canonicalize(&self.folder)?;
        // `//` starts an absolute path in Claude Code's rules.
        let rule = |path: &Path| literal(&path.display().to_string());
        let mut denied: Vec<String> = read_only
            .iter()
            .flat_map(|path| {
                let path = rule(&folder.join(path));
                [format!("Edit(/{path})"), format!("Edit(/{path}/**)")]
            })
            .collect();
        // This computer also runs Tollgate: its secrets, its database and the sealed
        // copies are no business of an agent.
        let here = std::env::current_dir()?;
        denied.push(format!("Read(/{})", rule(&here.join(".env"))));
        for own in [here, runs::settings().work_dir(), self.control.clone()] {
            let own = fs::canonicalize(own)?;
            if !folder.starts_with(&own) {
                let own = rule(&own);
                denied.extend([format!("Read(/{own}/**)"), format!("Edit(/{own}/**)")]);
            }
        }
        Ok(json!({
            "statusLine": run("status.sh"),
            "hooks": {
                "PreToolUse": [{ "matcher": "*", "hooks": [run("on-tool.sh")] }],
                "UserPromptSubmit": [{ "hooks": [run("on-prompt.sh")] }],
            },
            "permissions": { "deny": denied },
            "sandbox": { "enabled": true },
        }))
    }

    /// Whether Claude Code has worked here before.
    fn begun(&self) -> bool {
        self.control.join("status.json").exists()
    }

    /// The change an earlier session left behind, if there is one.
    pub async fn left(&self) -> laravel::Result<Option<Made>> {
        if !self.begun() {
            return Ok(None);
        }
        Ok(Some(self.made().await?).filter(|made| !made.inspection.changes.is_empty()))
    }

    /// The person's own Claude Code, in the run's folder: with the task the first time, and
    /// going on with the conversation after that. Once something has changed, what to do
    /// next is theirs to say. It gets their environment without what Tollgate added to it.
    pub async fn command(&self, withheld: &BTreeSet<String>) -> laravel::Result<Command> {
        let mut command = Command::new(runs::settings().claude);
        command
            .current_dir(&self.folder)
            .arg("--settings")
            .arg(self.control.join("settings.json"));
        if self.begun() {
            command.arg("--continue");
            if self.made().await?.inspection.changes.is_empty() {
                command.arg(GO_ON);
            }
        } else {
            command.arg(fs::read_to_string(self.control.join("task.md"))?);
        }
        for name in withheld {
            command.env_remove(name);
        }
        Ok(command)
    }

    /// Has Claude Code plan a team's work in the run's folder, where it can only read.
    /// Returns its answer, or why there is none.
    pub async fn plan(&self) -> laravel::Result<Result<String, String>> {
        let rules = rules::for_run(&self.run).await?;
        let task = teams::lead_task(&self.run, &runs::agent_task(&self.run).await?, &rules);
        fs::write(self.root.join("task"), task)?;
        guides::ask(&self.root, &self.folder, self.patience()).await
    }

    /// Claude Code for one of a team's parts, in that part's own folder. Nobody sits beside
    /// it to say yes to anything, so it can read and edit files there and has nothing to run
    /// a command with. It starts without the settings and instructions that are in the folder.
    pub fn unattended(&self, withheld: &BTreeSet<String>) -> laravel::Result<Command> {
        let mut command = Command::new(runs::settings().claude);
        command
            .args(EDITS_ONLY)
            .arg("--settings")
            .arg(self.control.join("settings.json"))
            .current_dir(&self.folder)
            .stdin(File::open(self.control.join("task.md"))?)
            .stdout(File::create(self.said_at())?)
            .stderr(Stdio::null());
        for name in withheld {
            command.env_remove(name);
        }
        Ok(command)
    }

    fn said_at(&self) -> PathBuf {
        self.control.join("said")
    }

    /// What an unattended Claude Code said last.
    pub fn said(&self) -> Option<String> {
        let said = fs::read(self.said_at()).ok()?;
        let kept = &said[..said.len().min(MAX_ANSWER)];
        Some(String::from_utf8_lossy(kept).into_owned()).filter(|said| !said.trim().is_empty())
    }

    /// How long nobody waits for more than.
    pub fn patience(&self) -> Duration {
        Duration::from_secs(runs::settings().agent_timeout_seconds)
    }

    /// Throws away whatever was made here and lays the source out again.
    pub async fn begin_again(&self) -> laravel::Result<()> {
        remove_tree(&self.root)?;
        self.lay_out().await
    }

    /// Reads what Claude Code last reported, keeps it, and tells it whether to stop.
    pub async fn watch(&self) -> laravel::Result<()> {
        let user_id = self.run.requested_by_id;
        record(user_id, &reported(&self.control.join("status.json"))).await?;
        let account = account(user_id).await?;
        let stopped = account.as_ref().filter(|account| account.stopped());
        let reason = stopped.map(stop_reason);
        let tool = reason.as_ref().map(|reason| {
            json!({
                "continue": false,
                "stopReason": reason,
                "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "deny",
                    "permissionDecisionReason": reason,
                },
            })
        });
        let prompt = reason
            .as_ref()
            .map(|reason| json!({ "decision": "block", "reason": reason }));
        for (file, answer) in [("stop-tool.json", tool), ("stop-prompt.json", prompt)] {
            put(
                &self.control.join(file),
                answer.map(|answer| answer.to_string()).as_deref(),
            )?;
        }
        put(&self.control.join("line"), Some(&line(self.run.id, account.as_ref())))?;
        match account {
            Some(account) => tell_reached(&account).await,
            None => Ok(()),
        }
    }

    /// What the person made: every file but the ones the folder's own `.gitignore` hides,
    /// such as installed packages, unless they were part of the source.
    pub async fn made(&self) -> laravel::Result<Made> {
        let rules = rules::for_run(&self.run).await?;
        let sealed = runs::sealed(&self.run)?;
        let dirs = RunDirs::of(self.run.id);
        let mode = self.run.mode.core();
        let (folder, control) = (self.folder.clone(), self.control.clone());
        let outgoing = self.root.join(".outgoing");
        task::spawn_blocking(move || -> laravel::Result<Made> {
            let seal = runs::load_seal(&dirs, &sealed)?;
            remove_tree(&outgoing)?;
            let repositories = gather(&folder, &control, &seal.manifest, &outgoing)?;
            let inspection = scope::inspect(mode, &rules.scope, &seal, &outgoing)?;
            let changes = Bundle::changes(&seal.manifest, &outgoing)?.to_bytes();
            remove_tree(&outgoing)?;
            Ok(Made {
                inspection,
                repositories,
                lessons: lessons_in(&folder, &seal.manifest),
                changes,
            })
        })
        .await?
    }

    /// Hands the change to the control plane, which takes the run on from there, and
    /// removes it from this computer.
    pub async fn hand_over(
        self,
        made: Made,
        exit: Exit,
        worked: Duration,
        said: Option<String>,
    ) -> laravel::Result<HandedOver> {
        // Nobody recorded what was said to a person: it is their own conversation.
        let nothing = sha256(b"").to_hex();
        let ran = AgentRan {
            sandbox: core::NAME.to_string(),
            isolated: false,
            command: vec!["claude".to_string()],
            exit: exit_code(exit),
            duration_ms: u64::try_from(worked.as_millis()).unwrap_or(u64::MAX),
            stdout: nothing.clone(),
            stderr: nothing,
            truncated: false,
            answer: said.or(made.lessons),
            failure: None,
        };
        coordinator::accept_from_person(&self.run, &self.job, ran, made.changes).await?;
        let handed = HandedOver::goes_on(&self.run, self.job.id).await?;
        remove_tree(&self.root)?;
        Ok(handed)
    }
}

/// A run that goes on from the change its person handed over.
pub struct HandedOver {
    run_id: u64,
    job_id: u64,
    /// The program that goes on with it apart from this one, while that is at work.
    apart: Option<Child>,
}

impl HandedOver {
    async fn goes_on(run: &AgentRun, job_id: u64) -> laravel::Result<HandedOver> {
        let started = apart::is_possible().then(|| apart::start(&["tollgate:go-on", &job_id.to_string()]));
        let apart = match started {
            Some(Ok(program)) => Some(program),
            Some(Err(error)) => {
                tracing::warn!(%error, run = run.id, "the run goes on in this terminal, and ends with it");
                None
            }
            None => None,
        };
        if apart.is_none() {
            coordinator::go_on(job_id).await?;
        }
        Ok(HandedOver {
            run_id: run.team_run_id.unwrap_or(run.id),
            job_id,
            apart,
        })
    }

    /// Whether the run went as far as it goes by itself, or waits for something elsewhere.
    pub async fn is_done(&mut self) -> laravel::Result<bool> {
        let Some(program) = &mut self.apart else {
            return Ok(true);
        };
        let Some(ended) = program.try_wait()? else {
            return Ok(false);
        };
        self.apart = None;
        // It may not have come as far as the run. Going on twice does no harm.
        if !ended.success() {
            coordinator::go_on(self.job_id).await?;
        }
        Ok(true)
    }

    /// The ID of the run the person started: the team's, for one of its parts.
    pub fn run_id(&self) -> u64 {
        self.run_id
    }

    /// That run as it stands now.
    pub async fn run(&self) -> laravel::Result<AgentRun> {
        AgentRun::find_or_fail(self.run_id).await
    }
}

/// A Claude Code that never outlives whoever waits for it.
pub struct Running(pub Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Stops a run whose agent runs on its person's computer, and removes it from this one.
pub async fn give_up(run: &AgentRun, by: &User) -> laravel::Result<()> {
    runs::stop(run, by).await?;
    tidy().await
}

/// Removes what finished runs left on this computer: given up in the browser, or never
/// handed over in time.
pub async fn tidy() -> laravel::Result<()> {
    let Ok(listing) = fs::read_dir(own_dir()?) else {
        return Ok(());
    };
    for item in listing.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if let Some(rest) = name.strip_prefix("study-") {
            let id = rest.split('-').next().and_then(|id| id.parse::<u64>().ok());
            if let Some(id) = id
                && let Some(study) = Study::find(id).await?
                && study.finished_at.is_some()
                && study_folder(&study)? == item.path()
            {
                remove_tree(&item.path())?;
            }
            continue;
        }
        let Some(id) = name.split('-').next().and_then(|id| id.parse::<u64>().ok()) else {
            continue;
        };
        // Another Tollgate on this computer may have a run with the same number.
        let Some(run) = AgentRun::find(id).await? else { continue };
        // These are there only while they are read, before the change is decided on.
        let read = [GUIDE, CHECK, PROOF]
            .into_iter()
            .find(|what| reading_folder(&run, what).is_ok_and(|folder| folder == item.path()));
        if let Some(what) = read {
            let being_read = match what {
                PROOF => proofs::is_open(run.status),
                _ => run.status == RunStatus::AwaitingApproval,
            };
            if !being_read {
                remove_tree(&item.path())?;
            }
            continue;
        }
        if folder_name(&run).is_ok_and(|expected| expected == name) && coordinator::persons_job(&run).await?.is_none() {
            remove_tree(&item.path())?;
        }
    }
    Ok(())
}

/// Where the person stands with a run that waits for them, for its page. One command is for
/// a whole team.
pub async fn standing(run: &AgentRun) -> laravel::Result<Option<Value>> {
    let Some(job) = open_job(run).await? else {
        return Ok(None);
    };
    Ok(Some(json!({
        "command": typed_for("tollgate:claude", run.team_run_id.unwrap_or(run.id))?,
        "opened_at": job.claimed_at,
        "waits_until": job.created_at + coordinator::patience(JobKind::Person),
    })))
}

/// What a person types in a terminal to run `command` for `run`.
pub fn typed(command: &str, run: &AgentRun) -> laravel::Result<String> {
    typed_for(command, run.id)
}

/// The same, for whatever has the ID `id`.
pub fn typed_for(command: &str, id: u64) -> laravel::Result<String> {
    Ok(format!("{} {command} {id}", program_line()?))
}

/// What `user` types to open the run that waits for them, or to start one if none does.
/// Where others have an account too, it says who they are.
pub async fn typed_by(user: &User) -> laravel::Result<String> {
    let command = format!("{} tollgate:claude", program_line()?);
    Ok(match User::query().count().await? {
        1 => command,
        _ => format!("{command} --as {}", word(Path::new(&user.email))),
    })
}

/// What starts this Tollgate in a terminal, from the folder it runs in.
pub fn program_line() -> laravel::Result<String> {
    let here = std::env::current_dir()?;
    let program = word(&program_here().map_or_else(std::env::current_exe, Ok)?);
    Ok(format!("cd {} && {program}", word(&here)))
}

/// What the person's Claude Code reads a run's source for: to explain the change, to check it
/// against its security lists, and to show the bug it fixes.
pub const GUIDE: &str = "guide";
pub const CHECK: &str = "security";
pub const PROOF: &str = "proof";

/// Where the source is while Claude Code reads it, `what` for.
pub fn reading_folder(run: &AgentRun, what: &str) -> laravel::Result<PathBuf> {
    Ok(own_dir()?.join(format!("{}-{what}", folder_name(run)?)))
}

/// Where the projects of a study are while they are read.
pub fn study_folder(study: &Study) -> laravel::Result<PathBuf> {
    // Another Tollgate on this computer may have a study with the same number.
    let asked = study.created_at.as_second();
    Ok(own_dir()?.join(format!("study-{}-{asked}", study.id)))
}

/// Whether the rules of `project` let a person's own Claude Code read its code.
pub async fn may_read(project: &Project) -> laravel::Result<bool> {
    let levels = rules::in_force(project).await?;
    Ok(rules::combine(&levels).is_ok_and(|rules| rules.own_computer))
}

/// Why Tollgate leaves the person's Claude Code alone now, if it does.
pub async fn stopped(user_id: u64) -> laravel::Result<Option<String>> {
    let account = account(user_id).await?;
    Ok(account.filter(ClaudeAccount::stopped).as_ref().map(stop_reason))
}

pub async fn account(user_id: u64) -> laravel::Result<Option<ClaudeAccount>> {
    ClaudeAccount::first_where(ClaudeAccount::user_id.eq(user_id)).await
}

/// The person's account, made if they have none.
pub async fn account_of(user_id: u64) -> laravel::Result<ClaudeAccount> {
    match account(user_id).await? {
        Some(account) => Ok(account),
        None => create!(ClaudeAccount { user_id }).await,
    }
}

async fn record(user_id: u64, reported: &[PlanUse]) -> laravel::Result<()> {
    if reported.is_empty() {
        return Ok(());
    }
    let mut account = account_of(user_id).await?;
    if reported.iter().all(|used| account.used(used.window()) == Some(*used)) {
        return Ok(());
    }
    for used in reported {
        let resets_at = i64::try_from(used.resets_at())
            .ok()
            .and_then(|seconds| Timestamp::from_second(seconds).ok());
        let percent = Some(i32::from(used.percent()));
        match used.window() {
            Window::FiveHours => {
                update!(account {
                    five_hour_used_percent: percent,
                    five_hour_resets_at: resets_at,
                    reported_at: Some(laravel::now()),
                })
                .await?;
            }
            Window::Week => {
                update!(account {
                    week_used_percent: percent,
                    week_resets_at: resets_at,
                    reported_at: Some(laravel::now()),
                })
                .await?;
            }
        }
    }
    Ok(())
}

/// The limits in what Claude Code gave its status line, if it said. It says so only for a
/// plan, only after its first answer, and may leave either out.
fn reported(status: &Path) -> Vec<PlanUse> {
    let read = || -> Option<Value> { serde_json::from_slice(&fs::read(status).ok()?).ok() };
    let Some(status) = read() else { return Vec::new() };
    let now = u64::try_from(laravel::now().timestamp().as_second()).unwrap_or_default();
    Window::ALL
        .into_iter()
        .filter_map(|window| {
            let limit = &status["rate_limits"][window.field()];
            PlanUse::reported(
                window,
                limit["used_percentage"].as_f64()?,
                limit["resets_at"].as_u64()?,
                now,
            )
        })
        .collect()
}

/// Two reports of one window may differ by seconds in when it resets. Another window's is
/// further away than this.
const SAME_RESET: i64 = 60 * 60;

/// Tells the person once that a limit is reached. Whoever marks the account first tells
/// them, since several of their sessions may be open.
async fn tell_reached(account: &ClaudeAccount) -> laravel::Result<()> {
    let Some(reached) = account.reached() else {
        return Ok(());
    };
    let until = i64::try_from(reached.used.resets_at()).unwrap_or(i64::MAX);
    let (Ok(until), Ok(earlier)) = (
        Timestamp::from_second(until),
        Timestamp::from_second(until.saturating_sub(SAME_RESET)),
    ) else {
        return Ok(());
    };
    let untold = ClaudeAccount::query().filter(
        ClaudeAccount::id.eq(account.id)
            & (ClaudeAccount::told_until.is_null() | ClaudeAccount::told_until.lt(earlier)),
    );
    if update!(untold {
        told_until: Some(until)
    })
    .await?
        == 1
    {
        let person = User::find_or_fail(account.user_id).await?;
        notifications::plan_limit_reached(&person, reached).await;
    }
    Ok(())
}

/// Tells people whose limit has reset since they were told it was reached. Returns how many.
pub async fn tell_resets() -> laravel::Result<usize> {
    let over = ClaudeAccount::query()
        .filter(ClaudeAccount::told_until.le(laravel::now().timestamp()))
        .get()
        .await?;
    let mut told = 0;
    for account in over {
        let still =
            ClaudeAccount::query().filter(ClaudeAccount::id.eq(account.id) & ClaudeAccount::told_until.is_not_null());
        if update!(still { told_until: None }).await? != 1 {
            continue;
        }
        // The other limit is reached too, so nothing goes on yet.
        if account.reached().is_some() {
            tell_reached(&ClaudeAccount::find_or_fail(account.id).await?).await?;
            continue;
        }
        let person = User::find_or_fail(account.user_id).await?;
        notifications::plan_limit_reset(&person, &waiting_for(&person).await?).await;
        told += 1;
    }
    Ok(told)
}

/// Sets the shares at which the person's Claude Code stops. Whoever raised one past what is
/// used knows they can go on, so nobody tells them later.
pub async fn save_shares(user_id: u64, week: Option<i32>, five_hours: Option<i32>) -> laravel::Result<()> {
    let mut account = account_of(user_id).await?;
    update!(account {
        week_limit_percent: week,
        five_hour_limit_percent: five_hours,
    })
    .await?;
    if account.reached().is_none() && account.told_until.is_some() {
        update!(account { told_until: None }).await?;
    }
    Ok(())
}

fn stop_reason(account: &ClaudeAccount) -> String {
    let window = account.stopped_in().unwrap_or(Window::Week);
    let limit = account.share(window).unwrap_or_default();
    let name = match window {
        Window::FiveHours => "Claude 5-hour limit",
        Window::Week => "Claude week",
    };
    match account.used(window) {
        Some(used) => format!(
            "{}% of your {name} is used, and you set Tollgate to stop at {limit}%. Raise the limit under Your accounts, or go on after it resets {}.",
            used.percent(),
            resets_in(used)
        ),
        None => {
            format!("You set Tollgate to stop at {limit}% of your {name}. Raise the limit under Your accounts.")
        }
    }
}

/// What the status line shows.
fn line(run_id: u64, account: Option<&ClaudeAccount>) -> String {
    let mut line = format!("Tollgate run {run_id}");
    for (window, name) in [(Window::Week, "week"), (Window::FiveHours, "5 hours")] {
        let Some((account, used)) = account.and_then(|account| Some((account, account.used(window)?))) else {
            continue;
        };
        line.push_str(&format!(" · {}% of your {name} used", used.percent()));
        match account.share(window) {
            Some(share) => line.push_str(&format!(", stops at {share}%")),
            None if used.percent() >= 100 => line.push_str(&format!(", resets {}", resets_in(used))),
            None => {}
        }
    }
    line.push_str(" · /exit to hand the change over\n");
    line
}

/// The task as Claude Code gets it. It never starts with the ticket's own words, so a
/// ticket can't pass for a command or an option.
fn prompt(run: &AgentRun, project: &Project, read_only: &[String], task: &str, unattended: bool) -> String {
    let then = match unattended {
        true => {
            "Nobody is here to answer, so decide what you must and go on until it is done. You can read and edit files and run nothing: Tollgate runs the checks."
        }
        false => "When it is done, tell me to leave with /exit: Tollgate then checks the change.",
    };
    let mut text = format!(
        "This is Tollgate run {} on {}. Do the task below in this folder, which holds a copy of the source without its Git history. {then}\n",
        run.id, project.name
    );
    if !read_only.is_empty() {
        let shown: Vec<&str> = read_only.iter().take(40).map(String::as_str).collect();
        // What is closed to one agent of several may be another's to change.
        let closed = match run.is_part() {
            true => "Your part of the work may not touch these paths, though another agent's may",
            false => "The rules protect these paths",
        };
        text.push_str(&format!(
            "{closed}. A change that touches one is refused: {}{}\n",
            shown.join(", "),
            if read_only.len() > shown.len() {
                " and more."
            } else {
                "."
            }
        ));
    }
    text.push_str("\nThe task:\n\n");
    text.push_str(task);
    text
}

/// Copies what may be part of the change from `folder` to `outgoing`, never following a
/// symlink, and returns the Git repositories it left out.
fn gather(folder: &Path, control: &Path, seal: &Manifest, outgoing: &Path) -> laravel::Result<Vec<String>> {
    let mut paths: BTreeSet<String> = seal.iter().map(|(path, _)| path.to_string()).collect();
    let mut repositories = Vec::new();
    for path in unignored(folder, control)? {
        let leftover = path == lesson::FILE
            || LEFTOVERS
                .iter()
                .any(|name| path == *name || path.ends_with(&format!("/{name}")));
        match path.strip_suffix('/') {
            Some(repository) => repositories.push(repository.to_string()),
            None if leftover => {}
            None => {
                paths.insert(path);
            }
        }
    }
    fs::create_dir(outgoing)?;
    for path in paths {
        let Some(from) = inside(folder, &path) else { continue };
        let Ok(found) = fs::symlink_metadata(&from) else {
            continue;
        };
        let to = outgoing.join(&path);
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        if found.is_symlink() {
            symlink(fs::read_link(&from)?, &to)?;
        } else if found.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(repositories)
}

/// What Claude Code wrote to the file for lessons in `folder`. A file by that name that came
/// with the source is part of the project like any other.
fn lessons_in(folder: &Path, seal: &Manifest) -> Option<String> {
    let file = folder.join(lesson::FILE);
    let found = fs::symlink_metadata(&file).ok()?;
    let ours = found.is_file() && found.len() <= MAX_ANSWER as u64 && seal.get(lesson::FILE).is_none();
    ours.then(|| fs::read(&file).ok())
        .flatten()
        .map(|written| String::from_utf8_lossy(&written).into_owned())
}

/// `path` in `folder`, unless one of its directories became a symlink: what lies behind it
/// is not the person's change.
fn inside(folder: &Path, path: &str) -> Option<PathBuf> {
    let mut found = folder.to_path_buf();
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        found.push(part);
        if parts.peek().is_some() && !fs::symlink_metadata(&found).is_ok_and(|entry| entry.is_dir()) {
            return None;
        }
    }
    Some(found)
}

/// Every file in `folder` its `.gitignore` files don't hide, read by Git with a Git
/// directory outside it. A repository inside it is named once, with a `/` after it.
fn unignored(folder: &Path, control: &Path) -> laravel::Result<Vec<String>> {
    let git_dir = control.join("git");
    let git = |arguments: &[&std::ffi::OsStr]| -> laravel::Result<Vec<u8>> {
        let mut command = Command::new("git");
        for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("GIT_")) {
            command.env_remove(name);
        }
        let output = command.current_dir(folder).args(arguments).output()?;
        if !output.status.success() {
            return Err(laravel::Error::msg(format!(
                "git could not list the change: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }
        Ok(output.stdout)
    };
    if !git_dir.exists() {
        git(&[
            "init".as_ref(),
            "--quiet".as_ref(),
            "--bare".as_ref(),
            git_dir.as_os_str(),
        ])?;
    }
    let listed = git(&[
        "--git-dir".as_ref(),
        git_dir.as_os_str(),
        "--work-tree".as_ref(),
        folder.as_os_str(),
        "ls-files".as_ref(),
        "--others".as_ref(),
        "--exclude-standard".as_ref(),
        "-z".as_ref(),
    ])?;
    let listed = String::from_utf8(listed)
        .map_err(|_| laravel::Error::msg("a file's name is not valid UTF-8, so it can't be part of a change"))?;
    Ok(listed
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(String::from)
        .collect())
}

/// The variables Claude Code must not inherit: whatever Tollgate's `.env` added, Tollgate's
/// own settings, and every key its model routes use. With one of those keys Claude Code
/// would spend the organization's money instead of the person's plan.
pub async fn withheld() -> laravel::Result<BTreeSet<String>> {
    let mut names: BTreeSet<String> = SECRETS.iter().map(ToString::to_string).collect();
    if let Ok(file) = fs::read_to_string(".env") {
        names.extend(assigned(&file));
    }
    names.extend(
        std::env::vars_os()
            .filter_map(|(name, _)| name.into_string().ok())
            .filter(|name| name.starts_with("TOLLGATE_")),
    );
    let credentials = ModelRoute::query().pluck(ModelRoute::credential).await?;
    names.extend(
        credentials
            .iter()
            .filter_map(|credential| credential.strip_prefix("env:"))
            .map(String::from),
    );
    Ok(names)
}

/// The variables a `.env` file sets.
fn assigned(file: &str) -> Vec<String> {
    file.trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let line = line.strip_prefix("export ").unwrap_or(line);
            let name = line.split_once('=')?.0.trim();
            let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
            plain.then(|| name.to_string())
        })
        .collect()
}

fn own_dir() -> laravel::Result<PathBuf> {
    let set = runs::settings().own_computer_dir.filter(|dir| !dir.trim().is_empty());
    let dir = match set {
        Some(dir) => PathBuf::from(dir.trim()),
        None => std::env::home_dir()
            .ok_or_else(|| laravel::Error::msg("this computer has no home directory: set TOLLGATE_OWN_COMPUTER_DIR"))?
            .join(".tollgate/runs"),
    };
    Ok(std::path::absolute(dir)?)
}

/// A run's folder on this computer, which another Tollgate's run of the same number
/// doesn't share.
fn folder_name(run: &AgentRun) -> laravel::Result<String> {
    let seal_hash = runs::sealed(run)?.hash;
    Ok(format!("{}-{}", run.id, seal_hash.chars().take(12).collect::<String>()))
}

pub fn plain_name(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .take(64)
        .collect();
    if plain.is_empty() { "source".to_string() } else { plain }
}

/// Writes a file whole, so whoever reads it never sees half of it, or removes it.
fn put(path: &Path, content: Option<&str>) -> laravel::Result<()> {
    match content {
        Some(content) if fs::read_to_string(path).is_ok_and(|now| now == content) => Ok(()),
        Some(content) => {
            let next = path.with_extension("next");
            fs::write(&next, content)?;
            Ok(fs::rename(next, path)?)
        }
        None => match fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        },
    }
}

/// `path` as one word for a person to read in a command, quoted only if it needs it.
pub fn word(path: &Path) -> String {
    let plain = path.display().to_string();
    if plain.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+@".contains(c)) {
        plain
    } else {
        quoted(path)
    }
}

/// `path` as one word for `sh`.
fn quoted(path: &Path) -> String {
    format!("'{}'", path.display().to_string().replace('\'', r"'\''"))
}

/// `path` with the characters that mean something in a pattern of Git's escaped.
pub fn literal(path: &str) -> String {
    let mut text = String::new();
    for c in path.chars() {
        if matches!(c, '*' | '?' | '[' | ']' | '\\') {
            text.push('\\');
        }
        text.push(c);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_files_name_what_they_set() {
        let file = "\u{feff}APP_KEY=base64:x\n# HIDDEN=1\nexport ANTHROPIC_API_KEY = \"k\"\n\nnot a line\nA B=1\n";
        assert_eq!(assigned(file), ["APP_KEY", "ANTHROPIC_API_KEY"]);
    }

    #[test]
    fn paths_are_one_word_and_mean_themselves() {
        assert_eq!(quoted(Path::new("/a b/it's")), r"'/a b/it'\''s'");
        assert_eq!(word(Path::new("./target/debug/tollgate")), "./target/debug/tollgate");
        assert_eq!(word(Path::new("/a b/$(x)")), "'/a b/$(x)'");
        assert_eq!(literal("/app/[slug]/*.ts"), r"/app/\[slug\]/\*.ts");
        assert_eq!(plain_name("My app/../x"), "My-app----x");
        assert_eq!(plain_name(".."), "--");
        assert_eq!(plain_name(""), "source");
    }
}
