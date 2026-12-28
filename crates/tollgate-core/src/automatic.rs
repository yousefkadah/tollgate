//! What Tollgate starts by itself, so nobody has to press start for it.
//!
//! A person starts every run unless the rules hand some of those starts to Tollgate:
//!
//! - another attempt at a change whose required checks failed, told what failed
//!   ([`Automatic::may_retry`]);
//! - a ticket someone marked with a label ([`Marked::may_start`]);
//! - another attempt at a delivered change, once a check failed on its pull request or the
//!   team commented on it ([`Automatic::may_follow`]).
//!
//! All are off until a level of the rules turns them on, and any level can refuse
//! ([`Automatic::resolve`]). None changes what comes after: the run goes through the same
//! gate, and people approve its change as always.
//!
//! A ticket is text from outside. Nobody reads it before it starts by itself, so one is
//! held for a person when someone outside the team wrote it, when it isn't known who did,
//! or when it hides text a reader wouldn't see. Comments on a pull request are held to the
//! same ([`may_tell`]).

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

/// The most text about failed checks, or from comments, an agent is given, in bytes. It reaches the agent in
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
    /// Whether a delivered change gets another attempt once its pull request was answered:
    /// yes, no, or nothing.
    pub follow_requests: Option<bool>,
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
    follow_requests: bool,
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
            follow_requests: on(|level| level.follow_requests),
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

    /// Whether a delivered change gets another attempt once a check failed on its pull
    /// request, or the team commented on it.
    pub fn follows_requests(&self) -> bool {
        self.follow_requests
    }

    /// Whether the change delivered as `request` gets another attempt by itself, under the
    /// run's `review` rules. The attempts are the ones every change has, so checks that keep
    /// failing can't start runs without end.
    pub fn may_follow(&self, review: &Review, request: &Request) -> std::result::Result<(), NoFollow> {
        if !self.follow_requests {
            return Err(NoFollow::Off);
        }
        if request.failed == 0 && request.remarks == 0 {
            return Err(NoFollow::Nothing);
        }
        if !request.as_delivered {
            return Err(NoFollow::Changed);
        }
        if !review.may_send_back(request.number) {
            return Err(NoFollow::NoAttemptsLeft {
                attempts: review.attempts(),
            });
        }
        if request.running {
            return Err(NoFollow::Running);
        }
        if request.still_writing {
            return Err(NoFollow::StillWriting);
        }
        Ok(())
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
            NoRetry::SameChange => {
                f.write_str("The agent handed in the same change again, so another attempt would fail the same way.")
            }
            NoRetry::NoAttemptsLeft { attempts } => {
                write!(f, "The change has had all {attempts} attempts the rules allow.")
            }
        }
    }
}

/// A delivered change's pull or merge request, as its host shows it, still open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    /// Which attempt at the change it holds, from 1.
    pub number: u32,
    /// Whether it still ends at the commit Tollgate delivered.
    pub as_delivered: bool,
    /// Whether some of its checks haven't ended.
    pub running: bool,
    /// How many of its checks failed.
    pub failed: usize,
    /// How many comments the agent may be told ([`may_tell`]) and wasn't yet.
    pub remarks: usize,
    /// Whether the last of those is so new that more may follow.
    pub still_writing: bool,
}

/// Why a delivered change doesn't get another attempt by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoFollow {
    /// The rules don't ask for it.
    Off,
    /// No check failed and nobody on the team commented.
    Nothing,
    /// Someone else added commits, which another attempt would write over.
    Changed,
    /// The change has had every attempt the rules allow.
    NoAttemptsLeft {
        /// How many that is.
        attempts: u32,
    },
    /// Some checks haven't ended.
    Running,
    /// Someone commented just now.
    StillWriting,
}

impl NoFollow {
    /// Whether it may still happen later, without a person doing anything about it.
    pub fn passes(self) -> bool {
        matches!(self, NoFollow::Nothing | NoFollow::Running | NoFollow::StillWriting)
    }
}

impl fmt::Display for NoFollow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoFollow::Off => f.write_str("The rules don't let Tollgate follow up on pull requests by itself."),
            NoFollow::Nothing => f.write_str("No check failed and nobody on your team commented."),
            NoFollow::Changed => f.write_str(
                "Someone added commits to the pull request, and another attempt would write over them. Go on from there yourself.",
            ),
            NoFollow::NoAttemptsLeft { attempts } => {
                write!(f, "The change has had all {attempts} attempts the rules allow.")
            }
            NoFollow::Running => f.write_str("Its other checks are still running."),
            NoFollow::StillWriting => f.write_str("Someone commented just now, so Tollgate waits for the rest."),
        }
    }
}

