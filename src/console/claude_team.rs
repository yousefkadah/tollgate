//! `tollgate:claude` where nobody has to sit beside Claude Code. For a task that a team of agents
//! shares, one command has it plan, asks about the plan, and then works on the parts of each step
//! at the same time. For a run that only analyzes, it reads the code and hands its report in.

use std::time::{Duration, Instant};

use laravel::console::{Choice, Console, PromptError};
use laravel::task;
use tollgate_core::sandbox::Exit;

use super::claude::{PULSE, follow, hold, open as open_one, quote, show};
use super::handing_over;
use super::proof::Proving;
use crate::actions::claude_sessions::told;
use crate::actions::own_computer::{self, Decided, Session, Turn};
use crate::actions::unattended::{Agents, Board, Came, Ended, For, Next};
use crate::actions::{runs, teams};
use crate::models::{AgentRun, RunMode, TeamPlan, User};
use crate::support::heap;

/// How long to stay while Tollgate is busy and no agent has anything to do.
const STAYS: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Retry {
    Again,
    Later,
    GiveUp,
}

/// Works on the run `id`, with its team if it has one, until all is done or its person leaves it.
pub(super) async fn take_on(console: &mut Console, id: u64, version: &str) -> laravel::Result<u8> {
    let mut waited: Option<Instant> = None;
    let mut proof = Proving::default();
    let mut held = None;
    loop {
        let run = AgentRun::find_or_fail(id).await?;
        let turn = own_computer::turn(&run).await?;
        if !matches!(turn, Turn::Wait) {
            waited = None;
        }
        // Before that there may be no source, and nothing to have to itself.
        if held.is_none() && matches!(turn, Turn::Lead | Turn::Work(_)) {
            held = hold(console, &run).await?;
            if held.is_none() {
                return Ok(1);
            }
        }
        // The run's page says what they do as well.
        let board = Board::default();
        let left = match turn {
            Turn::Lead => {
                let planning = heap(|| read(console, &run, For::Plan, version, &mut proof, &board));
                told(id, &board, planning).await?
            }
            Turn::Work(_) if run.mode == RunMode::Analyze => {
                let reading = heap(|| read(console, &run, For::Report, version, &mut proof, &board));
                told(id, &board, reading).await?
            }
            Turn::Decide(team) => heap(|| decide(console, &run, *team)).await?,
            Turn::Work(parts) => {
                let working = heap(|| work(console, &run, parts, version, &mut proof, &board));
                told(id, &board, working).await?
            }
            Turn::Wait => {
                if waited.get_or_insert_with(Instant::now).elapsed() > STAYS {
                    console.info(format!(
                        "Tollgate is still busy with it. See how it goes, and run this again when it waits for you: {}",
                        runs::run_url(id)
                    ));
                    Some(0)
                } else {
                    task::sleep(PULSE).await;
                    None
                }
            }
            Turn::Done => Some(heap(|| follow(console, run, version, &mut proof)).await?),
        };
        if let Some(code) = left {
            return Ok(code);
        }
    }
}

async fn open(console: &mut Console, run: &AgentRun, version: &str) -> laravel::Result<Option<Session>> {
    match own_computer::open(run.id, version).await {
        Ok(session) => Ok(Some(session)),
        Err(error) => {
            console.error(error.to_string());
            Ok(None)
        }
    }
}

