//! Review guides: a change explained to the person who decides about it.
//!
//! Where the rules name an agent, it writes the guide in the sandbox after the reviewers
//! (`reviewers`). For a run done with Claude Code on a person's own computer, that person's
//! Claude Code can write it instead, on their plan. It gets the source with the change
//! applied, may only read it, and starts without the settings, hooks and instructions that
//! are there, since the change itself could have written them.
//!
//! The trust core reads every guide (`guide::Guide`). No approval, score or requirement
//! depends on one, and the candidate doesn't bind it.

use std::fs::{self, File};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use laravel::prelude::*;
use laravel::task;
use serde_json::{Value, json};
use tollgate_core::guide::{Guide, Place, Step, WRITER, guide_task};
use tollgate_core::hash::sha256;
use tollgate_core::patch::Patch;
use tollgate_core::review::MAX_ANSWER;
use tollgate_core::tree::remove_tree;

use crate::actions::agents::Agent;
use crate::actions::own_computer::Running;
use crate::actions::runs::{self, RunDirs};
use crate::actions::{journal, own_computer, project_uses, reviewers, rules};
use crate::models::{AgentRun, ProjectPolicy, ReviewerRun, RunStatus, User};

/// The longest Claude Code may take.
pub const PATIENCE: Duration = Duration::from_secs(600);
const PULSE: Duration = Duration::from_millis(250);

/// What Claude Code is started with: to print one answer, with nothing but reading inside
/// the folder it starts in.
pub(crate) const READ_ONLY: [&str; 6] = [
    "--print",
    "--restricted",
    "--safe-mode",
    "--strict-mcp-config",
    "--no-session-persistence",
    "--tools=Read,Grep,Glob",
];

/// Why `run`'s person can't have a guide written on their computer now, if they can't.
pub async fn refusal(run: &AgentRun) -> laravel::Result<Option<String>> {
    if !run.on_own_computer() {
        return Ok(Some(
            "Only a run done with Claude Code on your computer gets its guide there. For others, the rules name who writes it.".into(),
        ));
    }
    if run.status != RunStatus::AwaitingApproval {
        return Ok(Some(format!("Run {}'s change isn't waiting for approval.", run.id)));
    }
    own_computer::stopped(run.requested_by_id).await
}

/// Whether `run` has a guide that can be read.
pub async fn has(run: &AgentRun) -> laravel::Result<bool> {
    Ok(writer(run)
        .await?
        .is_some_and(|writer| reviewers::guide_of(&writer).is_ok()))
}

pub async fn writer(run: &AgentRun) -> laravel::Result<Option<ReviewerRun>> {
    ReviewerRun::first_where(ReviewerRun::agent_run_id.eq(run.id) & ReviewerRun::name.eq(WRITER)).await
}

/// Has Claude Code on this computer write `run`'s guide, in place of an earlier one.
/// Returns why there is none, if it wrote none.
pub async fn write_here(run: &AgentRun, claude_version: &str) -> laravel::Result<Result<Guide, String>> {
    if let Some(why) = refusal(run).await? {
        return Err(laravel::abort_with(409, why));
    }
    let patch = runs::stored_patch(run)?;
    let task = guide_task(
        &runs::task_with_notes(run),
        &patch,
        &rules::stored_changes(run)?,
        &project_uses::related(run).await?,
    );
    let tree = patch.tree();
    let root = own_computer::reading_folder(run, own_computer::GUIDE)?;
    let answered = read_change(run, patch, &root, task).await?;
    let read = answered.answer.as_deref().map_err(String::clone).and_then(Guide::read);
    // A guide that can be read is worth more than a failed try at a new one.
    if read.is_err() && has(run).await? {
        return Ok(read);
    }
    reviewers::keep_own(run, WRITER, tree, None, &answered).await?;
    journal::record(
        run,
        "guided",
        json!({
            "agent": Agent::OWN_COMPUTER,
            "claude_code": claude_version,
            "no_guide": read.as_ref().err(),
            "answer": answered.hash(),
        }),
    )
    .await?;
    Ok(read)
}

/// What a person's Claude Code answered about a change it could only read.
pub struct Answered {
    /// Its answer, or why there is none.
    pub answer: Result<String, String>,
    pub took: Duration,
}

impl Answered {
    /// The hash of its answer, for the journal.
    pub fn hash(&self) -> Option<String> {
        let answer = self.answer.as_ref().ok()?;
        Some(sha256(answer.as_bytes()).to_hex())
    }
}

/// Lays the source of `run` out in `root` with its change, `patch`, applied, and has the
/// person's Claude Code answer `task` about it. Nothing stays in `root`.
pub async fn read_change(run: &AgentRun, patch: Patch, root: &Path, task: String) -> laravel::Result<Answered> {
    let source = lay_out(run, Some(patch), root).await?;
    fs::write(root.join("task"), task)?;
    let started = Instant::now();
    let answered = ask(root, &source, PATIENCE).await;
    remove_tree(root)?;
    Ok(Answered {
        answer: answered?,
        took: started.elapsed(),
    })
}

