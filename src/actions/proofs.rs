//! Proofs that a bug is gone: steps that show it, run on the code before a change and with it.
//!
//! For a run done with Claude Code on a person's own computer, another Claude Code of theirs
//! writes the steps, on their plan. It gets the task and the code as it was before the change,
//! may only read it, and is told nothing of the change. Tollgate runs the steps on both, in the
//! sandbox the required checks run in, and the trust core says what that means (`proof`).
//!
//! It can begin as soon as there is a change, while the checks run. A run that is decided ends a
//! proof that is still being made. No approval, score or requirement depends on one, and the
//! candidate doesn't bind it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use laravel::db::{self, Json};
use laravel::model::create;
use laravel::time::Timestamp;
use laravel::{cache, task};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tollgate_core::hash::sha256;
use tollgate_core::patch::Patch;
use tollgate_core::proof::{self as core, Again, Answer, Came, Steps, Tried, Verdict, writer_task};
use tollgate_core::sandbox::{Image, Stop};
use tollgate_core::tree::remove_tree;

use crate::actions::agents::Agent;
use crate::actions::rules::Rules;
use crate::actions::runs::{self, RunDirs};
use crate::actions::{guides, journal, own_computer, rules};
use crate::models::{AgentRun, Project, Proof, RunStatus, User};
use crate::support::artifacts::{StoredProof, digest, exit_code};
use crate::support::meanwhile::{self, since};

/// The longest the steps may take on one copy of the code, with getting the project ready.
const LONGEST: Duration = Duration::from_secs(600);

/// How long nothing is heard of a proof that is being made before it counts as gone.
const SILENT_SECONDS: u64 = 60;

const PULSE: Duration = Duration::from_millis(250);

/// What a run is at while a proof of its change is worth making.
const OPEN: [RunStatus; 2] = [RunStatus::Running, RunStatus::AwaitingApproval];

pub fn is_open(status: RunStatus) -> bool {
    OPEN.contains(&status)
}

/// What is done for a proof now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Doing {
    /// Claude Code reads the old code and writes the steps.
    Writing,
    /// The steps run on the code as it was before the change.
    OldCode,
    /// They run on the code with the change.
    NewCode,
}

/// How far a proof is, as whoever makes it last said.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Kept {
    stage: Stage,
    since: Timestamp,
    heard_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stage {
    doing: Doing,
    /// Whether the first steps were no use, and these are others.
    again: bool,
}

/// Where whoever makes a proof marks how far it is, for whoever waits for it.
struct Progress(Mutex<(Stage, Timestamp)>);

impl Progress {
    fn begins() -> Progress {
        let writing = Stage {
            doing: Doing::Writing,
            again: false,
        };
        Progress(Mutex::new((writing, laravel::now().timestamp())))
    }

    fn lock(&self) -> MutexGuard<'_, (Stage, Timestamp)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is(&self, doing: Doing, again: bool) {
        *self.lock() = (Stage { doing, again }, laravel::now().timestamp());
    }

    fn stage(&self) -> Stage {
        self.lock().0
    }

    fn kept(&self) -> Kept {
        let (stage, since) = *self.lock();
        Kept {
            stage,
            since,
            heard_at: laravel::now().timestamp(),
        }
    }
}

/// What came of a proof someone asked for.
pub enum Made {
    /// The steps ran, and this is what they showed.
    Proof(Box<core::Proof>),
    /// There are no steps, and why.
    Nothing(String),
}

/// Why a proof of `run`'s change is nothing to ask for, if it isn't.
fn not_for(run: &AgentRun) -> laravel::Result<Option<String>> {
    if !run.on_own_computer() {
        return Ok(Some(
            "So far, only a run done with Claude Code on your computer gets a proof, on your plan.".into(),
        ));
    }
    if let Some(whole) = run.team_run_id {
        return Ok(Some(format!(
            "Run {} is a part of run {whole}. Ask for the proof of that one, which has the whole change.",
            run.id
        )));
    }
    if !is_open(run.status) || run.patch.is_none() {
        return Ok(Some(format!(
            "Run {} has no change that waits for its checks or its approval.",
            run.id
        )));
    }
    if runs::settings().uses_workers()? {
        return Ok(Some(
            "Your workers run the checks, and they can't make a proof yet.".into(),
        ));
    }
    Ok(None)
}

