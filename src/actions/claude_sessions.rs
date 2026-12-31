//! A person's own Claude Code, started from the page of a run, with nobody beside it.
//!
//! The button on the page asks for it, and Tollgate starts a program of its own for it, apart
//! from the page (`tollgate:claude-alone`): neither closing the page nor restarting Tollgate ends
//! it. That program has the run to itself, has Claude Code do whatever the run needs of it
//! (`unattended`), hands each change or report over as a terminal does, and goes on with the attempts the
//! rules prepare after failed checks. What the page shows meanwhile is what Claude Code prints.
//!
//! Only the browser of whoever started the run gets this far. The trust core decides who may, and
//! the program does nothing without the session that a press left in the database.

use std::process::Child;
use std::time::{Duration, Instant};

use laravel::console::Shutdown;
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use laravel::{cache, task};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tollgate_core::own_computer::may_start;
use tollgate_core::sandbox::Exit;
use tollgate_core::scope::Violation;

use crate::actions::own_computer::{self, HandedOver, Held, Turn};
use crate::actions::runs::{self, user_identity};
use crate::actions::unattended::{Agents, AtWork, Board, Came, Ended, For, Next, Why};
use crate::actions::{harness, journal, notifications, teams};
use crate::models::{AgentRun, ByItself, ClaudeSession, RunStatus, SessionEnd, User};
use crate::support::awake::Awake;
use crate::support::meanwhile::{self, since};
use crate::support::{apart, program_here};

/// How often the program looks whether there is something to do.
const LOOKS: Duration = Duration::from_millis(250);

/// How long a page waits for the program to begin or to end.
const PATIENCE: Duration = Duration::from_secs(6);

/// How long a program may take to begin before it counts as gone.
const BEGINS_SECONDS: u64 = 20;

/// How long nothing is heard of a program before it counts as gone, where nothing else tells.
const SILENT_SECONDS: u64 = 30;

/// How long the next attempt may take to be there if another program prepares it.
const PREPARES: Duration = Duration::from_secs(15);

/// The most kept of what Claude Code said last, and of what the rules refuse, in characters.
const LONGEST: usize = 4000;

/// What whoever starts Claude Code asks of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// What they add to the task.
    pub note: Option<String>,
    /// Whether it starts from the source, without what is there already.
    pub afresh: bool,
}

/// Who has Claude Code at work on a run.
#[derive(Clone, Debug)]
pub enum Who {
    /// Tollgate's program for this session, started from the run's page.
    Page(Box<ClaudeSession>),
    /// The run's person, in a terminal.
    Terminal,
}

/// What the agents at work on a run do, as whoever watches them last said.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Kept {
    agents: Vec<AtWork>,
    heard_at: Timestamp,
}

/// Why a session ended before its work was done.
pub struct Stop {
    pub why: SessionEnd,
    /// The part of a team that is about.
    pub title: Option<String>,
    pub detail: Option<String>,
    /// What Claude Code said last.
    pub said: Option<String>,
    /// The files it had changed by then.
    pub changed: Vec<String>,
}

impl Stop {
    fn because(why: SessionEnd) -> Stop {
        Stop {
            why,
            title: None,
            detail: None,
            said: None,
            changed: Vec::new(),
        }
    }
}

/// How far a session came with its run.
enum Went {
    /// Claude Code did what there was for it, up to a plan that its person reads first.
    Through,
    /// Another has the run to itself.
    Elsewhere,
    Stopped(Stop),
}

fn key(run_id: u64) -> String {
    format!("own_computer.{run_id}")
}

/// Waits for `working` and tells the page of run `run_id` meanwhile what is on `board`.
pub async fn told<T>(run_id: u64, board: &Board, working: impl Future<Output = T>) -> T {
    let says = || Kept {
        agents: board.read(),
        heard_at: laravel::now().timestamp(),
    };
    meanwhile::told(&key(run_id), || board.read(), says, working).await
}

/// The latest session of `run`, a whole one.
async fn latest(run_id: u64) -> laravel::Result<Option<ClaudeSession>> {
    ClaudeSession::query()
        .filter(ClaudeSession::agent_run_id.eq(run_id))
        .latest(ClaudeSession::id)
        .first()
        .await
}