/// Has Claude Code read the code, to split the task or to report what it found.
async fn read(
    console: &mut Console,
    run: &AgentRun,
    what: For,
    version: &str,
    proof: &mut Proving,
    board: &Board,
) -> laravel::Result<Option<u8>> {
    let Some(session) = open(console, run, version).await? else {
        return Ok(Some(1));
    };
    console.info(format!(
        "Run {} on {}: {}",
        run.id,
        session.project.name,
        run.ticket.lines().next().unwrap_or_default()
    ));
    let reports = what == For::Report;
    console.info(match reports {
        true => "Claude Code reads the code and reports what it finds. It changes nothing. This takes a few minutes.",
        false => "Claude Code reads the code and plans who does what. It changes nothing. This takes a few minutes.",
    });
    let mut agents = Agents::on(run, board.clone());
    let withheld = own_computer::withheld().await?;
    agents.start(session, None, what, &withheld).await?;
    let reader = loop {
        match agents.next().await? {
            Next::Ended(reader) => break *reader,
            Next::Still => {}
            Next::Over | Next::Nobody => return Ok(None),
        }
    };
    let missing = if reports {
        "There is no report."
    } else {
        "There is no plan."
    };
    match reader.came {
        Came::Done(_) if reports && reader.words.is_none() => {
            console.error(format!("{missing} Claude Code ended without a word."));
            retry(console, run).await
        }
        // It could only read, so there is nothing the rules refuse.
        Came::Done(made) | Came::Refused(made) => {
            if reports {
                quote(console, reader.words.as_deref());
            }
            let handed = reader
                .session
                .hand_over(made, Exit::Code(0), reader.worked, reader.words)
                .await?;
            handing_over::wait(console, handed, version, proof).await?;
            Ok(None)
        }
        Came::Stopped(why) => {
            console.error(format!("{missing} {}", why.says()));
            quote(console, reader.words.as_deref());
            retry(console, run).await
        }
    }
}

/// Shows the plan and asks what to do with it.
async fn decide(console: &mut Console, run: &AgentRun, team: TeamPlan) -> laravel::Result<Option<u8>> {
    let mut choices = Vec::new();
    match &team.plan {
        Some(plan) => {
            console.line("");
            console.info(format!("The plan: {}", plan.summary));
            let steps = plan.parts.iter().map(|part| part.step).max().unwrap_or(1);
            for step in 1..=steps {
                let parts: Vec<_> = plan.parts.iter().filter(|part| part.step == step).collect();
                console.line(match parts.len() {
                    1 => format!("  Step {step}"),
                    at_once => format!("  Step {step}, {at_once} agents at the same time"),
                });
                for part in parts {
                    console.line(format!("    {}  ({})", part.title, part.paths.join(", ")));
                }
            }
            console.line("");
            choices.push(Choice::new(
                Decided::Start,
                match plan.parts.len() {
                    1 => "Start the agent".to_string(),
                    agents => format!("Start the {agents} agents"),
                },
            ));
        }
        None => console.warn(format!(
            "There is no plan: {}.",
            team.failure.as_deref().unwrap_or("Claude Code gave none")
        )),
    }
    choices.push(Choice::new(
        Decided::Alone,
        match run.tests_first {
            true => "One agent writes all the code",
            false => "One agent does it all",
        },
    ));
    choices.push(Choice::new(Decided::Later, "Read or change it in the browser").hint("Nothing starts yet"));
    // With nobody there to ask, the plan goes on waiting: only a person starts it.
    let decided = match console.choice("Start?", choices).await {
        Err(PromptError::NonInteractive(_)) => Decided::Later,
        decided => decided?,
    };
    let choice = match decided {
        Decided::Start => teams::Choice::AsPlanned,
        Decided::Alone => teams::Choice::Alone,
        Decided::Later => {
            console.info(format!(
                "The plan waits for you: {}. Start it there or here, then run this again.",
                runs::run_url(run.id)
            ));
            return Ok(Some(0));
        }
    };
    let person = User::find_or_fail(run.requested_by_id).await?;
    if let Err(error) = teams::begin(run, &person, choice).await {
        console.error(error.to_string());
        return Ok(Some(1));
    }
    Ok(None)
}

