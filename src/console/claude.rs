use std::ops::ControlFlow::{self, Break, Continue};
use std::time::{Duration, Instant};

use laravel::console::{Choice, Console, command};
use laravel::task;
use tollgate_core::sandbox::Exit;
use tollgate_core::ticket;
use tollgate_core::tree::ChangeKind;

use super::proof::Proving;
use super::{claude_start, claude_team, guide, handing_over, security, take_home};
use crate::actions::claude_sessions::{self, Who};
use crate::actions::own_computer::{self, Held, Made, Next, Session, ended};
use crate::actions::runs;
use crate::models::{AgentRun, ByItself, CodeHost, Project, RunMode, RunStatus, User};
use crate::support::heap;

/// How often a session reads what Claude Code reported.
pub(super) const PULSE: Duration = Duration::from_millis(250);

/// Run Claude Code on this computer, signed in as yourself, for a run that waits for you. If
/// none does, it asks what to do and starts one. When you leave Claude Code, Tollgate takes
/// the change and checks it like any other. For a run that only analyzes, Claude Code reads the
/// code by itself and hands its report in.
#[command("tollgate:claude")]
pub async fn claude(
    /// The run's ID. Without one, the run that waits for you, or a choice if several do.
    run: Option<u64>,
    /// Your email address, if several people have an account on this Tollgate.
    #[arg(long = "as", conflicts_with = "run")]
    person: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    own_computer::tidy().await?;
    let person = match person {
        None => None,
        Some(email) => match User::first_where(User::email.eq(email.to_lowercase())).await? {
            None => {
                console.error(format!("No user has the email address `{email}`."));
                return Ok(2);
            }
            person => person,
        },
    };
    let mut id = match run {
        Some(id) => id,
        None => match choose(console, person).await? {
            Continue(id) => id,
            Break(code) => return Ok(code),
        },
    };
    let Some(version) = own_computer::version() else {
        return Ok(not_here(console));
    };

    // Ctrl+C is for Claude Code, which shares this terminal.
    let _shutdown = console.trap_shutdown()?;
    // A part is worked on with the rest of its team.
    if let Some(team) = AgentRun::find(id).await?.and_then(|run| run.team_run_id) {
        id = team;
    }
    loop {
        let code = match AgentRun::find(id).await? {
            Some(run) if run.has_parts() || run.mode == RunMode::Analyze => {
                heap(|| claude_team::take_on(console, id, &version)).await?
            }
            _ => heap(|| take_on(console, id, &version)).await?,
        };
        let Some(next) = own_computer::next_attempt(id).await? else {
            return Ok(code);
        };
        console.info(format!(
            "Tollgate prepared attempt {} as run {}, told what failed.",
            next.attempt, next.id
        ));
        if !console.confirm("Open it now?").default(true).await? {
            console.info("It waits for you. Run this again to open it.");
            return Ok(code);
        }
        id = next.id;
    }
}

/// Has this terminal alone work on `run`, a whole one, or says who does.
pub(super) async fn hold(console: &mut Console, run: &AgentRun) -> laravel::Result<Option<Held>> {
    if let Some(held) = own_computer::hold(run).await? {
        return Ok(Some(held));
    }
    console.error(match claude_sessions::at_work(run).await? {
        Some(Who::Page(_)) => format!(
            "Claude Code is at work on run {} by itself, started from its page. Watch it there, or stop it first: {}",
            run.id,
            runs::run_url(run.id)
        ),
        _ => "Another terminal is at work on this run. Go on there, or close it first.".to_string(),
    });
    Ok(None)
}

/// Opens run `id` for its person, until they hand it over, leave it for later or give it up.
async fn take_on(console: &mut Console, id: u64, version: &str) -> laravel::Result<u8> {
    let _held = match AgentRun::find(id).await? {
        Some(run) => match hold(console, &run).await? {
            Some(held) => Some(held),
            None => return Ok(1),
        },
        None => None,
    };
    open(console, id, version).await
}

