use std::process::ExitStatus;
use std::time::{Duration, Instant};

use laravel::console::{Choice, Console, command};
use laravel::task;
use tollgate_core::sandbox::Exit;
use tollgate_core::tree::ChangeKind;

use super::{claude_team, guide};
use crate::actions::own_computer::{self, Made, Next, Session};
use crate::actions::runs;
use crate::models::{AgentRun, ByItself, RunStatus, User};

/// How often a session reads what Claude Code reported.
pub(super) const PULSE: Duration = Duration::from_millis(250);

/// Run Claude Code on this computer, signed in as yourself, for a run that waits for you.
/// When you leave it, Tollgate takes the change and checks it like any other.
#[command("tollgate:claude")]
pub async fn claude(
    /// The run's ID. Without one, the run that waits for you, or a choice if several do.
    run: Option<u64>,
    console: &mut Console,
) -> laravel::Result<u8> {
    own_computer::tidy().await?;
    let mut id = match run {
        Some(id) => id,
        None => match choose(console).await? {
            Some(id) => id,
            None => return Ok(0),
        },
    };
    let Some(version) = own_computer::version() else {
        console.error(format!(
            "`{}` doesn't start here. Install Claude Code from https://claude.com/claude-code and sign in, or set TOLLGATE_CLAUDE to where it is.",
            runs::settings().claude
        ));
        return Ok(1);
    };

    // Ctrl+C is for Claude Code, which shares this terminal.
    let _shutdown = console.trap_shutdown()?;
    // A part is worked on with the rest of its team.
    if let Some(team) = AgentRun::find(id).await?.and_then(|run| run.team_run_id) {
        id = team;
    }
    loop {
        let code = match AgentRun::find(id).await? {
            Some(run) if run.has_parts() => claude_team::take_on(console, id, &version).await?,
            _ => take_on(console, id, &version).await?,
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

/// Opens run `id` for its person, until they hand it over, leave it for later or give it up.
pub(super) async fn take_on(console: &mut Console, id: u64, version: &str) -> laravel::Result<u8> {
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
            (exit, session.made().await?)
        };
        show(console, &made);
        match next(console, &made).await? {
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
                let run = session.hand_over(made, exit, worked, None).await?;
                let code = report(console, &run);
                guide::offer(console, &run, version).await?;
                return Ok(code);
            }
        }
    }
}

/// The run to open when none was named.
async fn choose(console: &mut Console) -> laravel::Result<Option<u64>> {
    let waiting = own_computer::waiting().await?;
    if waiting.len() < 2 {
        if waiting.is_empty() {
            console
                .info("No run is waiting for you. Start one and choose “Claude Code on your computer” as its agent.");
        }
        return Ok(waiting.first().map(|run| run.id));
    }
    let choices: Vec<Choice<u64>> = waiting
        .iter()
        .map(|run| {
            let task: String = run.ticket.lines().next().unwrap_or_default().chars().take(70).collect();
            Choice::new(run.id, format!("Run {}: {task}", run.id))
        })
        .collect();
    let first = waiting[0].id;
    Ok(Some(console.choice("Which run?", choices).default(first).await?))
}

/// Starts Claude Code and stays beside it until the person leaves it.
async fn work(session: &Session) -> laravel::Result<Exit> {
    session.watch().await?;
    let mut claude = session.command(&own_computer::withheld().await?).await?.spawn()?;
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

pub(super) fn ended(status: ExitStatus) -> Exit {
    status.code().map_or(Exit::Signal, Exit::Code)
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

async fn next(console: &mut Console, made: &Made) -> laravel::Result<Next> {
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
    let usual = if unchanged || refused {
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
            console.success(format!("The checks passed: {url}"));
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
