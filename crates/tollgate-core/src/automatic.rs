//! What Tollgate starts by itself, so nobody has to press start for it.
//!
//! A person starts every run unless the rules hand two of those starts to Tollgate:
//!
//! - another attempt at a change whose required checks failed, told what failed
//!   ([`Automatic::may_retry`]);
//! - a ticket someone marked with a label ([`Marked::may_start`]).
//!
//! Both are off until a level of the rules turns them on, and any level can refuse
//! ([`Automatic::resolve`]). Neither changes what comes after: the run goes through the same
//! gate, and people approve its change as always.
//!
//! A ticket is text from outside. Nobody reads it before it starts by itself, so one is
//! held for a person when someone outside the team wrote it, when it isn't known who did,
//! or when it hides text a reader wouldn't see.

use std::fmt;

use crate::review::Review;
use crate::sandbox::Exit;
use crate::ticket::is_invisible;
use crate::verify::Report;
use crate::{Error, Result};

/// The label that marks a ticket when no level names one.
pub const DEFAULT_LABEL: &str = "tollgate";

/// The most changes a level may let Tollgate have under way at once in a project.
pub const MAX_AT_ONCE: u32 = 10;

/// The longest label, in characters.
const MAX_LABEL: usize = 50;

/// The most text about failed checks an agent is given, in bytes. It reaches the agent in
/// an environment variable, beside the ticket and the previous change.
const MAX_TOLD: usize = 16 * 1024;

/// A label that marks tickets: letters, digits, spaces and `- _ . : /`, so it can be put in
/// any tracker's search as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label(String);

impl Label {
    /// Reads a label, without the space around it.
    pub fn new(text: &str) -> Result<Label> {
        let text = text.trim();
        let plain = |c: char| c.is_alphanumeric() || " -_.:/".contains(c);
        if text.is_empty()
            || text.chars().count() > MAX_LABEL
            || !text.starts_with(char::is_alphanumeric)
            || !text.chars().all(|c| plain(c) && !is_invisible(c))
        {
            return Err(Error::InvalidAutomatic {
                reason: format!(
                    "{text:?} can't mark tickets: a label is up to {MAX_LABEL} letters, digits, spaces and - _ . : /, starting with a letter or digit"
                ),
            });
        }
        Ok(Label(text.to_string()))
    }

    /// The label as the rules name it.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether a tracker's label is this one. Trackers don't tell capitals apart.
    pub fn is(&self, other: &str) -> bool {
        self.0.to_lowercase() == other.trim().to_lowercase()
    }
}

/// What one level of the rules says about starting work by itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Level {
    /// Whether a change whose checks failed gets another attempt: yes, no, or nothing.
    pub retry_checks: Option<bool>,
    /// Whether marked tickets start: yes, no, or nothing.
    pub start_marked: Option<bool>,
    /// A label a ticket must carry to start.
    pub label: Option<Label>,
    /// How many changes started this way a project may have under way at once.
    pub at_once: Option<u32>,
}

/// What Tollgate may start by itself, by every level together. By default, nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Automatic {
    retry_checks: bool,
    marked: Option<Marked>,
}

impl Automatic {
    /// Combines the levels, most general first. Something is on where some level says yes
    /// and none says no. A ticket must carry every label a level names, and the fewest at
    /// once wins, so a level can only narrow what another allows.
    pub fn resolve(levels: &[Level]) -> Result<Automatic> {
        let mut labels: Vec<Label> = Vec::new();
        let mut at_once: Option<u32> = None;
        for level in levels {
            if let Some(label) = &level.label
                && !labels.iter().any(|named| named.is(label.as_str()))
            {
                labels.push(label.clone());
            }
            if let Some(most) = level.at_once {
                if !(1..=MAX_AT_ONCE).contains(&most) {
                    return Err(Error::InvalidAutomatic {
                        reason: format!("{most} changes at once: a rule allows 1 to {MAX_AT_ONCE}"),
                    });
                }
                at_once = Some(at_once.map_or(most, |least| least.min(most)));
            }
        }
        if labels.is_empty() {
            labels.push(Label(DEFAULT_LABEL.to_string()));
        }
        let on = |says: fn(&Level) -> Option<bool>| {
            levels.iter().any(|level| says(level) == Some(true))
                && levels.iter().all(|level| says(level) != Some(false))
        };
        Ok(Automatic {
            retry_checks: on(|level| level.retry_checks),
            marked: on(|level| level.start_marked).then(|| Marked {
                labels,
                at_once: at_once.unwrap_or(1),
            }),
        })
    }

