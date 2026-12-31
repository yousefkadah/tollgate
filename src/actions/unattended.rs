//! Claude Code at work with nobody beside it, on the computer of whoever started a run: the
//! agents of a team, each in a folder of its own, and a run that its person started from its
//! page (`claude_sessions`).
//!
//! It can read and edit files in its folder, or only read them where a run asks for no more, and
//! has nothing to run a command with. It prints
//! what it does (`support::stream`), so whoever looks on sees that, and so its person's plan is
//! kept to: at the share they set, every one of them is ended. None of what it prints counts
//! for anything else. What it made is read from its files, and the rules hold for that.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use laravel::task;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::own_computer::PlanUse;
use tollgate_core::review::MAX_ANSWER;
use tollgate_core::sandbox::Exit;

use crate::actions::own_computer::{self, Made, Running, Session};
use crate::actions::runs;
use crate::models::{AgentRun, RunMode};
use crate::support::programs::{GRACE, ask_to_end, end_now, is_at_work};
use crate::support::stream::{Heard, Listener, Step, Trouble};

/// How often it looks whether one of them ended, and how often at everything else.
const PULSE: Duration = Duration::from_millis(250);
const LOOKS: Duration = Duration::from_secs(1);

/// The most files that are named of those one has changed.
const FILES: usize = 100;

/// What a Claude Code is started for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    /// To read the code and say who does what.
    Plan,
    /// To do the task, or its part of it.
    Work,
    /// To read the code and say what it found. It changes nothing.
    Report,
}

impl For {
    /// What the agent of `run` is started for, or that of a part of it.
    pub fn task_of(run: &AgentRun) -> For {
        match run.mode {
            RunMode::Analyze => For::Report,
            RunMode::Assist | RunMode::Build => For::Work,
        }
    }
}

/// What one of them does now, for whoever looks on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AtWork {
    /// Its run, or the part of one.
    pub run: u64,
    /// The title of that part.
    pub title: Option<String>,
    pub plans: bool,
    pub since: Timestamp,
    /// The last things it did, the newest last.
    pub steps: Vec<Step>,
    /// How many files it has read.
    pub read: usize,
    /// The files it has changed.
    pub changed: Vec<String>,
    /// What it said last.
    pub says: Option<String>,
}

/// Where what they all do now is written down.
#[derive(Clone, Debug, Default)]
pub struct Board(Arc<Mutex<Vec<AtWork>>>);

impl Board {
    fn lock(&self) -> MutexGuard<'_, Vec<AtWork>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn read(&self) -> Vec<AtWork> {
        self.lock().clone()
    }
}

/// Why one of them ended before its work was done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The share of the plan its person set is used, said for them.
    Share(String),
    /// The plan has nothing left for now.
    NothingLeft,
    /// Nobody is signed in to Claude Code.
    SignedOut,
    /// It took longer than an agent may.
    TooLong,
    /// Claude Code itself went wrong.
    Failed,
}

impl Why {
    /// For its person, after what it was about.
    pub fn says(&self) -> String {
        match self {
            Why::Share(reason) => reason.clone(),
            Why::NothingLeft => "Your Claude plan has nothing left for now. Go on once it resets.".into(),
            Why::SignedOut => {
                "Claude Code isn’t signed in on this computer. Open a terminal, start claude, type /login, and go on here.".into()
            }
            Why::TooLong => format!(
                "It took longer than {} minutes, the most an agent may.",
                runs::settings().agent_timeout_seconds / 60
            ),
            Why::Failed => "Claude Code stopped with an error.".into(),
        }
    }
}

/// How one of them ended.
pub enum Came {
    /// This is ready to hand over.
    Done(Made),
    /// The rules, or its part of the work, don't allow what it changed.
    Refused(Made),
    Stopped(Why),
}

/// One of them that ended.
pub struct Ended {
    pub session: Session,
    /// The part of the work it had, in a team.
    pub title: Option<String>,
    pub what: For,
    pub came: Came,
    pub worked: Duration,
    /// The last thing it said.
    pub words: Option<String>,
    /// The files it has changed.
    pub changed: Vec<String>,
}