/// The same for a run, or a part of one, that this terminal has to itself already.
pub(super) async fn open(console: &mut Console, id: u64, version: &str) -> laravel::Result<u8> {
    let session = match own_computer::open(id, version).await {
        Ok(session) => session,
        Err(error) => {
            console.error(error.to_string());
            return Ok(1);
        }
    };
    console.info(format!(
        "Run {} on {}: {}",
        session.run.team_run_id.unwrap_or(id),
        session.project.name,
        session.run.ticket.lines().next().unwrap_or_default()
    ));

    if session.run.by_itself == Some(ByItself::MarkedTicket) {
        let from = session.run.ticket_source.as_ref().map(|source| {
            let source = &source.0;
            if source.url.is_empty() {
                &source.reference
            } else {
                &source.url
            }
        });
        console.warn(format!(
            "A marked ticket became this run by itself. Read it before you allow what Claude Code asks{}",
            from.map(|from| format!(": {from}")).unwrap_or_else(|| ".".into())
        ));
    }
    if session.run.by_itself == Some(ByItself::AnsweredRequest) {
        console.warn(
            "The change's pull request was answered, so Tollgate prepared this attempt by itself. Claude Code is told which checks failed and what your team wrote. Once you approve it, it goes to the same pull request.",
        );
    }
    let mut half_done = session.worked_alone();
    if half_done {
        let words = claude_sessions::last_words(&session.run).await?;
        console.info(match &words {
            Some(_) => "Claude Code worked on this by itself before and didn't get it done. It said last:",
            None => "Claude Code worked on this by itself before and didn't get it done.",
        });
        quote(console, words.as_deref());
    }
    let mut worked = Duration::ZERO;
    let mut left = session.left().await?;
    loop {
        // A change from an earlier session may be all there is to hand over.
        let (exit, made) = if let Some(made) = left.take() {
            (Exit::Code(0), made)
        } else {
            let started = Instant::now();
            let exit = work(&session).await?;
            worked += started.elapsed();
            half_done = false;
            (exit, session.made().await?)
        };
        show(console, &made);
        match next(console, &made, half_done).await? {
            Next::GoOn => continue,
            Next::Later => {
                console.info(format!(
                    "Kept in {}. Run this again to go on.",
                    session.folder.display()
                ));
                return Ok(0);
            }
            Next::GiveUp => {
                let person = User::find_or_fail(session.run.requested_by_id).await?;
                own_computer::give_up(&session.run, &person).await?;
                console.info(format!(
                    "Run {id} is stopped, and its files are removed from this computer."
                ));
                return Ok(0);
            }
            Next::HandOver => {
                console.info("Handing the change over. Tollgate checks it now.");
                let handed = session.hand_over(made, exit, worked, None).await?;
                let mut proof = Proving::default();
                let run = handing_over::wait(console, handed, version, &mut proof).await?;
                return follow(console, run, version, &mut proof).await;
            }
        }
    }
}

/// Says how the run stands once its change is handed over, has Claude look at the change as far
/// as whoever sits here wants it to, and goes on once they approved it.
pub(super) async fn follow(
    console: &mut Console,
    run: AgentRun,
    version: &str,
    proof: &mut Proving,
) -> laravel::Result<u8> {
    let code = report(console, &run);
    // The checks may have been too quick to ask before.
    if run.status == RunStatus::AwaitingApproval {
        proof.offer(console, &run, version).await?;
    }
    proof.finish(console, &run).await?;
    // Whoever approves in the browser meanwhile is asked nothing more about the change.
    let now = async || AgentRun::find_or_fail(run.id).await;
    security::offer(console, &now().await?, version).await?;
    guide::offer(console, &now().await?, version).await?;
    go_on(console, run, code).await
}

/// Goes on once the change is approved, if it is for a folder here and someone sits here who can
/// leave. Otherwise `code` is the end of it.
async fn go_on(console: &mut Console, run: AgentRun, code: u8) -> laravel::Result<u8> {
    let project = Project::find_or_fail(run.project_id).await?;
    if run.status == RunStatus::AwaitingApproval && project.code_host == CodeHost::Local && console.is_interactive() {
        return take_home::follow(console, run, &project).await;
    }
    Ok(code)
}

/// Says that this computer has no Claude Code.
pub(super) fn not_here(console: &mut Console) -> u8 {
    console.error(format!(
        "`{}` doesn't start here. Install Claude Code from https://claude.com/claude-code and sign in, or set TOLLGATE_CLAUDE to where it is.",
        runs::settings().claude
    ));
    1
}

