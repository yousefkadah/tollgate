use std::process::Child;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use laravel::console::{Console, Signal, command};
use laravel::task;
use tollgate_core::proof::{Verdict, reads_like_a_bug};
use tollgate_core::sandbox::Stop;

use super::claude::PULSE;
use crate::actions::own_computer;
use crate::actions::proofs::{self, Made};
use crate::actions::runs::run_url;
use crate::models::AgentRun;
use crate::support::apart;

/// How often it looks how far the proof is.
const LOOKS: Duration = Duration::from_secs(1);

/// Have your own Claude Code show the bug a run fixes, on the code before its change and with
/// it. It gets the task and the old code, never the change. The proof counts for nothing: you
/// still decide.
#[command("tollgate:proof")]
pub async fn proof(
    /// The run's ID.
    run: u64,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(run) = AgentRun::find(run).await? else {
        console.error(format!("There is no run {run}."));
        return Ok(1);
    };
    let Some(version) = own_computer::version() else {
        console.error("Claude Code doesn't start here. Install it from https://claude.com/claude-code and sign in.");
        return Ok(1);
    };
    if let Some(why) = proofs::refusal(&run).await? {
        console.error(why);
        return Ok(1);
    }
    // A terminal starts this apart from itself, and then nobody sits here.
    if !console.is_interactive() {
        return make_here(console, &run, &version).await;
    }
    let mut proving = Proving::default();
    proving.begin(console, &run, &version).await?;
    proving.finish(console, &run).await?;
    Ok(0)
}

/// Makes the proof in this program, and stays until it is done. Ctrl+C ends it.
async fn make_here(console: &mut Console, run: &AgentRun, version: &str) -> laravel::Result<u8> {
    let stop = Stop::new();
    let pressed = stop.clone();
    console.trap(Signal::Interrupt, move |_| pressed.ask())?;
    console.info("Claude Code reads the old code and writes steps that show the bug. This takes a few minutes.");
    let made = proofs::make(run, version, &stop).await?;
    tell(console, run, made).await
}

/// The proof of one change, as a terminal asks about it and waits for it. Another program makes
/// it, so closing the terminal ends nothing.
#[derive(Default)]
pub(super) struct Proving {
    asked: bool,
    at_work: Option<AtWork>,
}

/// The program that makes a proof.
struct AtWork {
    program: Child,
    /// The newest proof there was when it began.
    before: u64,
}

impl Proving {
    /// Asks once whether to make one, if the task reads like a bug and nobody has one made yet.
    pub async fn offer(&mut self, console: &mut Console, run: &AgentRun, version: &str) -> laravel::Result<()> {
        let asks = !self.asked
            && reads_like_a_bug(&run.ticket)
            && proofs::refusal(run).await?.is_none()
            && proofs::newest(run).await? == 0;
        if !asks {
            return Ok(());
        }
        self.asked = true;
        let yes = console
            .confirm("This reads like a bug. Have Claude show it on the old code and on the new? It uses a little of your plan.")
            .default(true)
            .await?;
        if yes {
            self.begin(console, run, version).await?;
        }
        Ok(())
    }

    /// Has it made apart from this terminal, as the checks are, or here if that can't be.
    async fn begin(&mut self, console: &mut Console, run: &AgentRun, version: &str) -> laravel::Result<()> {
        let before = proofs::newest(run).await?;
        let started = apart::is_possible().then(|| apart::start(&["tollgate:proof", &run.id.to_string()]));
        match started {
            Some(Ok(program)) => {
                self.at_work = Some(AtWork { program, before });
                console.info("The proof goes on without this terminal too.");
                return Ok(());
            }
            Some(Err(error)) => tracing::warn!(%error, run = run.id, "the proof is made in this terminal"),
            None => {}
        }
        if let Err(error) = make_here(console, run, version).await {
            nothing(console, &error.to_string());
        }
        Ok(())
    }

    /// How far it is, in a line. Empty if there is none.
    pub async fn says(&mut self, run: &AgentRun) -> laravel::Result<&'static str> {
        let Some(at_work) = &mut self.at_work else {
            return Ok("");
        };
        match at_work.is_done()? {
            true => Ok("The proof is done."),
            false => far(run).await,
        }
    }

    /// Whether whoever leaves now leaves one behind that goes on.
    pub fn leave(&mut self) -> bool {
        self.at_work.take().is_some()
    }

    /// Stays until it is made, if there is one, and says what came out. Ctrl+C goes on without.
    pub async fn finish(&mut self, console: &mut Console, run: &AgentRun) -> laravel::Result<()> {
        let Some(mut at_work) = self.at_work.take() else {
            return Ok(());
        };
        if !at_work.is_done()? {
            let leaves = Arc::new(AtomicBool::new(false));
            let pressed = Arc::clone(&leaves);
            console.trap(Signal::Interrupt, move |_| pressed.store(true, Ordering::Relaxed))?;
            let mut shown = console.spinner(far(run).await?)?;
            shown.hint("Ctrl+C goes on without waiting for it.");
            let mut looked = Instant::now();
            while !at_work.is_done()? {
                if leaves.load(Ordering::Relaxed) {
                    return Ok(shown.cancel("The proof will be on the run's page.")?);
                }
                if looked.elapsed() >= LOOKS {
                    looked = Instant::now();
                    shown.message(far(run).await?);
                }
                task::sleep(PULSE).await;
            }
            shown.finish("The proof is done.")?;
        }
        let made = proofs::made_after(run, at_work.before).await?;
        tell(console, run, made).await?;
        Ok(())
    }
}

impl AtWork {
    fn is_done(&mut self) -> laravel::Result<bool> {
        Ok(self.program.try_wait()?.is_some())
    }
}

/// How far the proof is that another program makes.
async fn far(run: &AgentRun) -> laravel::Result<&'static str> {
    let making = proofs::making(run).await?;
    Ok(making.map_or("The proof begins.", |making| making.says()))
}

/// Says what came of the proof. It is on the run's page, with everything the steps showed.
async fn tell(console: &mut Console, run: &AgentRun, made: Option<Made>) -> laravel::Result<u8> {
    let url = run_url(run.id);
    let proof = match made {
        Some(Made::Proof(proof)) => proof,
        Some(Made::Nothing(why)) => return Ok(nothing(console, &why)),
        None if proofs::is_open(AgentRun::find_or_fail(run.id).await?.status) => {
            let log = apart::log_path();
            return Ok(nothing(
                console,
                &format!("it was ended before it was done. If nobody did, see {}", log.display()),
            ));
        }
        None => {
            console.info("The run is over, so its proof was ended.");
            return Ok(1);
        }
    };
    match proof.verdict() {
        Verdict::Gone => console.success(format!(
            "The bug is gone: it shows on the old code and not on the new. See both: {url}"
        )),
        Verdict::StillThere => console.warn(format!(
            "The bug is still there: it shows on the old code and on the new. Look at both before you approve: {url}"
        )),
        Verdict::Unclear => console.warn(format!(
            "The bug shows on the old code, but on the new nobody can tell. {} See both: {url}",
            proof.trouble().unwrap_or_default()
        )),
        Verdict::NotShown => console.warn(format!(
            "Claude's steps didn't show the bug on the old code, so they say nothing about the change: {url}"
        )),
    }
    Ok(0)
}

fn nothing(console: &mut Console, why: &str) -> u8 {
    console.warn(format!(
        "There is no proof: {}. The change itself is fine to read and approve.",
        why.trim_end_matches('.')
    ));
    1
}