/// Why no proof of `run`'s change can be made here now, if none can.
pub async fn refusal(run: &AgentRun) -> laravel::Result<Option<String>> {
    if let Some(why) = not_for(run)? {
        return Ok(Some(why));
    }
    let sandbox = runs::sandbox(&Stop::new())?;
    if let Some(why) = rules::for_run(run).await?.sandbox_refusal(sandbox.name()) {
        return Ok(Some(why));
    }
    if let Some(why) = runs::docker_missing().await {
        return Ok(Some(why));
    }
    if making(run).await?.is_some() {
        return Ok(Some(format!(
            "A proof of run {}'s change is being made already.",
            run.id
        )));
    }
    own_computer::stopped(run.requested_by_id).await
}

/// Has Claude Code on this computer write steps that show the bug `run` fixes, and runs them on
/// the code before its change and with it. `None` if nothing of it is kept, because the run was
/// decided first or `stop` was asked for.
pub async fn make(run: &AgentRun, claude_version: &str, stop: &Stop) -> laravel::Result<Option<Made>> {
    if let Some(why) = refusal(run).await? {
        return Err(laravel::abort_with(409, why));
    }
    let progress = Progress::begins();
    let maker = Maker::of(run, stop, &progress).await?;
    let key = key(run.id);
    let working = meanwhile::told(&key, || progress.stage(), || progress.kept(), maker.work());
    let worked = runs::until(|status| !is_open(status), run.id, stop, working).await;
    remove_tree(&maker.root)?;
    remove_tree(&maker.tries)?;
    if stop.asked() || !is_open(AgentRun::find_or_fail(run.id).await?.status) {
        // Its files may have been in the way of whoever removed the run's.
        runs::is_over(run.id).await?;
        return Ok(None);
    }
    keep(run, worked?, claude_version).await
}

/// The ID of the newest proof of `run`'s change, or 0 if nobody asked for one yet.
pub async fn newest(run: &AgentRun) -> laravel::Result<u64> {
    let newest = Proof::query()
        .filter(Proof::agent_run_id.eq(run.id))
        .max(Proof::id)
        .await?;
    Ok(newest.unwrap_or(0))
}

/// What came of the proof that was made after the one with the ID `before`, if one was.
pub async fn made_after(run: &AgentRun, before: u64) -> laravel::Result<Option<Made>> {
    let made = all(run).await?.into_iter().rfind(|read| read.kept.id > before);
    Ok(made.map(|read| match read.proof {
        Some(proof) => Made::Proof(Box::new(proof)),
        None => Made::Nothing(read.kept.why_not.unwrap_or_default()),
    }))
}

/// Why there are no steps to run.
enum No {
    /// Nobody can read the answer, so it is worth asking again.
    Unread(String),
    /// Whoever was asked says that the bug can't be shown here.
    Cannot(String),
    /// Asking again would come to the same.
    Failed(String),
}

/// Steps and what came out of them. They only run on the new code once the bug showed.
struct Shown {
    steps: Steps,
    before: Tried,
    after: Option<Tried>,
}

/// What it takes to make a proof of one run's change.
struct Maker<'a> {
    run: &'a AgentRun,
    patch: Patch,
    image: Image,
    rules: Rules,
    limit: Duration,
    /// Where Claude Code reads the old code.
    root: PathBuf,
    /// Where the steps run, on one copy after the other.
    tries: PathBuf,
    stop: &'a Stop,
    progress: &'a Progress,
}