/// What those who were still at work left behind when they were ended.
#[derive(Default)]
pub struct Left {
    /// The last thing one of them said, and the title of its part.
    pub words: Option<String>,
    pub title: Option<String>,
    /// The files they have changed.
    pub changed: Vec<String>,
}

pub enum Next {
    Ended(Box<Ended>),
    /// They are all still at work.
    Still,
    /// The run is over, and with it whoever was still at work.
    Over,
    /// Nobody is at work any more.
    Nobody,
}

struct Agent {
    session: Session,
    title: Option<String>,
    what: For,
    claude: Running,
    listener: Listener,
    began: Instant,
    since: Timestamp,
    /// What it said last of the plan. The others may have heard later.
    limits: Vec<PlanUse>,
    too_long: bool,
}

/// Those at work on one run at the same time. Whoever is still at work ends when this is dropped.
pub struct Agents {
    run_id: u64,
    person_id: u64,
    at_work: Vec<Agent>,
    /// Why they all have to stop, once their person's share is used, and since when.
    share: Option<(String, Instant)>,
    looked: Instant,
    board: Board,
}

impl Agents {
    /// Starts nobody yet on `run`, a whole one.
    pub fn on(run: &AgentRun, board: Board) -> Agents {
        Agents {
            run_id: run.id,
            person_id: run.requested_by_id,
            at_work: Vec::new(),
            share: None,
            looked: Instant::now(),
            board,
        }
    }

    /// Starts a Claude Code in the folder of `session`.
    pub async fn start(
        &mut self,
        session: Session,
        title: Option<String>,
        what: For,
        withheld: &BTreeSet<String>,
    ) -> laravel::Result<()> {
        let mut command = match what {
            For::Plan => session.planning(withheld).await?,
            For::Work => session.working(withheld)?,
            For::Report => session.reporting(withheld)?,
        };
        let mut claude = Running(session.start(&mut command)?);
        session.note_instructions().await?;
        let says = claude.0.stdout.take();
        let says = says.ok_or_else(|| laravel::Error::msg("nobody hears what Claude Code says"))?;
        self.at_work.push(Agent {
            listener: Listener::to(says, &session.folder, session.already.clone()),
            session,
            title,
            what,
            claude,
            began: Instant::now(),
            since: laravel::now().timestamp(),
            limits: Vec::new(),
            too_long: false,
        });
        self.write_down();
        Ok(())
    }

    /// The parts of `run` that nobody is at work on yet. Tollgate lays those of one step out one
    /// after the other, and in a big repository each takes a while.
    pub async fn missing(&self, run: &AgentRun) -> laravel::Result<Vec<AgentRun>> {
        let mut parts = own_computer::open_parts(run).await?;
        parts.retain(|part| self.at_work.iter().all(|agent| agent.session.run.id != part.id));
        // Nobody is started at the share that whoever is at work is ended for.
        if !parts.is_empty() && own_computer::stopped(self.person_id).await?.is_some() {
            parts.clear();
        }
        Ok(parts)
    }

    /// Waits for the next one that ends, for a second at most.
    pub async fn next(&mut self) -> laravel::Result<Next> {
        loop {
            for index in 0..self.at_work.len() {
                let agent = &mut self.at_work[index];
                if let Some(status) = agent.claude.0.try_wait()? {
                    let agent = self.at_work.remove(index);
                    self.write_down();
                    let ended = self.ended(agent, own_computer::ended(status)).await?;
                    return Ok(Next::Ended(Box::new(ended)));
                }
                if !agent.too_long && agent.began.elapsed() > agent.session.patience() {
                    agent.too_long = true;
                    end_now(&mut agent.claude.0);
                }
            }
            if self.at_work.is_empty() {
                return Ok(Next::Nobody);
            }
            if self.looked.elapsed() >= LOOKS {
                self.looked = Instant::now();
                // Stopped by its person, or because one of its parts was refused.
                if runs::is_over(self.run_id).await? {
                    self.at_work.clear();
                    self.write_down();
                    own_computer::tidy().await?;
                    return Ok(Next::Over);
                }
                self.write_down();
                self.keep_to_the_plan().await?;
                return Ok(Next::Still);
            }
            task::sleep(PULSE).await;
        }
    }