/// The latest session of `run`, a whole one, unless its person went on with it in a terminal.
async fn from_its_page(run: &AgentRun) -> laravel::Result<Option<ClaudeSession>> {
    match run.in_terminal {
        true => Ok(None),
        false => latest(run.id).await,
    }
}

/// The sessions of run `run_id` that nobody ended.
async fn open_in(run_id: u64) -> laravel::Result<Vec<u64>> {
    let open = ClaudeSession::query()
        .filter(ClaudeSession::agent_run_id.eq(run_id) & ClaudeSession::ended_at.is_null())
        .get()
        .await?;
    Ok(open.iter().map(|session| session.id).collect())
}

/// Ends `sessions`, whose program is gone without a word.
async fn are_gone(sessions: Vec<u64>) -> laravel::Result<()> {
    let gone = ClaudeSession::query().filter(ClaudeSession::id.is_in(sessions) & ClaudeSession::ended_at.is_null());
    update!(gone {
        stopped: Some(SessionEnd::Gone),
        ended_at: Some(laravel::now()),
    })
    .await
    .map(drop)
}

/// Who works on `run`, a whole one that waits for its person's Claude Code. `None` if nobody does.
pub async fn at_work(run: &AgentRun) -> laravel::Result<Option<Who>> {
    let open = latest(run.id)
        .await?
        .filter(|session| session.ended_at.is_none())
        .map(Box::new);
    if own_computer::is_held(run)? {
        return Ok(Some(open.map_or(Who::Terminal, Who::Page)));
    }
    Ok(open.filter(|session| begins(session, run)).map(Who::Page))
}

/// Whether the program of `session` may still be about to begin, which it does once the source of
/// `run` is sealed.
fn begins(session: &ClaudeSession, run: &AgentRun) -> bool {
    session.began_at.is_none() && since(session.created_at.max(run.updated_at)) < BEGINS_SECONDS
}

/// Whether the program at work on the attempt before `run` goes on with `run` by itself.
pub async fn takes_up(run: &AgentRun) -> laravel::Result<bool> {
    let (Some(ByItself::FailedChecks), Some(before)) = (run.by_itself, run.previous_run_id) else {
        return Ok(false);
    };
    let open = latest(before).await?.is_some_and(|session| session.ended_at.is_none());
    // What the attempt before left on disk is gone by now, and with it what the program held.
    let heard = cache::get::<Kept>(&key(before)).await?;
    Ok(open && heard.is_some_and(|kept| since(kept.heard_at) < SILENT_SECONDS))
}

/// Why `user` can't start Claude Code from a page, whatever the run is at. `theirs` says whether
/// they started the run.
pub async fn why_not(theirs: bool, user: &User) -> laravel::Result<Option<String>> {
    if let Err(refusal) = may_start(theirs, User::query().count().await?) {
        return Ok(Some(refusal.to_string()));
    }
    let config = laravel::config();
    if config.workflow.default == "memory" || config.cache.default == "memory" {
        return Ok(Some(
            "Tollgate keeps what it is at in its memory, where no program beside it can reach it. Set WORKFLOW_STORE and CACHE_STORE to database, and start Tollgate again."
                .into(),
        ));
    }
    if !own_computer::is_here() {
        return Ok(Some(not_here()));
    }
    own_computer::stopped(user.id).await
}

pub(crate) fn not_here() -> String {
    format!(
        "Tollgate finds no `{}` on this computer. Install Claude Code from https://claude.com/claude-code and sign in to it, or set TOLLGATE_CLAUDE to where it is.",
        runs::settings().claude
    )
}