impl Maker<'_> {
    async fn of<'a>(run: &'a AgentRun, stop: &'a Stop, progress: &'a Progress) -> laravel::Result<Maker<'a>> {
        let project = Project::find_or_fail(run.project_id).await?;
        let checks = Duration::from_secs(runs::settings().check_timeout_seconds);
        Ok(Maker {
            run,
            patch: runs::stored_patch(run)?,
            image: Image::pinned(run.image_in(&project))?,
            rules: rules::for_run(run).await?,
            limit: LONGEST.min(checks),
            root: own_computer::reading_folder(run, own_computer::PROOF)?,
            tries: RunDirs::of(run.id).root.join(format!("proof-{}", std::process::id())),
            stop,
            progress,
        })
    }

    /// The proof, or why there is none. Steps that don't show the bug get one more try.
    async fn work(&self) -> laravel::Result<Result<core::Proof, String>> {
        let source = guides::lay_out(self.run, None, &self.root).await?;
        let first = self.attempt(&source, None).await?;
        let again = match &first {
            Ok(shown) if shown.after.is_none() => Some(Again::NotShown(&shown.steps, &shown.before)),
            Err(No::Unread(why)) => Some(Again::Unread(why)),
            _ => None,
        };
        let last = match again {
            None => first,
            again => match (self.attempt(&source, again).await?, first) {
                // What the first steps came to says more than an answer that is no use.
                (Err(No::Unread(_) | No::Failed(_)), Ok(first)) => Ok(first),
                (second, _) => second,
            },
        };
        Ok(match last {
            Ok(shown) => Ok(self.proof(shown)?),
            Err(No::Unread(why) | No::Failed(why)) => Err(why),
            Err(No::Cannot(why)) => Err(format!("Claude found no way to show it here. {why}")),
        })
    }

    /// Has the steps written and runs them on the old code, and on the new if the bug shows.
    async fn attempt(&self, source: &Path, again: Option<Again<'_>>) -> laravel::Result<Result<Shown, No>> {
        let is_again = again.is_some();
        self.progress.is(Doing::Writing, is_again);
        let Rules { checks, services, .. } = &self.rules;
        // What a person wrote when they sent a change back may tell of it, so the task goes alone.
        let task = writer_task(&self.run.ticket, &self.image, checks, services, self.limit, again);
        fs::write(self.root.join("task"), task)?;
        let answer = task::select! {
            answer = guides::ask(&self.root, source, guides::PATIENCE) => answer?,
            () = asked(self.stop) => Err("it was ended".into()),
        };
        let steps = match answer.map(|answer| Answer::read(&answer)) {
            Ok(Ok(Answer::Steps(steps))) => steps,
            Ok(Ok(Answer::Cannot(why))) => return Ok(Err(No::Cannot(why))),
            Ok(Err(why)) => return Ok(Err(No::Unread(why))),
            Err(why) => return Ok(Err(No::Failed(why))),
        };
        self.progress.is(Doing::OldCode, is_again);
        let before = match self.run_steps(&steps, None).await? {
            Ok(before) => before,
            Err(why) => return Ok(Err(No::Failed(why))),
        };
        let mut after = None;
        if before.came() == Came::Bug {
            self.progress.is(Doing::NewCode, is_again);
            after = match self.run_steps(&steps, Some(self.patch.clone())).await? {
                Ok(after) => Some(after),
                Err(why) => return Ok(Err(No::Failed(why))),
            };
        }
        Ok(Ok(Shown { steps, before, after }))
    }

    /// Runs `steps` on a fresh copy of the sealed source, with `patch` applied if there is one.
    /// Returns what came out, or why the sandbox ran nothing.
    async fn run_steps(&self, steps: &Steps, patch: Option<Patch>) -> laravel::Result<Result<Tried, String>> {
        let sandbox = runs::sandbox(self.stop)?;
        let (sealed, dirs, dest) = (runs::sealed(self.run)?, RunDirs::of(self.run.id), self.tries.clone());
        let (image, services, limit) = (self.image.clone(), self.rules.services.clone(), self.limit);
        let steps = steps.clone();
        task::spawn_blocking(move || {
            let seal = runs::load_seal(&dirs, &sealed)?;
            let tried = core::run(
                &*sandbox,
                &image,
                &seal,
                patch.as_ref(),
                &steps,
                &services,
                &dest,
                limit,
            );
            remove_tree(&dest)?;
            Ok(tried.map_err(|error| error.to_string()))
        })
        .await?
    }

    fn proof(&self, shown: Shown) -> laravel::Result<core::Proof> {
        let sandbox = runs::sandbox(self.stop)?;
        let sealed = runs::sealed(self.run)?;
        Ok(core::Proof {
            seal: digest(&sealed.hash, "seal")?,
            patch: self.patch.digest(),
            tree: self.patch.tree(),
            image: self.image.as_str().to_string(),
            sandbox: sandbox.name().to_string(),
            isolated: sandbox.isolated(),
            services: self.rules.services.used(),
            steps: shown.steps,
            before: shown.before,
            after: shown.after,
        })
    }
}

/// Comes back once `stop` is asked for.
async fn asked(stop: &Stop) {
    while !stop.asked() {
        task::sleep(PULSE).await;
    }
}