/// Works on `parts` at the same time and hands each over as it is done.
async fn work(
    console: &mut Console,
    run: &AgentRun,
    parts: Vec<AgentRun>,
    version: &str,
    proof: &mut Proving,
    board: &Board,
) -> laravel::Result<Option<u8>> {
    if let [only] = &parts[..]
        && !teams::unattended(only).await?
    {
        // The person sits beside it, as with any run of one agent.
        if run.tests_first {
            console.info("The tests are there. Claude Code writes the code for them now, and can’t change them.");
        }
        return heap(|| open_one(console, only.id, version)).await.map(Some);
    }

    let mut agents = Agents::on(run, board.clone());
    if !heap(|| start(console, &mut agents, parts, version)).await? {
        return Ok(Some(1));
    }
    console.line(format!("  Follow it on {}", runs::run_url(run.id)));

    let mut failed = false;
    loop {
        match agents.next().await? {
            Next::Ended(ended) => failed |= !heap(|| finish(console, *ended, version, proof)).await?,
            Next::Still if failed => {}
            Next::Still => {
                let missing = agents.missing(run).await?;
                failed = !heap(|| start(console, &mut agents, missing, version)).await?;
            }
            // Stopped in the browser, or by a part that was refused.
            Next::Over => return Ok(None),
            Next::Nobody => break,
        }
    }
    if failed { retry(console, run).await } else { Ok(None) }
}

/// Starts an agent on each of `parts`, from where an earlier one left it. Returns whether it could.
async fn start(
    console: &mut Console,
    agents: &mut Agents,
    parts: Vec<AgentRun>,
    version: &str,
) -> laravel::Result<bool> {
    let mut sessions = Vec::new();
    for part in &parts {
        let Some(mut session) = open(console, part, version).await? else {
            return Ok(false);
        };
        session.ready(false).await?;
        sessions.push((session, teams::title_of(part).await?.unwrap_or_default()));
    }
    if sessions.is_empty() {
        return Ok(true);
    }
    let withheld = own_computer::withheld().await?;
    for (session, title) in sessions {
        console.info(format!("Working on “{title}”"));
        agents.start(session, Some(title), For::Work, &withheld).await?;
    }
    Ok(true)
}

/// Takes what one part's Claude Code made, unless it stopped early or did what the rules or
/// its part don't allow.
async fn finish(console: &mut Console, one: Ended, version: &str, proof: &mut Proving) -> laravel::Result<bool> {
    let title = one.title.unwrap_or_default();
    let made = match one.came {
        Came::Done(made) => made,
        Came::Refused(made) => {
            console.error(format!("“{title}” changed what it may not:"));
            show(console, &made);
            return Ok(false);
        }
        Came::Stopped(why) => {
            console.error(format!("“{title}” stopped before it was done. {}", why.says()));
            quote(console, one.words.as_deref());
            return Ok(false);
        }
    };
    console.success(format!(
        "“{title}” is done, with {}",
        match made.inspection.changes.len() {
            0 => "nothing to change".to_string(),
            1 => "1 file changed".to_string(),
            files => format!("{files} files changed"),
        }
    ));
    let handed = one
        .session
        .hand_over(made, Exit::Code(0), one.worked, one.words)
        .await?;
    handing_over::wait(console, handed, version, proof).await?;
    Ok(true)
}

/// What to do when an agent didn't get there. What the others made is kept.
async fn retry(console: &mut Console, run: &AgentRun) -> laravel::Result<Option<u8>> {
    let choices = vec![
        Choice::new(Retry::Again, "Try again").hint("What is done stays done"),
        Choice::new(Retry::Later, "Leave it for later"),
        Choice::new(Retry::GiveUp, "Give the run up"),
    ];
    match console.choice("What next?", choices).default(Retry::Later).await? {
        Retry::Again => Ok(None),
        Retry::Later => {
            console.info("It waits for you. Run this again to go on.");
            Ok(Some(0))
        }
        Retry::GiveUp => {
            let person = User::find_or_fail(run.requested_by_id).await?;
            own_computer::give_up(run, &person).await?;
            console.info(format!(
                "Run {} is stopped, and its files are removed from this computer.",
                run.id
            ));
            Ok(Some(0))
        }
    }
}