/// Lays the source of `run` out in a fresh `root`, for its person alone to read: as it was
/// sealed, or with `patch` applied. Returns the folder it is in.
pub async fn lay_out(run: &AgentRun, patch: Option<Patch>, root: &Path) -> laravel::Result<PathBuf> {
    let (sealed, dirs, root) = (runs::sealed(run)?, RunDirs::of(run.id), root.to_path_buf());
    task::spawn_blocking(move || {
        remove_tree(&root)?;
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&root)?;
        let (seal, source) = (runs::load_seal(&dirs, &sealed)?, root.join("source"));
        match patch {
            Some(patch) => patch.apply(&seal, &source).map(drop)?,
            None => seal.restore(&source)?,
        }
        Ok(source)
    })
    .await?
}

/// Has the person's Claude Code answer the task in `root/task`, in the folder `source`,
/// where it can only read. Returns its answer, or why there is none.
pub async fn ask(root: &Path, source: &Path, patience: Duration) -> laravel::Result<Result<String, String>> {
    let mut command = Command::new(runs::settings().claude);
    command
        .args(READ_ONLY)
        .current_dir(source)
        .stdin(File::open(root.join("task"))?)
        .stdout(File::create(root.join("answer"))?)
        .stderr(Stdio::null());
    for name in own_computer::withheld().await? {
        command.env_remove(name);
    }
    if let Some(failure) = wait(command, patience).await? {
        return Ok(Err(failure));
    }
    let answer = String::from_utf8_lossy(&fs::read(root.join("answer"))?).into_owned();
    if answer.len() > MAX_ANSWER {
        return Ok(Err(format!("its answer is longer than {} KiB", MAX_ANSWER / 1024)));
    }
    Ok(Ok(answer))
}

/// Runs `command` to its end, or says why it didn't get there.
async fn wait(mut command: Command, patience: Duration) -> laravel::Result<Option<String>> {
    let started = Instant::now();
    let mut claude = Running(command.spawn()?);
    while started.elapsed() <= patience {
        if let Some(status) = claude.0.try_wait()? {
            return Ok((!status.success())
                .then(|| "Claude Code stopped with an error. Sign in to it, update it, and try again".to_string()));
        }
        task::sleep(PULSE).await;
    }
    Ok(Some(format!(
        "Claude Code took longer than {} minutes",
        patience.as_secs() / 60
    )))
}

/// `run`'s guide for its page, or how `user` can have one written.
pub async fn shown(run: &AgentRun, user: &User) -> laravel::Result<Option<Value>> {
    let writer = writer(run).await?.filter(|writer| writer.finished_at.is_some());
    // The command names folders on this machine, so only whoever runs it sees it.
    let command = match run.requested_by_id == user.id && refusal(run).await?.is_none() {
        true => Some(own_computer::typed("tollgate:guide", run)?),
        false => None,
    };
    if writer.is_none() && command.is_none() {
        return Ok(None);
    }
    let read = writer.as_ref().map(reviewers::guide_of);
    // It may name a project that isn't for this person to see.
    let mut seen = Vec::new();
    for (other, _) in project_uses::users_of(run.project_id).await? {
        if user.can(ProjectPolicy::view, &other).await? {
            seen.push(other.name);
        }
    }
    Ok(Some(json!({
        "by": writer.as_ref().map(|writer| &writer.agent),
        "at": writer.as_ref().map(|writer| writer.finished_at),
        "guide": read.as_ref().and_then(|read| read.as_ref().ok()).map(|guide| told(guide, &seen)),
        "why_not": read.as_ref().and_then(|read| read.as_ref().err()),
        "command": command,
    })))
}

fn told(guide: &Guide, seen: &[String]) -> Value {
    let place = |place: &Option<Place>| json!(place.as_ref().map(|at| json!({ "path": at.path, "line": at.line })));
    let steps = |steps: &[Step]| -> Vec<Value> {
        steps
            .iter()
            .map(|step| json!({ "text": step.text, "changed": step.changed, "place": place(&step.place) }))
            .collect()
    };
    let parts: Vec<Value> = guide
        .speed
        .parts
        .iter()
        .map(|part| {
            json!({
                "text": part.text,
                "before": part.before,
                "after": part.after,
                "effect": part.effect.as_str(),
                "place": place(&part.place),
            })
        })
        .collect();
    json!({
        "summary": guide.summary,
        "before": steps(&guide.before),
        "after": steps(&guide.after),
        "affects": guide.affects.as_ref().map(|affects| affects.iter().filter(|one| seen.contains(&one.project)).map(|one| json!({ "project": one.project, "text": one.text })).collect::<Vec<_>>()),
        "speed": {
            "effect": guide.speed.effect.as_str(),
            "summary": guide.speed.summary,
            "parts": parts,
        },
    })
}