/// The run to open when none was named: one that waits, for `person` if they said who they
/// are, or else a new one. Breaks with the exit code if there is none.
async fn choose(console: &mut Console, person: Option<User>) -> laravel::Result<ControlFlow<u8, u64>> {
    let mut waiting = Vec::new();
    for run in own_computer::waiting().await? {
        if person.as_ref().is_some_and(|person| run.requested_by_id != person.id) {
            continue;
        }
        match claude_sessions::at_work(&run).await? {
            Some(Who::Page(_)) => console.info(format!(
                "Claude Code is at work on run {} by itself: {}",
                run.id,
                runs::run_url(run.id)
            )),
            _ => waiting.push(run),
        }
    }
    match &waiting[..] {
        [] => return claude_start::start(console, person).await,
        [only] => return Ok(Continue(only.id)),
        _ => {}
    }
    let choices: Vec<Choice<u64>> = waiting
        .iter()
        .map(|run| {
            let task: String = run.ticket.lines().next().unwrap_or_default().chars().take(70).collect();
            Choice::new(run.id, format!("Run {}: {task}", run.id))
        })
        .collect();
    let first = waiting[0].id;
    Ok(Continue(console.choice("Which run?", choices).default(first).await?))
}

/// Starts Claude Code and stays beside it until the person leaves it.
async fn work(session: &Session) -> laravel::Result<Exit> {
    session.watch().await?;
    let mut claude = session.start(&mut session.command(&own_computer::withheld().await?).await?)?;
    let mut warned = false;
    let status = loop {
        if let Some(status) = claude.try_wait()? {
            break status;
        }
        // Whatever goes wrong with the week, the person's work goes on. Said once, since
        // Claude Code is drawing on the same screen.
        if let Err(error) = session.watch().await
            && !warned
        {
            warned = true;
            tracing::warn!(%error, "could not read what Claude Code reported");
        }
        task::sleep(PULSE).await;
    };
    session.watch().await?;
    Ok(ended(status))
}

/// What Claude Code said last. Nothing in it is hidden or tells the terminal what to do.
pub(super) fn quote(console: &mut Console, words: Option<&str>) {
    let words = ticket::inspect(words.unwrap_or_default()).visible;
    for line in words.lines().take(10) {
        let line: String = line.chars().filter(|c| !c.is_control() || *c == '\t').collect();
        console.line(format!("  {line}"));
    }
}

pub(super) fn show(console: &mut Console, made: &Made) {
    let changes = &made.inspection.changes;
    if changes.is_empty() {
        console.info("Nothing has changed yet.");
    }
    for change in changes.iter().take(50) {
        let mark = match change.kind {
            ChangeKind::Added => "added   ",
            ChangeKind::Modified => "changed ",
            ChangeKind::Deleted => "deleted ",
        };
        console.line(format!("  {mark} {}", change.path));
    }
    if changes.len() > 50 {
        console.line(format!("  and {} more", changes.len() - 50));
    }
    for repository in &made.repositories {
        console.warn(format!(
            "{repository} is a Git repository of its own, so it is left out."
        ));
    }
    for violation in &made.inspection.report.violations {
        console.error(format!("The rules refuse this: {violation}"));
    }
}

/// Asks what to do with what is `made`, which isn't all there is to do if it is `half_done`.
async fn next(console: &mut Console, made: &Made, half_done: bool) -> laravel::Result<Next> {
    let unchanged = made.inspection.changes.is_empty();
    let refused = !made.inspection.report.passed();
    let mut choices = Vec::new();
    if !unchanged {
        choices.push(Choice::new(Next::HandOver, "Hand the change over").hint("Tollgate checks it"));
    }
    choices.extend([
        Choice::new(Next::GoOn, "Go on in Claude Code"),
        Choice::new(Next::Later, "Leave it for later").hint("Your work is kept"),
        Choice::new(Next::GiveUp, "Give the run up").hint("Your work is deleted"),
    ]);
    let usual = if half_done {
        Next::GoOn
    } else if unchanged || refused {
        Next::Later
    } else {
        Next::HandOver
    };
    Ok(console.choice("What next?", choices).default(usual).await?)
}

/// Says how the run stands once its change is handed over.
pub(super) fn report(console: &mut Console, run: &AgentRun) -> u8 {
    let url = runs::run_url(run.id);
    match run.status {
        RunStatus::AwaitingApproval => {
            console.success(format!("The checks passed. Read the change and approve it: {url}"));
            0
        }
        RunStatus::Completed => {
            console.success(match run.mode {
                RunMode::Analyze => format!("The report is ready. Read all of it: {url}"),
                RunMode::Assist | RunMode::Build => format!("The checks passed: {url}"),
            });
            0
        }
        status if runs::is_finished(status) => {
            let failure = run.failure.clone().unwrap_or_default();
            console.error(format!("The run stopped. {failure} {url}"));
            1
        }
        _ => {
            console.success(format!("Handed over. See how it goes: {url}"));
            0
        }
    }
}
