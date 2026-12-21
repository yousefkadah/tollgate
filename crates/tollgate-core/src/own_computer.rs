//! Claude Code run by a person on their own computer, signed in as themselves.
//!
//! Anthropic doesn't let another product hold a person's Claude sign-in or send requests
//! through it, but anyone may run the unmodified Claude Code with their own. So for these
//! runs Tollgate only prepares the source and takes back the change. It never sees the
//! sign-in, and nothing passes through its gateway.
//!
//! That means the agent runs outside Tollgate's sandbox, with whichever model the person
//! picks. So it needs rules that say so ([`allowed`]), and what comes back is trusted no
//! more than a worker's answer: the change is rebuilt on the seal (`bundle`), checked
//! against the scope (`scope`) and verified in a sandbox (`verify`) like any other.
//!
//! Claude Code reports how much of the person's week is used. They can set a share at
//! which it stops ([`week_reached`]), to keep the rest for themselves.
//!
//! Checked December 2026 against <https://code.claude.com/docs/en/statusline> and
//! <https://code.claude.com/docs/en/legal-and-compliance>.

use std::fmt;

use crate::rules::Mode;

/// What a run's records name as its sandbox. It is none, and no rule can list it as one.
pub const NAME: &str = "own-computer";

/// The seconds in the week a plan's limit covers.
pub const WEEK: u64 = 7 * 24 * 60 * 60;

/// What one level of the rules says about runs on a person's own computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    /// Yes, no, or nothing.
    pub says: Option<bool>,
    /// Whether the level names the sandboxes or the models runs may use, neither of which
    /// can be held to on a person's own computer.
    pub restricts: bool,
}

/// Whether the rules let people run Claude Code on their own computer: some level says
/// yes, none says no, and every level that names sandboxes or models says yes itself, so
/// no other level can loosen it.
pub fn allowed(levels: &[Level]) -> bool {
    levels.iter().any(|level| level.says == Some(true))
        && levels.iter().all(|level| level.says.unwrap_or(!level.restricts))
}

/// Why a run can't happen on a person's own computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The rules don't say it may.
    NotAllowed,
    /// The run would only report findings, and only a change comes back.
    NothingToHandBack,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::NotAllowed => {
                "The rules don't let people run Claude Code on their own computer, outside Tollgate's sandbox."
            }
            Refusal::NothingToHandBack => {
                "Claude Code on your own computer hands back a change, so choose assist or build."
            }
        })
    }
}

/// Whether a run in `mode` may happen on a person's own computer, where `allowed` is what
/// the rules say.
pub fn may_run(allowed: bool, mode: Mode) -> Result<(), Refusal> {
    if !allowed {
        return Err(Refusal::NotAllowed);
    }
    if !mode.writes() {
        return Err(Refusal::NothingToHandBack);
    }
    Ok(())
}

/// How much of their week a person has used, on everything their plan covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeekUse {
    percent: u8,
    resets_at: u64,
}

impl WeekUse {
    /// What Claude Code reported at `now`: a percentage, rounded up, and when the week
    /// starts over, in seconds since the epoch. `None` if it isn't a week under way.
    pub fn reported(used_percentage: f64, resets_at: u64, now: u64) -> Option<WeekUse> {
        // An hour's grace, for a clock that is behind.
        let under_way = resets_at > now && resets_at - now <= WEEK + 3600;
        if !under_way || !used_percentage.is_finite() || used_percentage < 0.0 {
            return None;
        }
        Some(WeekUse {
            percent: used_percentage.ceil().min(100.0) as u8,
            resets_at,
        })
    }

    /// The percentage used, from 0 to 100.
    pub fn percent(self) -> u8 {
        self.percent
    }

    /// When the week starts over, in seconds since the epoch.
    pub fn resets_at(self) -> u64 {
        self.resets_at
    }
}

/// Whether the person's `limit`, a percentage of their week, has been reached at `now`.
/// Without a report there is nothing to hold it to, except that a limit of 0 always is.
pub fn week_reached(limit: Option<u8>, used: Option<WeekUse>, now: u64) -> bool {
    match (limit, used) {
        (Some(0), _) => true,
        (Some(limit), Some(used)) => used.resets_at > now && used.percent >= limit,
        _ => false,
    }
}