    /// Whether a change whose required checks failed gets another attempt by itself.
    pub fn retries_checks(&self) -> bool {
        self.retry_checks
    }

    /// Which marked tickets start by themselves, if any do.
    pub fn marked(&self) -> Option<&Marked> {
        self.marked.as_ref()
    }

    /// Whether `failed` may be tried again by itself, under the run's `review` rules, whose
    /// attempts include the ones people ask for. A change the gate refused never is: another
    /// attempt would only look for a way around the rule.
    pub fn may_retry(&self, review: &Review, failed: &FailedAttempt) -> std::result::Result<(), NoRetry> {
        if !self.retry_checks {
            return Err(NoRetry::Off);
        }
        if !failed.checks_failed {
            return Err(NoRetry::NotChecks);
        }
        if failed.own_computer {
            return Err(NoRetry::OwnComputer);
        }
        if failed.same_change {
            return Err(NoRetry::SameChange);
        }
        if !review.may_send_back(failed.number) {
            return Err(NoRetry::NoAttemptsLeft {
                attempts: review.attempts(),
            });
        }
        Ok(())
    }
}

/// An attempt that ended without a change to approve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FailedAttempt {
    /// Which attempt it was, from 1.
    pub number: u32,
    /// Whether it ended because a required check failed, and for no other reason.
    pub checks_failed: bool,
    /// Whether a person ran its agent on their own computer.
    pub own_computer: bool,
    /// Whether it handed in exactly the change that had failed the attempt before.
    pub same_change: bool,
}

/// Why a failed attempt isn't tried again by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRetry {
    /// The rules don't ask for it.
    Off,
    /// Something other than a required check stopped it.
    NotChecks,
    /// Only the person whose computer it ran on can start it again.
    OwnComputer,
    /// The agent handed in the same change again.
    SameChange,
    /// The change has had every attempt the rules allow.
    NoAttemptsLeft {
        /// How many that is.
        attempts: u32,
    },
}

impl fmt::Display for NoRetry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoRetry::Off => f.write_str("The rules don't let Tollgate retry failed checks by itself."),
            NoRetry::NotChecks => f.write_str("Only a change whose required checks failed is tried again by itself."),
            NoRetry::OwnComputer => {
                f.write_str("Its agent runs on a person's own computer, so only they can start it.")
            }
            NoRetry::SameChange => {
                f.write_str("The agent handed in the same change again, so another attempt would fail the same way.")
            }
            NoRetry::NoAttemptsLeft { attempts } => {
                write!(f, "The change has had all {attempts} attempts the rules allow.")
            }
        }
    }
}

/// Which tickets start by themselves, and how many at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marked {
    labels: Vec<Label>,
    at_once: u32,
}

impl Marked {
    /// The labels a ticket must carry, all of them.
    pub fn labels(&self) -> Vec<&str> {
        self.labels.iter().map(Label::as_str).collect()
    }

    /// How many changes started this way a project may have under way, the ones waiting for
    /// a person included.
    pub fn at_once(&self) -> u32 {
        self.at_once
    }

    /// Whether `ticket` may start with nobody reading it first, while `under_way` changes
    /// started this way haven't ended.
    pub fn may_start(&self, ticket: &Ticket<'_>, under_way: u32) -> std::result::Result<(), Held> {
        let carries = |label: &Label| ticket.labels.iter().any(|carried| label.is(carried));
        if !self.labels.iter().all(carries) {
            return Err(Held::NotMarked);
        }
        if !ticket.open {
            return Err(Held::Closed);
        }
        match ticket.author {
            Author::Member => {}
            Author::Outsider => return Err(Held::Outsider),
            Author::Unknown => return Err(Held::UnknownAuthor),
        }
        if ticket.hidden {
            return Err(Held::HiddenText);
        }
        if ticket.empty {
            return Err(Held::Empty);
        }
        if under_way >= self.at_once {
            return Err(Held::EnoughAtOnce { at_once: self.at_once });
        }
        Ok(())
    }
}