/// How it stands with the Claude Code of `user` in `run`, for the run's page. `None` for anyone
/// but whoever started the run.
pub async fn shown(run: &AgentRun, user: &User) -> laravel::Result<Option<Value>> {
    if run.requested_by_id != user.id {
        return Ok(None);
    }
    let run = whole(run).await?;
    let why_not = why_not(true, user).await?;
    let who = at_work(&run).await?;
    let kept = cache::get::<Kept>(&key(run.id)).await?;
    let agents = kept.map(|kept| kept.agents).unwrap_or_default();
    let stopped = match (&who, from_its_page(&run).await?) {
        (None, Some(session)) => stopped(&session, &agents),
        _ => None,
    };
    // What it would be told by the project, before anyone starts it.
    let instructions = match who.is_none() && why_not.is_none() && run.seal_hash.is_some() {
        true => harness::handed(&run).await.map(|handed| harness::told(&handed)),
        false => Ok(Value::Null),
    }
    .unwrap_or_else(|error| {
        tracing::warn!(%error, run = run.id, "could not read what the project tells its agents");
        Value::Null
    });
    let at_work = who.map(|who| match who {
        Who::Page(session) => json!({
            "by": "page",
            "since": session.began_at.unwrap_or(session.created_at),
            "stopping": session.asked_to_stop_at.is_some(),
            "agents": agents,
        }),
        Who::Terminal => json!({ "by": "terminal", "since": null, "stopping": false, "agents": agents }),
    });
    Ok(Some(json!({
        "may_start": why_not.is_none(),
        "why_not": why_not,
        "in_terminal": run.in_terminal,
        "at_work": at_work,
        "stopped": stopped,
        "notes": notes(&run).await?,
        "instructions": instructions,
    })))
}

/// What its person added to the task of `run`, a whole one, in the order they did: for this
/// attempt and for the ones before it. Whoever goes on with it is told all of that.
pub async fn notes(run: &AgentRun) -> laravel::Result<Vec<String>> {
    let mut attempts = vec![run.id];
    let mut before = run.previous_run_id;
    while let Some(id) = before {
        attempts.push(id);
        before = AgentRun::find(id).await?.and_then(|run| run.previous_run_id);
    }
    let sessions = ClaudeSession::query()
        .filter(ClaudeSession::agent_run_id.is_in(attempts) & ClaudeSession::note.is_not_null())
        .order_by(ClaudeSession::id.asc())
        .get()
        .await?;
    Ok(sessions.into_iter().filter_map(|session| session.note).collect())
}

/// What the page of `run` says of the Claude Code that was started from it: what it said when it was
/// done, and whether it goes on with the attempt after this one by itself. `None` where its person
/// worked in a terminal, which may still be open for it.
pub async fn from_page(run: &AgentRun) -> laravel::Result<Option<Value>> {
    if !run.on_own_computer() {
        return Ok(None);
    }
    let Some(session) = from_its_page(&whole(run).await?).await? else {
        return Ok(None);
    };
    // Before there is a change, what it says is a question, and asked where it can be answered.
    let said = session.said.filter(|_| run.patch_hash.is_some() && !run.is_part());
    let goes_on = match AgentRun::first_where(AgentRun::previous_run_id.eq(run.id)).await? {
        Some(next) => {
            let session = from_its_page(&next).await?;
            takes_up(&next).await?
                || matches!(at_work(&next).await?, Some(Who::Page(_)))
                || session.is_some_and(|session| why(&session).is_none())
        }
        None => false,
    };
    Ok(Some(json!({ "said": said, "goes_on": goes_on })))
}

/// Keeps what the Claude Code of `run` said when it was done, also if its session has ended since.
/// Its person has no terminal to read that in where they started it from the page, and where they
/// have one it is between the two.
pub async fn keep_words(run: &AgentRun, said: &str) -> laravel::Result<()> {
    let said = shortened(Some(said.trim())).filter(|said| !said.is_empty());
    if let (Some(mut session), Some(said)) = (from_its_page(run).await?, said) {
        update!(session { said: Some(said) }).await?;
    }
    Ok(())
}

/// What the Claude Code that worked on `run` by itself said last, for its person's terminal.
pub async fn last_words(run: &AgentRun) -> laravel::Result<Option<String>> {
    let session = latest(run.team_run_id.unwrap_or(run.id)).await?;
    Ok(session.and_then(|session| session.said))
}

