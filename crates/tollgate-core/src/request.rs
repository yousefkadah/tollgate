//! The pull or merge request an approved change opens: whether it opens ready or as a
//! draft, and which of the checks other services run there must pass.
//!
//! Those checks are not Tollgate's own. A company's security scanner, its code quality
//! service and its CI report to the code host, and this reads what they reported. It says
//! nothing about the approval, which came first; it decides what Tollgate's own status on
//! the request says, so a code host that requires that one status waits for all of them.

use crate::ticket::is_invisible;
use crate::{Error, Result};

/// The name of Tollgate's own status, which can't wait for itself.
pub const OWN: &str = "tollgate";

/// The most checks one level may name.
pub const MAX_NAMED: usize = 50;

/// The longest name of a check, in characters.
const MAX_NAME: usize = 200;

/// How a request opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpensAs {
    /// Asking for review, with every service told.
    Ready,
    /// As a draft, which some services skip until a person marks it ready.
    Draft,
}

impl OpensAs {
    /// Reads the rules' word for it.
    pub fn parse(text: &str) -> Result<OpensAs> {
        match text {
            "ready" => Ok(OpensAs::Ready),
            "draft" => Ok(OpensAs::Draft),
            _ => Err(refused(format!(
                "{text:?} is not a way to open one: use ready or draft"
            ))),
        }
    }
}

/// The name of a check another service reports, or the start of one, ending in `*`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckName(String);

impl CheckName {
    /// Reads a name, without the space around it.
    pub fn new(text: &str) -> Result<CheckName> {
        let text = text.trim();
        let start = text.strip_suffix('*').unwrap_or(text);
        if start.trim().is_empty()
            || start.contains('*')
            || text.chars().count() > MAX_NAME
            || text.chars().any(|c| c.is_control() || is_invisible(c))
        {
            return Err(refused(format!(
                "{text:?} can't name a check: write its name as the code host shows it, up to {MAX_NAME} characters, with * only at the end"
            )));
        }
        let name = CheckName(text.to_string());
        if name.is(OWN) {
            return Err(refused(format!(
                "{text:?} is Tollgate's own check, which waits for the others"
            )));
        }
        Ok(name)
    }

    /// The name as the rules write it.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `reported` is a check this names. Capitals don't matter.
    pub fn is(&self, reported: &str) -> bool {
        let reported = reported.trim().to_lowercase();
        let named = self.0.to_lowercase();
        match named.strip_suffix('*') {
            Some(start) => reported.starts_with(start),
            None => reported == named,
        }
    }
}

/// What one level of the rules says about the request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Level {
    /// How it opens, if the level says.
    pub opens_as: Option<OpensAs>,
    /// The checks that must pass there.
    pub checks: Vec<CheckName>,
}

/// What every level together says about the request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RequestRules {
    opens_as: Option<OpensAs>,
    checks: Vec<CheckName>,
}

/// How a check another service reported stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// It hasn't ended.
    Running,
    /// It passed.
    Passed,
    /// It failed.
    Failed,
    /// It ended without passing or failing: skipped, stopped, or left for a person.
    NoResult,
}

/// A check reported on the delivered commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reported<'a> {
    /// Its name on the code host.
    pub name: &'a str,
    /// How it stands.
    pub state: State,
}

/// How the checks the rules name stand together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Every one passed.
    Passed,
    /// Some haven't passed yet, and none failed.
    Waiting,
    /// At least one failed.
    Failed,
}

impl Standing {
    /// Its name in the record.
    pub fn as_str(self) -> &'static str {
        match self {
            Standing::Passed => "passed",
            Standing::Waiting => "waiting",
            Standing::Failed => "failed",
        }
    }
}

/// How one attempt at a change stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attempt {
    /// It is under way, or its request is open.
    Open,
    /// Its request was merged.
    Merged,
    /// It ended without a merge, or a later attempt took its place.
    Stopped,
}

/// How a change stands that another one follows, and so may not merge before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Followed {
    /// It merged.
    Merged,
    /// It may still merge.
    Open,
    /// No attempt at it can merge any more.
    Stopped,
}