    /// Ends everyone who is still at work. What they did stays in their folders.
    pub async fn stop(mut self) -> Left {
        for agent in &self.at_work {
            ask_to_end(&agent.claude.0);
        }
        let asked = Instant::now();
        let mut at_work = std::mem::take(&mut self.at_work);
        while asked.elapsed() < GRACE && at_work.iter_mut().any(|agent| is_at_work(&mut agent.claude.0)) {
            task::sleep(Duration::from_millis(50)).await;
        }
        let mut left = Left::default();
        for agent in at_work {
            let heard = agent.listener.so_far();
            if left.words.is_none() {
                left.words = heard.last_words();
                left.title = left.words.is_some().then_some(agent.title).flatten();
            }
            left.changed.extend(heard.changed);
        }
        left.changed.truncate(FILES);
        self.write_down();
        left
    }

    /// Keeps what they said of their person's plan, and ends them all at the share that person
    /// set.
    async fn keep_to_the_plan(&mut self) -> laravel::Result<()> {
        for agent in &mut self.at_work {
            let limits = agent.listener.so_far().limits;
            if limits == agent.limits {
                continue;
            }
            agent.limits = limits;
            if let Some(reason) = own_computer::heard(self.person_id, &agent.limits).await? {
                self.share.get_or_insert_with(|| (reason, Instant::now()));
            }
        }
        if let Some((_, since)) = &self.share {
            for agent in &mut self.at_work {
                match since.elapsed() < GRACE {
                    true => ask_to_end(&agent.claude.0),
                    false => end_now(&mut agent.claude.0),
                }
            }
        }
        Ok(())
    }

    async fn ended(&self, agent: Agent, exit: Exit) -> laravel::Result<Ended> {
        let Agent {
            session,
            title,
            what,
            claude,
            listener,
            began,
            limits,
            too_long,
            ..
        } = agent;
        let worked = began.elapsed();
        drop(claude);
        let heard = task::spawn_blocking(move || listener.everything()).await?;
        if heard.limits != limits {
            own_computer::heard(self.person_id, &heard.limits).await?;
        }
        let words = heard.last_words().map(shortened);
        let went_wrong = exit != Exit::Code(0) || heard.end.as_ref().is_some_and(|end| end.went_wrong);
        let came = match went_wrong {
            true => Came::Stopped(self.why(&heard, too_long)),
            false => {
                let made = session.made().await?;
                match made.inspection.report.passed() {
                    true => Came::Done(made),
                    false => Came::Refused(made),
                }
            }
        };
        Ok(Ended {
            session,
            title,
            what,
            came,
            worked,
            words,
            changed: heard.changed.into_iter().take(FILES).collect(),
        })
    }

    fn why(&self, heard: &Heard, too_long: bool) -> Why {
        match (&self.share, heard.trouble) {
            (Some((reason, _)), _) => Why::Share(reason.clone()),
            (None, Some(Trouble::NothingLeft)) => Why::NothingLeft,
            (None, Some(Trouble::SignedOut)) => Why::SignedOut,
            (None, None) if too_long => Why::TooLong,
            (None, None) => Why::Failed,
        }
    }

    fn write_down(&self) {
        *self.board.lock() = self.at_work.iter().map(Agent::now).collect();
    }
}

impl Agent {
    fn now(&self) -> AtWork {
        let heard = self.listener.so_far();
        AtWork {
            run: self.session.run.id,
            title: self.title.clone(),
            plans: self.what == For::Plan,
            since: self.since,
            steps: heard.steps.into(),
            read: heard.read.len(),
            changed: heard.changed.into_iter().take(FILES).collect(),
            says: heard.says,
        }
    }
}

/// No answer is longer than one that Tollgate keeps.
fn shortened(mut words: String) -> String {
    if words.len() > MAX_ANSWER {
        let end = (0..=MAX_ANSWER).rev().find(|at| words.is_char_boundary(*at));
        words.truncate(end.unwrap_or_default());
    }
    words
}
