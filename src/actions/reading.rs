//! A person's own Claude Code that reads what Tollgate laid out for it, after one press on a page,
//! and answers. It has nothing to change a file or run a command with.
//!
//! A program of Tollgate's own does this, apart from the page, so a page that is closed ends
//! nothing. It listens to what Claude Code does meanwhile, for whoever looks on, and ends it when
//! its person says so, when the share of their plan is used, or when it takes too long.

use std::collections::BTreeSet;
use std::fs::File;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use laravel::console::Shutdown;
use laravel::task;
use tollgate_core::sandbox::Stop;

use crate::actions::guides::READ_ONLY;
use crate::actions::own_computer::{self, Running, TELLS};
use crate::actions::runs;
use crate::actions::unattended::{AtWork, Why};
use crate::support::stream::{Listener, Trouble};

/// How often it looks whether Claude Code is done, and how often at everything else.
const PULSE: Duration = Duration::from_millis(250);
pub const LOOKS: Duration = Duration::from_secs(1);

/// What there is to read, and for whom.
pub struct Reading<'a> {
    /// What the page knows it by.
    pub id: u64,
    pub person: u64,
    /// The folder it reads.
    pub source: &'a Path,
    /// The file with what it is asked.
    pub task: &'a Path,
}

/// What came of it.
pub enum Read {
    Answered(String),
    Stopped,
    /// Nothing, for this reason, with what Claude Code said last if that says more.
    Nothing {
        problem: String,
        said: Option<String>,
    },
}

impl Read {
    pub fn nothing(problem: impl Into<String>) -> Read {
        Read::Nothing {
            problem: problem.into(),
            said: None,
        }
    }
}

impl Reading<'_> {
    /// Has Claude Code read and answer, unless `stop` is asked for. `tells` hears what it does,
    /// and nothing once it is done.
    pub async fn carry_out(&self, stop: &Stop, tells: impl Fn(Option<AtWork>)) -> laravel::Result<Read> {
        let read = self.listen(stop, &tells).await;
        tells(None);
        read
    }

    async fn listen(&self, stop: &Stop, tells: &impl Fn(Option<AtWork>)) -> laravel::Result<Read> {
        if let Some(reason) = own_computer::stopped(self.person).await? {
            return Ok(Read::nothing(reason));
        }
        let mut command = Command::new(runs::settings().claude);
        command
            .args(READ_ONLY)
            .args(TELLS)
            .current_dir(self.source)
            .stdin(File::open(self.task)?)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .process_group(0);
        for name in own_computer::withheld().await? {
            command.env_remove(name);
        }
        let mut claude = Running(command.spawn()?);
        let Some(says) = claude.0.stdout.take() else {
            return Err(laravel::Error::msg("Claude Code has nowhere to answer"));
        };
        let listener = Listener::to(says, self.source, BTreeSet::new());

        let (began, since) = (Instant::now(), laravel::now().timestamp());
        let patience = Duration::from_secs(runs::settings().agent_timeout_seconds);
        let mut limits = Vec::new();
        let status = loop {
            if let Some(status) = claude.0.try_wait()? {
                break status;
            }
            let heard = listener.so_far();
            if heard.limits != limits {
                limits.clone_from(&heard.limits);
                if let Some(reason) = own_computer::heard(self.person, &limits).await? {
                    return Ok(Read::nothing(reason));
                }
            }
            tells(Some(AtWork {
                run: self.id,
                title: None,
                plans: false,
                since,
                steps: heard.steps.clone().into(),
                read: heard.read.len(),
                changed: Vec::new(),
                says: heard.says.clone(),
            }));
            if stop.asked() {
                return Ok(Read::Stopped);
            }
            if began.elapsed() > patience {
                return Ok(Read::nothing(Why::TooLong.says()));
            }
            task::sleep(PULSE).await;
        };
        drop(claude);
        let heard = task::spawn_blocking(move || listener.everything()).await?;
        if heard.limits != limits {
            own_computer::heard(self.person, &heard.limits).await?;
        }
        Ok(match heard.end {
            Some(end) if status.success() && !end.went_wrong => Read::Answered(end.says),
            _ => Read::Nothing {
                problem: match heard.trouble {
                    Some(Trouble::SignedOut) => Why::SignedOut.says(),
                    Some(Trouble::NothingLeft) => Why::NothingLeft.says(),
                    None => Why::Failed.says(),
                },
                said: heard.last_words().filter(|_| heard.trouble.is_none()),
            },
        })
    }
}

/// Asks for the `stop` once `called_off` says that its person did, or once the system does.
pub async fn watch(shutdown: Shutdown, stop: Stop, called_off: impl AsyncFn() -> laravel::Result<bool>) {
    loop {
        let off = called_off().await.unwrap_or_else(|error| {
            tracing::warn!(%error, "could not look whether it was asked to stop");
            false
        });
        if off || shutdown.is_requested() {
            return stop.ask();
        }
        task::sleep(LOOKS).await;
    }
}