/// How it stands with the Claude Code of `user` in `run`, for the helper that explains the run to
/// them, and what Claude Code said last.
pub async fn explained(run: &AgentRun, user: &User) -> laravel::Result<(Value, Option<String>)> {
    if !run.on_own_computer() || run.requested_by_id != user.id {
        return Ok((json!(null), None));
    }
    let run = whole(run).await?;
    let waits = own_computer::standing(&run).await?.is_some();
    let who = match waits {
        true => at_work(&run).await?,
        false => None,
    };
    let session = from_its_page(&run).await?;
    let stopped = session.as_ref().filter(|_| waits && who.is_none()).and_then(why);
    let facts = json!({
        "waits_for_them_to_start_it": waits && who.is_none(),
        "at_work": who.map(|who| match who {
            Who::Page(_) => "started from the run's page, with nobody beside it",
            Who::Terminal => "open in a terminal",
        }),
        "stopped_because": stopped,
        "the_run_page_can_start_it": waits && why_not(true, user).await?.is_none(),
    });
    Ok((facts, session.and_then(|session| session.said)))
}

/// Why `session`, which nobody is at work on any more, ended before its work was done.
fn why(session: &ClaudeSession) -> Option<SessionEnd> {
    match session.ended_at {
        Some(_) => session.stopped,
        // One that is gone couldn't say so.
        None => Some(SessionEnd::Gone),
    }
}

/// How `session` stopped, for the run's page, with what was last heard of its `agents`.
fn stopped(session: &ClaudeSession, agents: &[AtWork]) -> Option<Value> {
    let changed = match &session.changed {
        Some(changed) => changed.0.clone(),
        None => agents.iter().flat_map(|agent| agent.changed.clone()).collect(),
    };
    Some(json!({
        "why": why(session)?,
        "title": session.agent_title,
        "detail": session.detail,
        "said": session.said,
        "changed": changed,
        "at": session.ended_at.unwrap_or(session.updated_at),
    }))
}

/// The run its person started: the team's, for one of its parts.
pub async fn whole(run: &AgentRun) -> laravel::Result<AgentRun> {
    match run.team_run_id {
        Some(team) => AgentRun::find_or_fail(team).await,
        None => Ok(run.clone()),
    }
}

/// Records that `user` wants Claude Code to work on `run`, a whole one. Refuses it, for people to
/// read, where the trust core does or where there is nothing for it to do.
pub async fn ask(run: &AgentRun, user: &User, asked: Asked) -> laravel::Result<ClaudeSession> {
    let refuse = |why: String| Err(laravel::abort_with(409, why));
    if let Some(why) = why_not(run.requested_by_id == user.id, user).await? {
        return refuse(why);
    }
    match own_computer::turn(run).await? {
        Turn::Done => return refuse("There is nothing for Claude Code to do in this run.".into()),
        Turn::Decide(_) => {
            return refuse("The team’s plan waits for you. Read it, and start the team on this page.".into());
        }
        Turn::Lead | Turn::Work(_) | Turn::Wait => {}
    }
    // Read before anyone is asked who is at work: another press may leave its session any moment.
    let open = open_in(run.id).await?;
    match at_work(run).await? {
        Some(Who::Page(_)) => return refuse("Claude Code is at work on this run already.".into()),
        Some(Who::Terminal) => {
            return refuse("Claude Code is open for this run in a terminal. Go on there, or close it first.".into());
        }
        None => {}
    }
    // It may be there and not start.
    if task::spawn_blocking(own_computer::version).await?.is_none() {
        return refuse(not_here());
    }
    are_gone(open).await?;
    // They may have wanted a terminal before.
    let mut run = AgentRun::find_or_fail(run.id).await?;
    update!(run { in_terminal: false }).await?;
    let note = asked
        .note
        .map(|note| note.trim().to_string())
        .filter(|note| !note.is_empty());
    let session = create!(ClaudeSession {
        agent_run_id: run.id,
        started_by_id: user.id,
        note: note.clone(),
        afresh: asked.afresh,
    })
    .await?;
    journal::record(
        &run,
        "own_computer.started",
        json!({ "by": user_identity(user.id), "note": note, "afresh": asked.afresh }),
    )
    .await?;
    Ok(session)
}