/// Keeps what came of a proof, unless the run was decided meanwhile.
async fn keep(
    run: &AgentRun,
    worked: Result<core::Proof, String>,
    claude_version: &str,
) -> laravel::Result<Option<Made>> {
    let kept = db::transaction(async |_tx| {
        // Whoever decides about the run waits for this, or this finds it decided.
        let open = AgentRun::query()
            .filter(AgentRun::id.eq(run.id) & AgentRun::status.is_in(OPEN))
            .lock_for_update()
            .pluck(AgentRun::id)
            .await?;
        if open.is_empty() {
            return Ok(None);
        }
        create!(Proof {
            agent_run_id: run.id,
            agent: Agent::OWN_COMPUTER,
            proof: worked.as_ref().ok().map(|proof| Json(StoredProof::from(proof))),
            why_not: worked.as_ref().err().cloned(),
        })
        .await
        .map(Some)
    })
    .await?;
    if kept.is_none() {
        return Ok(None);
    }
    let mut entry = match &worked {
        Ok(proof) => json!({
            "proof": proof.hash().to_hex(),
            "verdict": proof.verdict().as_str(),
            "steps": sha256(proof.steps.script.as_bytes()).to_hex(),
            "before": exit_code(proof.before.exit),
            "after": proof.after.as_ref().map(|after| exit_code(after.exit)),
        }),
        Err(why) => json!({ "no_proof": why }),
    };
    entry["agent"] = json!(Agent::OWN_COMPUTER);
    entry["claude_code"] = json!(claude_version);
    journal::record(run, "proof.tried", entry).await?;
    Ok(Some(match worked {
        Ok(proof) => Made::Proof(Box::new(proof)),
        Err(why) => Made::Nothing(why),
    }))
}

fn key(run_id: u64) -> String {
    format!("tollgate:proof:{run_id}")
}

/// How far a proof of a run's change is while it is made, as its page shows it.
#[derive(Clone, Debug, Serialize)]
pub struct Making {
    pub doing: Doing,
    /// Whether the first steps were no use, and these are others.
    pub again: bool,
    /// How long it has been doing that.
    pub seconds: u64,
}

impl Making {
    /// The same in a line, for a terminal.
    pub fn says(&self) -> &'static str {
        match (self.doing, self.again) {
            (Doing::Writing, false) => "Claude reads the old code and writes steps that show the bug.",
            (Doing::Writing, true) => "The first steps were no use, so Claude writes others.",
            (Doing::OldCode, _) => "The steps run on the old code.",
            (Doing::NewCode, _) => "The bug showed on the old code. The steps run on the new code now.",
        }
    }
}

pub async fn making(run: &AgentRun) -> laravel::Result<Option<Making>> {
    if !is_open(run.status) {
        return Ok(None);
    }
    let kept = cache::get::<Kept>(&key(run.id)).await?;
    let heard = kept.filter(|kept| since(kept.heard_at) < SILENT_SECONDS);
    Ok(heard.map(|kept| Making {
        doing: kept.stage.doing,
        again: kept.stage.again,
        seconds: since(kept.since),
    }))
}

/// A proof as it was kept, and as the trust core reads it.
struct Read {
    kept: Proof,
    proof: Option<core::Proof>,
}

impl Read {
    fn verdict(&self) -> Option<Verdict> {
        self.proof.as_ref().map(core::Proof::verdict)
    }

    /// Whether it says anything of the change, or else how close it came.
    fn weight(&self) -> u8 {
        match self.verdict() {
            Some(Verdict::Gone | Verdict::StillThere) => 3,
            Some(Verdict::Unclear) => 2,
            Some(Verdict::NotShown) => 1,
            None => 0,
        }
    }

    /// It as the run's page draws it.
    fn drawn(&self) -> Value {
        let proof = self.proof.as_ref();
        json!({
            "by": self.kept.agent,
            "at": self.kept.created_at,
            "verdict": self.verdict().map(Verdict::as_str),
            "no_proof": self.kept.why_not,
            "trouble": proof.and_then(core::Proof::trouble),
            "shows": proof.map(|proof| &proof.steps.shows),
            "not_checked": proof.map(|proof| &proof.steps.not_checked),
            "script": proof.map(|proof| &proof.steps.script),
            "isolated": proof.map(|proof| proof.isolated),
            "before": proof.map(|proof| drawn(&proof.before)),
            "after": proof.and_then(|proof| proof.after.as_ref()).map(drawn),
        })
    }
}

