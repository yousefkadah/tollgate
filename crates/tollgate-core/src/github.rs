//! Signing in with an account at GitHub: whose counts.
//!
//! Anyone can make an account at GitHub, so being signed in there says nothing yet. It counts for
//! active members of the company's own organization, and GitHub is asked about that at every
//! sign-in: an app somebody allowed once stays allowed when they leave.
//!
//! People and organizations are known by their numbers. Names change there, and whoever takes a
//! name that became free is somebody else. What such an account may open here is decided the same
//! for every way in ([`crate::vouching`]), and whether an answer belongs to the browser that asked
//! by [`crate::connect::accept`].

use std::fmt;

/// Whose numbers they are. Another GitHub, such as one a company runs itself, counts anew.
pub const SERVER: &str = "github.com";

/// What GitHub says about whoever just signed in there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Said {
    /// The person's number.
    pub person: u64,
    /// Their place in the organization that was asked about, if it has them.
    pub place: Option<Place>,
}

/// Someone's place in an organization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// The number of the person it is about, where GitHub names one.
    pub person: Option<u64>,
    /// The organization's number.
    pub organization: u64,
    /// Whether they are one of its members, rather than someone who only sees its bills.
    pub member: bool,
    /// Whether they are in, rather than only invited.
    pub active: bool,
}

/// Why an account at GitHub doesn't sign anyone in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// GitHub names nobody.
    NoPerson,
    /// They aren't in the organization, or GitHub answered about another one or somebody else.
    NoMember,
    /// They were invited to it and haven't said yes.
    OnlyInvited,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refused::NoPerson => "GitHub didn't say who signed in.",
            Refused::NoMember => "That account isn't a member of your company's organization at GitHub.",
            Refused::OnlyInvited => {
                "Your company invited you to its organization at GitHub. Say yes to that there first."
            }
        })
    }
}

impl std::error::Error for Refused {}

/// Whom GitHub's answer signs in to a Tollgate that takes the members of `organization`.
pub fn accept(said: Said, organization: u64) -> Result<String, Refused> {
    if said.person == 0 {
        return Err(Refused::NoPerson);
    }
    let place = said
        .place
        .filter(|place| organization != 0 && place.organization == organization)
        .filter(|place| place.member && place.person.is_none_or(|person| person == said.person))
        .ok_or(Refused::NoMember)?;
    if !place.active {
        return Err(Refused::OnlyInvited);
    }
    Ok(format!("{}{}", members_of(organization), said.person))
}

/// Whether `identity`, as [`accept`] returns it, came in as a member of `organization`.
pub fn speaks_for(organization: u64, identity: &str) -> bool {
    organization != 0
        && identity
            .strip_prefix(&members_of(organization))
            .is_some_and(|person| !person.is_empty() && person.bytes().all(|byte| byte.is_ascii_digit()))
}

fn members_of(organization: u64) -> String {
    format!("{SERVER}/{organization}/")
}