/// Has Claude Code work on `run`, a whole one, as `user` asks, apart from whatever asked for it.
/// Returns why it doesn't, for people to read, if so.
pub async fn start(run: &AgentRun, user: &User, asked: Asked) -> laravel::Result<Result<(), String>> {
    let session = match ask(run, user, asked).await {
        Ok(session) => session,
        Err(error) if error.status().as_u16() == 409 => return Ok(Err(error.to_string())),
        Err(error) => return Err(error),
    };
    let mut program = match apart::start(&["tollgate:claude-alone", &session.id.to_string()]) {
        Ok(program) => program,
        Err(error) => {
            session.delete().await?;
            let program = program_here().map_or_else(String::new, |here| format!(" {}", here.display()));
            return Ok(Err(format!("Tollgate couldn’t start its program{program}: {error}.")));
        }
    };
    let sealed = AgentRun::find_or_fail(run.id).await?.seal_hash.is_some();
    let begun = has_begun(&mut program, session.id, sealed).await;
    apart::look_after(program);
    begun
}

/// Has Claude Code go on with `run`, a whole one, if it was last started for the run `before`
/// from its page, by `user`. Returns `None` if it wasn't, and otherwise what [`start`] does.
pub async fn go_on(run: &AgentRun, before: u64, user: &User) -> laravel::Result<Option<Result<(), String>>> {
    let theirs = run.on_own_computer() && run.requested_by_id == user.id;
    let before = AgentRun::find_or_fail(before).await?;
    if !theirs || from_its_page(&before).await?.is_none() {
        return Ok(None);
    }
    // It has just moved on, and whoever asks may have read it before that.
    let run = AgentRun::find_or_fail(run.id).await?;
    start(&run, user, Asked::default()).await.map(Some)
}

/// What to say of the Claude Code that was just started for the run `run_id`.
pub async fn begun(run_id: u64) -> laravel::Result<&'static str> {
    Ok(match AgentRun::find_or_fail(run_id).await?.seal_hash {
        Some(_) => "Claude Code is at work.",
        None => "Claude Code begins by itself as soon as Tollgate has the code.",
    })
}

/// Waits a moment until `program` begins with the session `id`. Where the source of the run isn't
/// sealed yet, it is enough that the program doesn't end at once.
async fn has_begun(program: &mut Child, id: u64, sealed: bool) -> laravel::Result<Result<(), String>> {
    let patience = if sealed { PATIENCE } else { Duration::from_secs(1) };
    let asked = Instant::now();
    loop {
        let ended = program.try_wait()?.is_some();
        match ClaudeSession::find(id).await? {
            None => return Ok(Err("Claude Code is at work on this run already.".into())),
            Some(session) if session.began_at.is_some() || session.ended_at.is_some() => return Ok(Ok(())),
            Some(session) if ended => {
                session.delete().await?;
                return Ok(Err(format!(
                    "Tollgate’s program for it ended before it began. {} says why.",
                    apart::log_path().display()
                )));
            }
            Some(_) if asked.elapsed() > patience => return Ok(Ok(())),
            Some(_) => task::sleep(Duration::from_millis(50)).await,
        }
    }
}

/// Stops the Claude Code at work on `run`, a whole one, for `user`, and waits a moment until it
/// did. What it made is kept. Returns why it doesn't, for people to read, if so.
pub async fn stop(run: &AgentRun, user: &User) -> laravel::Result<Result<(), String>> {
    if run.requested_by_id != user.id {
        return Ok(Err(
            "Only whoever started this run can stop their Claude Code. You can stop the run instead.".into(),
        ));
    }
    let mut session = match at_work(run).await? {
        Some(Who::Page(session)) => *session,
        Some(Who::Terminal) => {
            return Ok(Err(
                "Claude Code is open for this run in a terminal. Leave it there with /exit.".into(),
            ));
        }
        None => return Ok(Ok(())),
    };
    let id = session.id;
    update!(session {
        asked_to_stop_at: Some(laravel::now())
    })
    .await?;
    let asked = Instant::now();
    while asked.elapsed() < PATIENCE
        && ClaudeSession::find(id)
            .await?
            .is_some_and(|session| session.ended_at.is_none())
    {
        task::sleep(Duration::from_millis(100)).await;
    }
    Ok(Ok(()))
}

