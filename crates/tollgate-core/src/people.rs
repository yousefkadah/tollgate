//! Who belongs to an organization, what letting someone in takes, and how long a way in
//! holds.
//!
//! Two people decide where one could be wrong or bought: rules need a second approval, and
//! so may a change. That only holds if nobody can make the second person up. So in an
//! organization that isn't one person's own, giving someone a say, by letting them in or by
//! raising their role, takes two people as well ([`need_for`], [`approve`]). Taking a say
//! away needs no one else, since that has to be quick, but it never leaves the organization
//! without anyone in charge ([`may_take_away`]), and removing everybody else doesn't make
//! one person alone again ([`People::shared`](crate::solo::People::shared)).
//!
//! Agreeing to a name isn't enough, because a name can be made up too. So what the second
//! person agreed to takes effect with a code that only they get ([`try_code`]), and they tell
//! it to the person themselves. Someone new needs a link as well, which the second person
//! never makes ([`may_share_link`]): whoever asked has the link, whoever agreed has the
//! code, and only the person both of them reached has the two.
//!
//! The same holds for where models get code ([`need_for_route`]): a new address, another key
//! or more sensitive code takes two people.
//!
//! A project is open to everyone in its organization until someone limits it to the people
//! it names ([`sees_project`]).
//!
//! A way in ends by itself: a token on its date, and a person's session and tokens some time
//! after their identity provider last vouched for them ([`session_holds`], [`token_holds`]).

use std::fmt;

use crate::hash::Digest;
use crate::rules::DataClass;
use crate::solo::{ApprovedBy, People};

const DAY: u64 = 24 * 60 * 60;

/// How many days an invitation works.
pub const INVITATION_DAYS: u64 = 7;

/// How many wrong codes a second person's agreement takes. After that they make a new one.
pub const CODE_TRIES: u32 = 5;

/// The most days an API token works before a new one is needed.
pub const LONGEST_TOKEN_DAYS: u64 = 365;

/// How many days after their last sign-in through the identity provider a person's API
/// tokens still work. Someone removed there can't sign in again, so their tokens end too.
pub const VOUCHED_DAYS: u64 = 30;

/// What a role gives a say in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Say {
    /// Whether changes ship on this person's approval.
    pub changes: bool,
    /// Whether rules come into force on this person's approval.
    pub rules: bool,
    /// Whether this person proposes rules and manages people, keys and connections.
    pub charge: bool,
}

impl Say {
    /// Whether this is a say in something `before` had none in.
    pub fn adds_to(self, before: Say) -> bool {
        (self.changes && !before.changes) || (self.rules && !before.rules) || (self.charge && !before.charge)
    }
}

/// Whose word it takes to give someone a role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    /// Whoever is in charge does it alone.
    OnePerson,
    /// Someone else who approves rules has to agree.
    SecondPerson,
}

/// Why a change to who belongs to an organization is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// People join through the identity provider, and its groups give them their role.
    IdentityProvider,
    /// Nobody would be left who proposes rules and manages people.
    LastInCharge,
    /// An approval must name who asked for the change and who approves it.
    Nameless,
    /// Whoever asked for it can't also be the second person.
    SecondPersonNeeded,
    /// Only someone in charge can ask for this, and whoever asked isn't anymore.
    NotInCharge,
    /// Whoever agreed to someone new has their code, so they don't get the link too.
    HasTheCode,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::IdentityProvider => {
                "People join through your identity provider, and its groups give them their role. Change them there."
            }
            Refusal::LastInCharge => {
                "This is the only chief engineer. Make someone else one first, so that somebody can still set the rules."
            }
            Refusal::Nameless => "An approval must name who asked for the change and who approves it.",
            Refusal::SecondPersonNeeded => {
                "You asked for this yourself, so someone else who approves rules has to agree."
            }
            Refusal::NotInCharge => {
                "Whoever asked for this isn't in charge here anymore. Someone who is has to ask for it again."
            }
            Refusal::HasTheCode => {
                "You agreed to this person and have their code, so someone else in charge makes their link."
            }
        })
    }
}

impl std::error::Error for Refusal {}

/// Whose word it takes to give someone who had `before` the say in `after`, in an
/// organization of these `people`. Someone new had none before.
pub fn need_for(before: Say, after: Say, people: People) -> Result<Need, Refusal> {
    if people.single_sign_on {
        return Err(Refusal::IdentityProvider);
    }
    if people.alone() || !after.adds_to(before) {
        return Ok(Need::OnePerson);
    }
    Ok(Need::SecondPerson)
}

/// What decides where a model route sends code, and on whose key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach<'a> {
    /// The API its server speaks.
    pub provider: &'a str,
    /// The server.
    pub address: &'a str,
    /// Which key its calls carry.
    pub credential: &'a str,
    /// The most sensitive code it may get.
    pub most: DataClass,
}