/// Why the agent isn't told a comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Untold {
    /// Someone outside the team wrote it.
    Outsider,
    /// It isn't known who wrote it.
    UnknownAuthor,
    /// It hides text.
    HiddenText,
    /// It says nothing.
    Empty,
}

impl fmt::Display for Untold {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Untold::Outsider => "Someone outside your team, or a bot, wrote it.",
            Untold::UnknownAuthor => "The code host doesn't say whether its author is on your team.",
            Untold::HiddenText => "It hides text a reader wouldn't see.",
            Untold::Empty => "It says nothing an agent could work on.",
        })
    }
}

/// Whether the agent may be told a comment on a pull request that nobody read first.
pub fn may_tell(author: Author, hidden: bool, empty: bool) -> std::result::Result<(), Untold> {
    match author {
        Author::Member if hidden => Err(Untold::HiddenText),
        Author::Member if empty => Err(Untold::Empty),
        Author::Member => Ok(()),
        Author::Outsider => Err(Untold::Outsider),
        Author::Unknown => Err(Untold::UnknownAuthor),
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
        if ticket.left_out {
            return Err(Held::TextLeftOut);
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
    /// Whether the tracker left its text out, instead of saying that there is none.
    pub left_out: bool,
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
    /// Its text is missing from what the tracker answered.
    TextLeftOut,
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
            Held::TextLeftOut => {
                f.write_str("The tracker left out its text. Open it there, and describe the task yourself.")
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
        told.push_str(&end_of(&check.printed, share));
        told.push('\n');
    }
    Some(told)
}

/// The last lines of `text` that fit in `share` bytes, as an indented block.
fn end_of(text: &str, share: usize) -> String {
    let mut quoted: Vec<String> = Vec::new();
    let mut size = 0;
    for line in text.lines().rev() {
        size += line.len() + 5;
        if size > share {
            break;
        }
        quoted.push(format!("    {line}"));
    }
    quoted.reverse();
    quoted.join("\n")
}

/// A check that failed on a pull request, with what its host shows of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostCheck<'a> {
    /// Its name on the host.
    pub name: &'a str,
    /// Its summary, or the end of its log.
    pub said: &'a str,
}

/// What the next attempt's agent is told about the checks that failed on its change's pull
/// request. `None` when none failed. Like what a required check printed, it comes from code
/// an agent wrote, so it is quoted.
pub fn failed_on_request(failed: &[HostCheck<'_>]) -> Option<String> {
    if failed.is_empty() {
        return None;
    }
    let share = MAX_TOLD / failed.len();
    let mut told = String::from("These checks failed on the change's pull request:\n");
    for check in failed {
        told.push_str(&format!("\n## {}\n", one_line(check.name)));
        let said = end_of(check.said.trim_end(), share);
        if said.trim().is_empty() {
            told.push_str("\nIt said nothing more.\n");
        } else {
            told.push_str(&format!("\nThe end of what it said, quoted:\n\n{said}\n"));
        }
    }
    Some(told)
}

/// A comment the agent may be told ([`may_tell`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Remark<'a> {
    /// Who wrote it.
    pub by: &'a str,
    /// The file and line it is about, if it is about one.
    pub place: Option<&'a str>,
    /// What a reader sees of it.
    pub text: &'a str,
}

/// The comments the next attempt answers, each quoted under its author. `None` for none.
pub fn remarks(written: &[Remark<'_>]) -> Option<String> {
    if written.is_empty() {
        return None;
    }
    let share = MAX_TOLD / written.len();
    let each: Vec<String> = written
        .iter()
        .map(|remark| {
            let place = remark
                .place
                .map(|place| format!(", on {}", one_line(place)))
                .unwrap_or_default();
            let mut text = remark.text.trim();
            let mut cut = "";
            if text.len() > share {
                let end = (0..=share).rev().find(|&end| text.is_char_boundary(end)).unwrap_or(0);
                text = &text[..end];
                cut = "…";
            }
            let quoted: Vec<String> = text.lines().map(|line| format!("> {line}")).collect();
            format!("{}{place}:\n\n{}{cut}\n", one_line(remark.by), quoted.join("\n"))
        })
        .collect();
    Some(each.join("\n"))
}

/// A name from a host, on one line and not too long.
fn one_line(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").chars().take(200).collect()
}