/// Leaves `run`, or the team it is a part of, to the terminal that its person opened it in, until
/// they press the button again.
pub async fn leave_to_terminal(run: &AgentRun) -> laravel::Result<()> {
    let mut run = whole(run).await?;
    // The terminal has the run to itself, so no program is at work on it any more.
    let gone = open_in(run.id).await?;
    if !gone.is_empty() {
        are_gone(gone).await?;
        cache::forget(&key(run.id)).await?;
    }
    if !run.in_terminal {
        update!(run { in_terminal: true }).await?;
    }
    Ok(())
}

/// Has Claude Code do what the session `id` asks for, and then what the attempts after it ask for.
/// Does nothing if there is no such session, or if a program had it before.
pub async fn carry_out(id: u64, shutdown: &Shutdown) -> laravel::Result<()> {
    let mut next = ClaudeSession::first_where(
        ClaudeSession::id.eq(id) & ClaudeSession::began_at.is_null() & ClaudeSession::ended_at.is_null(),
    )
    .await?;
    if next.is_none() {
        return Ok(());
    }
    own_computer::tidy().await?;
    let _awake = Awake::hold();
    while let Some(session) = next.take() {
        let mut program = Program {
            session: &session,
            shutdown,
            board: Board::default(),
            held: None,
            handed: Vec::new(),
        };
        let board = program.board.clone();
        let went = told(session.agent_run_id, &board, program.work()).await;
        // Whoever looks before the session is ended still finds the run held.
        let held = program.held.take();
        let (stop, error) = match went {
            Ok(Went::Elsewhere) => {
                session.delete().await?;
                continue;
            }
            Ok(Went::Stopped(stop)) => (Some(stop), None),
            Ok(Went::Through) => {
                if let Some(attempt) = next_attempt(session.agent_run_id).await? {
                    let session = create!(ClaudeSession {
                        agent_run_id: attempt.id,
                        started_by_id: session.started_by_id,
                    });
                    next = Some(session.await?);
                }
                (None, None)
            }
            Err(error) => {
                // Its person is nowhere near the log.
                let detail = Some(error.to_string());
                let failed = Stop::because(SessionEnd::Failed);
                (Some(Stop { detail, ..failed }), Some(error))
            }
        };
        end(&session, stop.as_ref()).await?;
        // A message may take a while to be sent, and they can go on without waiting for that.
        drop(held);
        if let Some(stop) = &stop
            && is_news(stop.why, session.started_by_id).await?
        {
            notifications::claude_stopped(&AgentRun::find_or_fail(session.agent_run_id).await?, stop).await;
        }
        if let Some(error) = error {
            return Err(error);
        }
    }
    Ok(())
}

/// The attempt the rules prepared after run `run_id` failed its checks, if they did.
async fn next_attempt(run_id: u64) -> laravel::Result<Option<AgentRun>> {
    let began = Instant::now();
    loop {
        if let Some(next) = own_computer::next_attempt(run_id).await? {
            return Ok(Some(next));
        }
        let failed = AgentRun::find_or_fail(run_id).await?.status == RunStatus::Failed;
        // Whatever this program started itself is done by now.
        if !failed || apart::is_possible() || began.elapsed() > PREPARES {
            return Ok(None);
        }
        task::sleep(LOOKS).await;
    }
}

/// Ends `session`, because of `stop` if its work wasn't done.
async fn end(session: &ClaudeSession, stop: Option<&Stop>) -> laravel::Result<()> {
    let run = AgentRun::find_or_fail(session.agent_run_id).await?;
    // It may have handed its change over since, with what it said of that.
    let mut session = ClaudeSession::find_or_fail(session.id).await?;
    let Some(stop) = stop else {
        return update!(session {
            ended_at: Some(laravel::now())
        })
        .await;
    };
    journal::record(&run, "own_computer.stopped", json!({ "why": stop.why })).await?;
    let said = shortened(stop.said.as_deref()).or_else(|| session.said.clone());
    update!(session {
        ended_at: Some(laravel::now()),
        stopped: Some(stop.why),
        agent_title: stop.title.clone(),
        detail: shortened(stop.detail.as_deref()),
        said: said,
        changed: Json(stop.changed.clone()),
    })
    .await
}