/// Who wrote a ticket, as its tracker says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    /// A person who belongs to the repository, the project or the company.
    Member,
    /// Anyone else, a bot included.
    Outsider,
    /// The tracker doesn't say.
    Unknown,
}

/// A ticket as its tracker lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket<'a> {
    /// The labels it carries.
    pub labels: &'a [String],
    /// Whether it is still open.
    pub open: bool,
    /// Who wrote it.
    pub author: Author,
    /// Whether it hides text a reader wouldn't see.
    pub hidden: bool,
    /// Whether nothing a reader would see is left.
    pub empty: bool,
}

/// Why a ticket doesn't start by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// It doesn't carry every label the rules name.
    NotMarked,
    /// It is closed.
    Closed,
    /// Someone outside wrote it.
    Outsider,
    /// It isn't known who wrote it.
    UnknownAuthor,
    /// It hides text.
    HiddenText,
    /// It says nothing.
    Empty,
    /// As many changes as the rules allow are under way.
    EnoughAtOnce {
        /// How many that is.
        at_once: u32,
    },
}

impl Held {
    /// Whether the ticket may still start by itself later, without a person doing anything
    /// about it.
    pub fn passes(self) -> bool {
        matches!(self, Held::EnoughAtOnce { .. })
    }
}

impl fmt::Display for Held {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Held::NotMarked => f.write_str("It doesn't carry every label the rules name."),
            Held::Closed => f.write_str("It is closed."),
            Held::Outsider => f.write_str("Someone outside your team wrote it. Read it, then start it yourself."),
            Held::UnknownAuthor => {
                f.write_str("The tracker doesn't say who wrote it. Read it, then start it yourself.")
            }
            Held::HiddenText => {
                f.write_str("It hides text a reader wouldn't see. Read what it hides, then start it yourself.")
            }
            Held::Empty => f.write_str("It says nothing an agent could work on."),
            Held::EnoughAtOnce { at_once: 1 } => {
                f.write_str("One change is under way already. This one starts once that has ended.")
            }
            Held::EnoughAtOnce { at_once } => {
                write!(
                    f,
                    "{at_once} changes are under way already. This one starts once one has ended."
                )
            }
        }
    }
}

/// What the next attempt's agent is told about the checks that failed: each one's command,
/// how it ended and the end of what it printed. `None` when none failed. What a check
/// printed comes from code an agent wrote, so it is quoted, and only ever goes to an agent
/// that is sandboxed like the one before.
pub fn failed_checks(report: &Report) -> Option<String> {
    let failed: Vec<_> = report.checks.iter().filter(|check| !check.passed()).collect();
    if failed.is_empty() {
        return None;
    }
    let share = MAX_TOLD / failed.len();
    let mut told = String::from("These required checks failed on the previous attempt's change:\n");
    for check in failed {
        let ended = match check.exit {
            Exit::Code(code) => format!("exited with status {code}"),
            Exit::Signal => "was killed by a signal".to_string(),
            Exit::TimedOut => "ran out of time".to_string(),
            Exit::Stopped => "was stopped".to_string(),
        };
        let command: String = check.command.join(" ").chars().take(500).collect();
        told.push_str(&format!("\n## {}\n\n`{command}` {ended}.\n", check.name));
        if check.printed.is_empty() {
            told.push_str("\nIt printed nothing.\n");
            continue;
        }
        told.push_str("\nThe end of what it printed, quoted:\n\n");
        let mut quoted: Vec<String> = Vec::new();
        let mut size = 0;
        for line in check.printed.lines().rev() {
            size += line.len() + 5;
            if size > share {
                break;
            }
            quoted.push(format!("    {line}"));
        }
        quoted.reverse();
        told.push_str(&quoted.join("\n"));
        told.push('\n');
    }
    Some(told)
}
