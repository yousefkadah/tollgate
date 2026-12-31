//! Accounts at another service that open one here: at the company's own Microsoft or its GitHub.
//! [`crate::microsoft`] and [`crate::github`] say whose answer counts; this module says what it
//! may open, the same for both.
//!
//! Tollgate comes there as an app of the company. Whoever looks after that app can get what lets
//! people in through it about anyone who uses it. So where several people work, one of them alone
//! doesn't choose the app ([`need_for_app`]): they could sign in as the second person everything
//! else waits for.

use std::fmt;

use crate::people::{Need, Refusal, approve, session_holds};
use crate::solo::{ApprovedBy, People};

/// Whose word it takes that the app `asked` lets people in, where `in_force` did until now, in
/// an organization of these `people`.
pub fn need_for_app(in_force: Option<&str>, asked: &str, people: People) -> Need {
    if people.alone() || in_force == Some(asked) {
        Need::OnePerson
    } else {
        Need::SecondPerson
    }
}

/// Whether `approver` may be the second person for the app that `asker` asked for, as in
/// [`approve`]. `in_charge` is whether whoever asked still manages the people here: what someone
/// started who was removed since isn't finished without them.
pub fn agree(asker: &str, in_charge: bool, approver: &str, people: People) -> Result<ApprovedBy, Refusal> {
    let approved = approve(asker, approver, people)?;
    if in_charge {
        Ok(approved)
    } else {
        Err(Refusal::NotInCharge)
    }
}

/// How long an app that was only asked for keeps the service from other organizations.
const ASKED_SECONDS: u64 = 24 * 60 * 60;

/// Whether an organization that asked for an app at `touched` keeps the service from the others
/// here at `now`, both in seconds. Once people come in through it, it does for good.
pub fn keeps_door(in_force: bool, touched: u64, now: u64) -> bool {
    in_force || (touched <= now && now - touched < ASKED_SECONDS)
}

/// The account of someone who is signed in, and wants to come in another way from now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Account {
    /// Whether they belong to the organization that lets people in this way.
    pub belongs: bool,
    /// Whether they belong to another one as well.
    pub elsewhere: bool,
    /// Whether another service vouches for them already.
    pub vouched_for: bool,
    /// Whether that person there opens another account here.
    pub taken: bool,
}

/// Why an account isn't connected to a person at the other service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectRefused {
    /// It isn't in the organization that lets people in this way.
    NotHere,
    /// It is in another organization too, which the service doesn't speak for.
    Elsewhere,
    /// It is connected.
    Connected,
    /// The person there opens another account.
    Taken,
}

impl fmt::Display for ConnectRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ConnectRefused::NotHere => "This way in belongs to an organization you aren't in.",
            ConnectRefused::Elsewhere => {
                "You belong to another organization here as well, and this way in is only for one of them. Keep your \
                 password."
            }
            ConnectRefused::Connected => "You sign in somewhere else already.",
            ConnectRefused::Taken => "The account you showed opens another account here.",
        })
    }
}

impl std::error::Error for ConnectRefused {}

/// Whether `account` may be opened by the other service from now on.
pub fn may_connect(account: Account) -> Result<(), ConnectRefused> {
    if account.vouched_for {
        return Err(ConnectRefused::Connected);
    }
    if !account.belongs {
        return Err(ConnectRefused::NotHere);
    }
    if account.elsewhere {
        return Err(ConnectRefused::Elsewhere);
    }
    if account.taken {
        return Err(ConnectRefused::Taken);
    }
    Ok(())
}

/// The account someone opened from there is in another organization by now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InAnother;

impl fmt::Display for InAnother {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Their account here is in another organization, and this way in doesn't speak for that one.")
    }
}

impl std::error::Error for InAnother {}

/// Whether someone who came this way may get a role with the account they have here.
/// `elsewhere` is whether it belongs to another organization.
pub fn may_come_in(elsewhere: bool) -> Result<(), InAnother> {
    if elsewhere { Err(InAnother) } else { Ok(()) }
}

/// Whether someone new may get an account with a password. `allowed` is what whoever runs
/// Tollgate says about passwords. It counts once someone in charge comes in without one, and
/// never closes a password somebody still needs.
pub fn gives_passwords(allowed: bool, in_charge_without: bool) -> bool {
    allowed || !in_charge_without
}

/// Turning it off would leave nobody in charge with a way in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocksOut;

impl fmt::Display for LocksOut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Every chief engineer here gets in only this way. Someone in charge needs another way first.")
    }
}

impl std::error::Error for LocksOut {}

/// Whether someone's password opens their account again once their way in is turned off. Only if
/// the service vouched for them within the `hours` a sign-in holds: someone whose account was
/// closed there must not get back in with the password they once had. `vouched` and `now` are in
/// seconds.
pub fn password_returns(has_password: bool, vouched: Option<u64>, now: u64, hours: u64) -> bool {
    has_password && session_holds(vouched, now, hours)
}

/// Whether a way in may be turned off, with so many people in charge who get in afterwards: by a
/// password, or through another service that is on.
pub fn may_turn_off(in_charge_left: u64) -> Result<(), LocksOut> {
    if in_charge_left == 0 {
        return Err(LocksOut);
    }
    Ok(())
}