/// Whether someone hears that their Claude Code stopped: not if they did it themselves, and not
/// if they were told that a limit of their plan is reached.
async fn is_news(why: SessionEnd, user_id: u64) -> laravel::Result<bool> {
    Ok(match why {
        SessionEnd::Asked | SessionEnd::Share | SessionEnd::Gone => false,
        SessionEnd::NothingLeft => {
            let account = own_computer::account(user_id).await?;
            account.is_none_or(|account| account.told_until.is_none())
        }
        SessionEnd::SignedOut
        | SessionEnd::TooLong
        | SessionEnd::Refused
        | SessionEnd::Nothing
        | SessionEnd::Failed => true,
    })
}

fn shortened(words: Option<&str>) -> Option<String> {
    words.map(|words| words.chars().take(LONGEST).collect())
}

/// Tollgate's program for one session, at work.
struct Program<'a> {
    session: &'a ClaudeSession,
    shutdown: &'a Shutdown,
    board: Board,
    /// The run, once it is ready to be worked on.
    held: Option<Held>,
    /// What was handed over and isn't checked yet.
    handed: Vec<HandedOver>,
}

impl Program<'_> {
    /// Has Claude Code do whatever the run needs of it, until that is all or something stops it.
    async fn work(&mut self) -> laravel::Result<Went> {
        let Some(version) = task::spawn_blocking(own_computer::version).await? else {
            let failed = Stop::because(SessionEnd::Failed);
            return Ok(Went::Stopped(Stop {
                detail: Some(not_here()),
                ..failed
            }));
        };
        loop {
            if let Some(stop) = self.called_off().await? {
                return Ok(Went::Stopped(stop));
            }
            let mut unchecked = Vec::new();
            for mut handed in std::mem::take(&mut self.handed) {
                if !handed.is_done().await? {
                    unchecked.push(handed);
                }
            }
            self.handed = unchecked;

            let run = AgentRun::find_or_fail(self.session.agent_run_id).await?;
            let turn = own_computer::turn(&run).await?;
            // Before that there may be no source, and nothing to have to itself.
            if self.held.is_none() && matches!(turn, Turn::Lead | Turn::Work(_)) {
                self.held = own_computer::hold(&run).await?;
                if self.held.is_none() {
                    return Ok(Went::Elsewhere);
                }
                let mut session = self.session.clone();
                update!(session {
                    began_at: Some(laravel::now())
                })
                .await?;
            }
            let (what, parts) = match turn {
                Turn::Lead => (For::Plan, vec![run.clone()]),
                Turn::Work(parts) => (For::task_of(&run), parts),
                Turn::Decide(_) => return Ok(Went::Through),
                Turn::Done if self.handed.is_empty() && !is_checked(run.status) => return Ok(Went::Through),
                Turn::Done | Turn::Wait => {
                    task::sleep(LOOKS).await;
                    continue;
                }
            };
            if let Some(stop) = self.have(&run, what, parts, &version).await? {
                return Ok(Went::Stopped(stop));
            }
        }
    }

    /// Why it has to stop now, whatever Claude Code does.
    async fn called_off(&self) -> laravel::Result<Option<Stop>> {
        if self.shutdown.is_requested() {
            return Ok(Some(Stop::because(SessionEnd::Gone)));
        }
        let session = ClaudeSession::find(self.session.id).await?;
        let asked = session.is_none_or(|session| session.asked_to_stop_at.is_some());
        Ok(asked.then(|| Stop::because(SessionEnd::Asked)))
    }

    /// Has a Claude Code each work on `parts` of `run`, or on the whole of it, at the same time,
    /// and hands over what they make. Returns why it can't go on after that, if it can't.
    async fn have(
        &mut self,
        run: &AgentRun,
        what: For,
        parts: Vec<AgentRun>,
        version: &str,
    ) -> laravel::Result<Option<Stop>> {
        if let Some(reason) = own_computer::stopped(run.requested_by_id).await? {
            let share = Stop::because(SessionEnd::Share);
            return Ok(Some(Stop {
                detail: Some(reason),
                ..share
            }));
        }
        let mut agents = Agents::on(run, self.board.clone());
        self.start(&mut agents, what, parts, version).await?;
        // Whatever stops one of them, the others get to the end of their work.
        let mut stopped = None;
        loop {
            match agents.next().await? {
                Next::Still => {
                    if let Some(stop) = self.called_off().await? {
                        let left = agents.stop().await;
                        return Ok(Some(Stop {
                            title: left.title,
                            said: left.words,
                            changed: left.changed,
                            ..stop
                        }));
                    }
                    if what == For::Work && stopped.is_none() {
                        let missing = agents.missing(run).await?;
                        self.start(&mut agents, what, missing, version).await?;
                    }
                }
                Next::Ended(ended) => {
                    let stop = self.take(run, *ended).await?;
                    stopped = stopped.or(stop);
                }
                Next::Over => return Ok(None),
                Next::Nobody => return Ok(stopped),
            }
        }
    }

    /// Starts one of `agents` on each of `parts`.
    async fn start(&self, agents: &mut Agents, what: For, parts: Vec<AgentRun>, version: &str) -> laravel::Result<()> {
        let mut ready = Vec::new();
        for part in parts {
            let mut session = match own_computer::open_alone(part.id, version).await {
                Ok(session) => session,
                // Someone stopped the run at the same moment.
                Err(_) if runs::is_over(part.id).await? => continue,
                Err(error) => return Err(error),
            };
            session.ready(self.session.afresh).await?;
            ready.push((session, teams::title_of(&part).await?));
        }
        if ready.is_empty() {
            return Ok(());
        }
        let withheld = own_computer::withheld().await?;
        for (session, title) in ready {
            agents.start(session, title, what, &withheld).await?;
        }
        Ok(())
    }

    /// Hands over what one of them made, or says why there is nothing to hand over.
    async fn take(&mut self, run: &AgentRun, ended: Ended) -> laravel::Result<Option<Stop>> {
        let Ended {
            session,
            title,
            what,
            came,
            worked,
            words: said,
            changed,
        } = ended;
        let (why, detail) = match came {
            // A part may have nothing to change. A whole run without a change is a question.
            Came::Done(made)
                if match what {
                    For::Plan => false,
                    For::Work => !session.run.is_part() && made.inspection.changes.is_empty(),
                    For::Report => said.is_none(),
                } =>
            {
                (SessionEnd::Nothing, None)
            }
            Came::Done(made) => match session.hand_over(made, Exit::Code(0), worked, said).await {
                Ok(handed) => {
                    self.handed.push(handed);
                    return Ok(None);
                }
                // Someone stopped the run at the same moment.
                Err(_) if runs::is_over(run.id).await? => return Ok(None),
                Err(error) => return Err(error),
            },
            Came::Refused(made) => (SessionEnd::Refused, Some(refusals(&made.inspection.report.violations))),
            Came::Stopped(Why::Share(reason)) => (SessionEnd::Share, Some(reason)),
            Came::Stopped(Why::NothingLeft) => (SessionEnd::NothingLeft, None),
            Came::Stopped(Why::SignedOut) => (SessionEnd::SignedOut, None),
            Came::Stopped(Why::TooLong) => (SessionEnd::TooLong, None),
            Came::Stopped(Why::Failed) => (SessionEnd::Failed, None),
        };
        Ok(Some(Stop {
            why,
            title,
            detail,
            said,
            changed,
        }))
    }
}

/// Whether a run at `status` is still being checked.
fn is_checked(status: RunStatus) -> bool {
    matches!(status, RunStatus::Queued | RunStatus::Running)
}

/// What the rules refuse, a line each.
fn refusals(violations: &[Violation]) -> String {
    let lines: Vec<String> = violations.iter().map(ToString::to_string).collect();
    lines.join("\n")
}