impl Followed {
    /// How the change stands, given every attempt at it. One merged attempt is enough, and
    /// a change nothing is known of can't merge.
    pub fn by(attempts: &[Attempt]) -> Followed {
        if attempts.contains(&Attempt::Merged) {
            Followed::Merged
        } else if attempts.contains(&Attempt::Open) {
            Followed::Open
        } else {
            Followed::Stopped
        }
    }

    /// Its name in the record.
    pub fn as_str(self) -> &'static str {
        match self {
            Followed::Merged => "merged",
            Followed::Open => "open",
            Followed::Stopped => "stopped",
        }
    }
}

/// How everything Tollgate's own status waits for stands together: the `checks` the rules
/// name and the change this one follows. `None` when there is neither.
pub fn together(checks: Option<Standing>, followed: Option<Followed>) -> Option<Standing> {
    let followed = followed.map(|followed| match followed {
        Followed::Merged => Standing::Passed,
        Followed::Open => Standing::Waiting,
        Followed::Stopped => Standing::Failed,
    });
    match (checks, followed) {
        (None, only) | (only, None) => only,
        (Some(Standing::Failed), _) | (_, Some(Standing::Failed)) => Some(Standing::Failed),
        (Some(Standing::Passed), Some(Standing::Passed)) => Some(Standing::Passed),
        _ => Some(Standing::Waiting),
    }
}

impl RequestRules {
    /// Combines the levels. A draft wins over ready, and every check any level names must
    /// pass, so a level can only add to what another asks.
    pub fn resolve(levels: &[Level]) -> Result<RequestRules> {
        let mut rules = RequestRules::default();
        for level in levels {
            if level.checks.len() > MAX_NAMED {
                return Err(refused(format!(
                    "{} checks: a level may name {MAX_NAMED}",
                    level.checks.len()
                )));
            }
            rules.opens_as = match (rules.opens_as, level.opens_as) {
                (Some(OpensAs::Draft), _) | (_, Some(OpensAs::Draft)) => Some(OpensAs::Draft),
                (before, says) => says.or(before),
            };
            for check in &level.checks {
                if !rules.checks.iter().any(|named| named.0.eq_ignore_ascii_case(&check.0)) {
                    rules.checks.push(check.clone());
                }
            }
        }
        Ok(rules)
    }

    /// How a request opens. Where no level says, it opens ready for someone working `alone`,
    /// who approved it a moment ago, and as a draft in a team.
    pub fn opens_as(&self, alone: bool) -> OpensAs {
        self.opens_as.unwrap_or(match alone {
            true => OpensAs::Ready,
            false => OpensAs::Draft,
        })
    }

    /// The checks that must pass, as the rules name them.
    pub fn checks(&self) -> &[CheckName] {
        &self.checks
    }

    /// Whether the rules want the check called `name` to pass.
    pub fn needs(&self, name: &str) -> bool {
        self.checks.iter().any(|check| check.is(name))
    }

    /// The named checks nothing reported yet.
    pub fn missing(&self, reported: &[Reported<'_>]) -> Vec<&CheckName> {
        self.checks
            .iter()
            .filter(|check| !reported.iter().any(|one| check.is(one.name)))
            .collect()
    }

    /// How the named checks stand, given what was reported on the delivered commit. `None`
    /// when the rules name none. A check that was never reported, or gave no result, didn't
    /// pass, and `complete` is false when some reports may be missing, so nothing counts as
    /// passed for want of an answer.
    pub fn standing(&self, reported: &[Reported<'_>], complete: bool) -> Option<Standing> {
        if self.checks.is_empty() {
            return None;
        }
        let named = || reported.iter().filter(|one| self.needs(one.name));
        if named().any(|one| one.state == State::Failed) {
            return Some(Standing::Failed);
        }
        let all_passed = complete && self.missing(reported).is_empty() && named().all(|one| one.state == State::Passed);
        Some(if all_passed {
            Standing::Passed
        } else {
            Standing::Waiting
        })
    }
}

fn refused(reason: String) -> Error {
    Error::InvalidRequest { reason }
}
