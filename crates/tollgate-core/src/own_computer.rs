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
//! They start it in a terminal, or with a button on the run's page. The button starts whichever
//! Claude Code the computer has, with nobody beside it, so it is only for a Tollgate that one
//! person has to themselves ([`may_start`]).
//!
//! A plan has two limits: one for each five hours and one for each week ([`Window`]). Claude
//! Code reports how much of each is used. A person can set a share of either at which it
//! stops ([`share_reached`]), to keep the rest for themselves.
//!
//! Checked December 2026 against <https://code.claude.com/docs/en/statusline> and
//! <https://code.claude.com/docs/en/legal-and-compliance>.

use std::fmt;

use crate::rules::Mode;

/// What a run's records name as its sandbox. It is none, and no rule can list it as one.
pub const NAME: &str = "own-computer";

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

/// Why a run can't happen on a person's own computer, or not from its page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The rules don't say it may.
    NotAllowed,
    /// The run would only report findings, and only a change comes back.
    NothingToHandBack,
    /// Someone else started the run, and it works on their plan.
    NotTheirRun,
    /// Others have accounts on this Tollgate, so its computer's Claude Code may be anyone's.
    SharedComputer,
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
            Refusal::NotTheirRun => "Only whoever started a run can start Claude Code for it: it works on their plan.",
            Refusal::SharedComputer => {
                "Other people have accounts on this Tollgate, so the Claude Code on its computer may not be yours. Open yours in a terminal."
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

/// Whether a page may start the Claude Code on Tollgate's own computer for a run. `theirs` says
/// whether whoever asks started the run, and `accounts` how many people have an account on this
/// Tollgate in all. With one, the computer and the plan Claude Code is signed in to are that
/// person's. With more, nobody can tell whose they are.
pub fn may_start(theirs: bool, accounts: u64) -> Result<(), Refusal> {
    if !theirs {
        return Err(Refusal::NotTheirRun);
    }
    if accounts != 1 {
        return Err(Refusal::SharedComputer);
    }
    Ok(())
}

/// The time one of a plan's limits covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    /// Five hours, from the first message in them.
    FiveHours,
    /// A week.
    Week,
}

impl Window {
    /// Both, the shorter first.
    pub const ALL: [Window; 2] = [Window::FiveHours, Window::Week];

    /// How long it is.
    pub fn seconds(self) -> u64 {
        match self {
            Window::FiveHours => 5 * 60 * 60,
            Window::Week => 7 * 24 * 60 * 60,
        }
    }

    /// Its name among the limits Claude Code reports to its status line.
    pub fn field(self) -> &'static str {
        match self {
            Window::FiveHours => "five_hour",
            Window::Week => "seven_day",
        }
    }
}

/// How much of one of their plan's limits a person has used, on everything it covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlanUse {
    window: Window,
    percent: u8,
    resets_at: u64,
}

impl PlanUse {
    /// What Claude Code reported at `now`: a percentage, rounded up but 100 only when all of
    /// it is used, and when the window starts over, in seconds since the epoch. `None` if it
    /// isn't a window under way.
    pub fn reported(window: Window, used_percentage: f64, resets_at: u64, now: u64) -> Option<PlanUse> {
        // An hour's grace, for a clock that is behind.
        let under_way = resets_at > now && resets_at - now <= window.seconds() + 3600;
        if !under_way || !used_percentage.is_finite() || used_percentage < 0.0 {
            return None;
        }
        let percent = if used_percentage >= 100.0 {
            100
        } else {
            used_percentage.ceil().min(99.0) as u8
        };
        Some(PlanUse {
            window,
            percent,
            resets_at,
        })
    }

    /// Which limit it is.
    pub fn window(self) -> Window {
        self.window
    }

    /// The percentage used, from 0 to 100.
    pub fn percent(self) -> u8 {
        self.percent
    }

    /// When the window starts over, in seconds since the epoch.
    pub fn resets_at(self) -> u64 {
        self.resets_at
    }

    /// Whether nothing of it is left at `now`. Claude Code decides what happens then: some
    /// plans go on for money, so this alone never stops anyone.
    pub fn used_up(self, now: u64) -> bool {
        self.resets_at > now && self.percent >= 100
    }
}

/// Whether the person's `share` of a limit, a percentage of it, has been reached at `now`.
/// Without a report there is nothing to hold it to, except that a share of 0 always is.
pub fn share_reached(share: Option<u8>, used: Option<PlanUse>, now: u64) -> bool {
    match (share, used) {
        (Some(0), _) => true,
        (Some(share), Some(used)) => used.resets_at > now && used.percent >= share,
        _ => false,
    }
}