/// Whose word it takes that a model route with `before`, `None` for a new one, sends code
/// where `after` says, in an organization of these `people`. A new address, another key or
/// more sensitive code can each carry code out, so they take two people like the rules do.
pub fn need_for_route(before: Option<Reach<'_>>, after: Reach<'_>, people: People) -> Need {
    let widens = before.is_none_or(|before| {
        (before.provider, before.address, before.credential) != (after.provider, after.address, after.credential)
            || after.most > before.most
    });
    if people.alone() || !widens {
        Need::OnePerson
    } else {
        Need::SecondPerson
    }
}

/// Whether `approver` may be the second person for what `asker` asked for, in an
/// organization of these `people`, and whose approval it then is. Both are identities such
/// as `user:7`. Callers check the approver's role first.
pub fn approve(asker: &str, approver: &str, people: People) -> Result<ApprovedBy, Refusal> {
    let (asker, approver) = (asker.trim(), approver.trim());
    if asker.is_empty() || approver.is_empty() {
        return Err(Refusal::Nameless);
    }
    if asker != approver {
        return Ok(ApprovedBy::SecondPerson);
    }
    if people.alone() {
        Ok(ApprovedBy::Proposer)
    } else {
        Err(Refusal::SecondPersonNeeded)
    }
}

/// Whether `sharer` may make the link of someone new whom `approver` agreed to, `None` where
/// nobody had to. Both are identities such as `user:7`. Whoever had both the link and the
/// code could join as the person.
pub fn may_share_link(approver: Option<&str>, sharer: &str) -> Result<(), Refusal> {
    if sharer.trim().is_empty() {
        return Err(Refusal::Nameless);
    }
    if approver.is_some_and(|approver| approver.trim() == sharer.trim()) {
        return Err(Refusal::HasTheCode);
    }
    Ok(())
}

/// What a code someone gave does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tried {
    /// It is the one the second person got.
    Opens,
    /// It isn't, and this many tries are left.
    Wrong(u32),
    /// No code opens it anymore, not even the right one, until there is a new one.
    Ended,
}

/// Tries the code whose hash is `given` on an agreement whose code has the hash `kept`,
/// after `wrong` wrong ones. Whoever asked has the link and could try every code, so only
/// a few count.
pub fn try_code(kept: Option<&Digest>, given: &Digest, wrong: u32) -> Tried {
    let Some(kept) = kept.filter(|_| wrong < CODE_TRIES) else {
        return Tried::Ended;
    };
    if kept == given {
        return Tried::Opens;
    }
    match CODE_TRIES - wrong - 1 {
        0 => Tried::Ended,
        left => Tried::Wrong(left),
    }
}

/// Whether someone may lose what `before` gave them for `after`, `None` when they leave,
/// while `others_in_charge` others are in charge.
pub fn may_take_away(before: Say, after: Option<Say>, others_in_charge: u64) -> Result<(), Refusal> {
    let stays = after.is_some_and(|after| after.charge);
    if before.charge && !stays && others_in_charge == 0 {
        return Err(Refusal::LastInCharge);
    }
    Ok(())
}

/// Whether someone in the organization sees a project. `every` is whether their role sees
/// all of them, `limited` whether the project is only for the people it names, and `named`
/// whether they are one of those.
pub fn sees_project(every: bool, limited: bool, named: bool) -> bool {
    every || !limited || named
}

/// Whether a session that began at `signed_in` still holds at `now`, both in seconds, for
/// someone the identity provider vouches for `hours` at a time. A session that doesn't say
/// when it began, or that began in the future, doesn't hold.
pub fn session_holds(signed_in: Option<u64>, now: u64, hours: u64) -> bool {
    signed_in.is_some_and(|began| began <= now && now - began < hours.saturating_mul(60 * 60))
}

/// Whether someone is still signed in at `now`. `linked` is whether a service vouches for them,
/// and `vouched` when it did for this session, both as in [`session_holds`]. A session it opened
/// ends on time even if they have a password again since: they may have left meanwhile.
pub fn still_in(linked: bool, vouched: Option<u64>, now: u64, hours: u64) -> bool {
    (!linked && vouched.is_none()) || session_holds(vouched, now, hours)
}

/// Whether someone may sign in with a password. `linked` is whether they have signed in
/// through the identity provider, `single_sign_on` whether that is on, and `passwords`
/// whether whoever runs Tollgate still allows passwords beside it.
pub fn password_opens(linked: bool, single_sign_on: bool, passwords: bool) -> bool {
    !single_sign_on || (passwords && !linked)
}

/// What decides whether an API token still works, in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Token {
    /// When it ends. A token without an end doesn't work.
    pub expires: Option<u64>,
    /// Whether whoever it acts for signs in through the identity provider.
    pub vouched_for: bool,
    /// When they last signed in.
    pub signed_in: Option<u64>,
}

/// Whether a token still works at `now`. What it may do is checked with every request, by
/// the role of whoever it acts for.
pub fn token_holds(token: Token, now: u64) -> bool {
    let in_time = token.expires.is_some_and(|end| now < end);
    let vouched = !token.vouched_for
        || token
            .signed_in
            .is_some_and(|at| at <= now && now - at < VOUCHED_DAYS * DAY);
    in_time && vouched
}