/// Every proof of `run`'s change, oldest first. One of another change than the run has now says
/// nothing of it.
async fn all(run: &AgentRun) -> laravel::Result<Vec<Read>> {
    let kept = Proof::query()
        .filter(Proof::agent_run_id.eq(run.id))
        .order_by(Proof::id.asc())
        .get()
        .await?;
    let mut all = Vec::new();
    for kept in kept {
        let proof = kept.proof.as_ref().map(|proof| core::Proof::try_from(&proof.0));
        let proof = proof.transpose()?;
        let is_of = |proof: &core::Proof| run.patch_hash.as_ref() == Some(&proof.patch.to_hex());
        if proof.as_ref().is_none_or(is_of) {
            all.push(Read { kept, proof });
        }
    }
    Ok(all)
}

/// The one of `all` that stands: the newest of those that say the most, so that a try that
/// failed never hides one that didn't. With it goes the newest that says the opposite, if one
/// does.
fn standing(all: &[Read]) -> Option<(&Read, Option<&Read>)> {
    let stands = all.iter().max_by_key(|read| read.weight())?;
    let another = all
        .iter()
        .rfind(|read| read.weight() == 3 && stands.weight() == 3 && read.verdict() != stands.verdict());
    Some((stands, another))
}

/// What the evidence of `run`'s delivered change says of its proof. `null` if nobody asked for
/// one.
pub async fn for_evidence(run: &AgentRun) -> laravel::Result<Value> {
    let all = all(run).await?;
    let Some((stands, another)) = standing(&all) else {
        return Ok(Value::Null);
    };
    let proof = stands.proof.as_ref();
    Ok(json!({
        "by": stands.kept.agent,
        "verdict": stands.verdict().map(Verdict::as_str),
        "proof": proof.map(|proof| proof.hash().to_hex()),
        "shows": proof.map(|proof| &proof.steps.shows),
        "not_checked": proof.map(|proof| &proof.steps.not_checked),
        "no_proof": stands.kept.why_not,
        "another_said": another.and_then(Read::verdict).map(Verdict::as_str),
    }))
}

/// What whoever explains a run is told of its proof.
#[derive(Default)]
pub struct Explained {
    pub verdict: Option<&'static str>,
    /// What another one comes to that says the opposite.
    pub another: Option<&'static str>,
    /// In the words of the agent and its steps, what they did and what came out.
    pub said: Option<String>,
}

pub async fn explained(run: &AgentRun) -> laravel::Result<Explained> {
    let all = all(run).await?;
    let Some((stands, another)) = standing(&all) else {
        return Ok(Explained::default());
    };
    let Some(proof) = &stands.proof else {
        return Ok(Explained {
            said: stands.kept.why_not.clone(),
            ..Explained::default()
        });
    };
    let after = proof.after.as_ref().map(|after| after.printed.as_str());
    let said = format!(
        "{}\nNot checked: {}\n\nBefore the change they printed:\n{}\n\nWith the change they printed:\n{}",
        proof.steps.shows,
        proof.steps.not_checked,
        proof.before.printed,
        after.unwrap_or("Nothing. They weren't tried with it, because the bug didn't show before."),
    );
    Ok(Explained {
        verdict: Some(proof.verdict().as_str()),
        another: another.and_then(Read::verdict).map(Verdict::as_str),
        said: Some(said),
    })
}

/// The proof of `run`'s change for its page, how far one is that is being made, or how `user`
/// can have one made. `None` if there is nothing to say.
pub async fn shown(run: &AgentRun, user: &User) -> laravel::Result<Option<Value>> {
    let all = all(run).await?;
    let making = making(run).await?;
    // The command names folders on this machine, so only whoever runs it sees it.
    let command = match run.requested_by_id == user.id && not_for(run)?.is_none() {
        true => Some(own_computer::typed("tollgate:proof", run)?),
        false => None,
    };
    if all.is_empty() && making.is_none() && command.is_none() {
        return Ok(None);
    }
    let (stands, another) = standing(&all).unzip();
    Ok(Some(json!({
        "stands": stands.map(Read::drawn),
        "another": another.flatten().map(Read::drawn),
        "reads_like_a_bug": core::reads_like_a_bug(&run.ticket),
        "command": command,
        "making": making,
    })))
}

fn drawn(tried: &Tried) -> Value {
    let things: Vec<Value> = tried
        .things
        .iter()
        .map(|thing| json!({ "did": thing.did, "got": thing.got, "should": thing.should, "right": thing.right }))
        .collect();
    json!({
        "came": tried.came().as_str(),
        "trouble": tried.trouble(),
        "seconds": tried.duration.as_secs(),
        "things": things,
        "left_out": tried.left_out,
        "printed": tried.printed,
    })
}
