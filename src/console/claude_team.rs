//! `tollgate:claude` for a task that a team of agents shares: one command has Claude Code
//! plan, asks about the plan, and then works on the parts of each step at the same time.

use std::process::Child;
use std::time::{Duration, Instant};

use laravel::console::{Choice, Console, PromptError};
use laravel::task;
use tollgate_core::sandbox::Exit;

use super::claude::{PULSE, ended, go_on, report, show, take_on as take_on_one};
use super::{guide, handing_over, security};
use crate::actions::own_computer::{self, Decided, Made, Session, Turn};
use crate::actions::{runs, teams};
use crate::models::{AgentRun, TeamPlan, User};

/// How long to stay while Tollgate is busy and no agent has anything to do.
const STAYS: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Retry {
    Again,
    Later,
    GiveUp,
}

/// One part's Claude Code while it works.
struct Working {
    session: Session,
    title: String,
    claude: Running,
    since: Instant,
}

/// A Claude Code that never outlives this command.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Works on the run `id` with its team until its agents are done, or its person leaves it.
pub(super) async fn take_on(console: &mut Console, id: u64, version: &str) -> laravel::Result<u8> {
    let mut waited: Option<Instant> = None;
    loop {
        let run = AgentRun::find_or_fail(id).await?;
        let turn = own_computer::turn(&run).await?;
        if !matches!(turn, Turn::Wait) {
            waited = None;
        }
        let left = match turn {
            Turn::Lead => plan(console, &run, version).await?,
            Turn::Decide(team) => decide(console, &run, *team).await?,
            Turn::Work(parts) => work(console, &run, parts, version).await?,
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
            Turn::Done => {
                let code = report(console, &run);
                security::offer(console, &run, version).await?;
                guide::offer(console, &run, version).await?;
                Some(go_on(console, run, code).await?)
            }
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

/// Has Claude Code read the code and split the task.
async fn plan(console: &mut Console, run: &AgentRun, version: &str) -> laravel::Result<Option<u8>> {
    let Some(session) = open(console, run, version).await? else {
        return Ok(Some(1));
    };
    console.info(format!(
        "Run {} on {}: {}",
        run.id,
        session.project.name,
        run.ticket.lines().next().unwrap_or_default()
    ));
    console.info("Claude Code reads the code and plans who does what. It changes nothing. This takes a few minutes.");
    let started = Instant::now();
    match session.plan().await? {
        Ok(answer) => {
            let made = session.made().await?;
            let handed = session
                .hand_over(made, Exit::Code(0), started.elapsed(), Some(answer))
                .await?;
            handing_over::wait(console, handed).await?;
            Ok(None)
        }
        Err(why) => {
            console.error(format!("There is no plan: {why}."));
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
) -> laravel::Result<Option<u8>> {
    if let [only] = &parts[..]
        && !teams::unattended(only).await?
    {
        // The person sits beside it, as with any run of one agent.
        if run.tests_first {
            console.info("The tests are there. Claude Code writes the code for them now, and can’t change them.");
        }
        return take_on_one(console, only.id, version).await.map(Some);
    }

    let mut sessions = Vec::new();
    for part in &parts {
        let Some(session) = open(console, part, version).await? else {
            return Ok(Some(1));
        };
        sessions.push((session, teams::title_of(part).await?.unwrap_or_default()));
    }
    let Some(_held) = own_computer::hold(run)? else {
        console.error("Another terminal is at work on this team. Go on there, or close it first.");
        return Ok(Some(1));
    };
    for (session, _) in &sessions {
        session.begin_again().await?;
    }
    let withheld = own_computer::withheld().await?;
    let mut working = Vec::new();
    for (session, title) in sessions {
        let claude = Running(session.unattended(&withheld)?.spawn()?);
        console.info(format!("Working on “{title}”"));
        working.push(Working {
            session,
            title,
            claude,
            since: Instant::now(),
        });
    }
    console.line(format!("  Follow it on {}", runs::run_url(run.id)));

    let mut failed = false;
    let mut looked = Instant::now();
    while !working.is_empty() {
        let mut still = Vec::new();
        for mut one in working {
            let exit = match one.claude.0.try_wait()? {
                Some(status) => ended(status),
                None if one.since.elapsed() > one.session.patience() => Exit::Signal,
                None => {
                    still.push(one);
                    continue;
                }
            };
            failed |= !finish(console, one, exit).await?;
        }
        working = still;
        if looked.elapsed() > Duration::from_secs(1) {
            looked = Instant::now();
            // Stopped in the browser, or by a part that was refused.
            if runs::is_over(run.id).await? {
                drop(working);
                own_computer::tidy().await?;
                return Ok(None);
            }
            for one in &working {
                one.session.watch().await?;
            }
        }
        task::sleep(PULSE).await;
    }
    if failed { retry(console, run).await } else { Ok(None) }
}

/// Takes what one part's Claude Code made, unless it stopped early or did what the rules or
/// its part don't allow.
async fn finish(console: &mut Console, one: Working, exit: Exit) -> laravel::Result<bool> {
    drop(one.claude);
    let made: Made = one.session.made().await?;
    let title = one.title;
    if exit != Exit::Code(0) {
        console.error(format!("“{title}” stopped before it was done."));
        return Ok(false);
    }
    if !made.inspection.report.passed() {
        console.error(format!("“{title}” changed what it may not:"));
        show(console, &made);
        return Ok(false);
    }
    console.success(format!(
        "“{title}” is done, with {}",
        match made.inspection.changes.len() {
            0 => "nothing to change".to_string(),
            1 => "1 file changed".to_string(),
            files => format!("{files} files changed"),
        }
    ));
    let said = one.session.said();
    let handed = one.session.hand_over(made, exit, one.since.elapsed(), said).await?;
    handing_over::wait(console, handed).await?;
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
