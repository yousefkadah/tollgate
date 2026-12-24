//! One person who holds every role.
//!
//! A rule change normally needs two people: one proposes it and another approves it, so
//! nobody loosens the rules alone. Someone who maintains their projects by themselves has
//! nobody to ask, and with that rule could never change anything. So they may approve what
//! they proposed ([`approve_rules`]), but only while no one else belongs to the
//! organization, and the caller records that it was their own approval. As soon as someone
//! joins, two people are needed again, also for a change proposed before, and also once they
//! are gone.
//!
//! The same holds for adding or changing a project from the console ([`may_add_project`]). A project
//! names the image its checks run in, and an image whose test command always succeeds
//! would get past checks that took two people to agree on. In a team that stays with
//! whoever runs Tollgate, on its command line.

use std::fmt;

/// Who belongs to an organization, as far as it decides whether one person may act alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct People {
    /// How many people belong to it, in any role.
    pub members: u64,
    /// Whether people join it through single sign-on. Then the identity provider decides
    /// who belongs, and one member left is not one person: others lose their membership
    /// and get it back as their groups change.
    pub single_sign_on: bool,
    /// Whether someone else belonged to it before. Then removing everybody else doesn't make
    /// one person alone, or whoever is in charge could get past the second person that way.
    /// Whoever runs Tollgate says on its command line when it is one person's own again.
    pub shared: bool,
}

impl People {
    /// Whether one person is the whole organization.
    pub fn alone(self) -> bool {
        self.members == 1 && !self.single_sign_on && !self.shared
    }
}

/// Whose approval puts a rule version in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApprovedBy {
    /// Someone other than whoever proposed it.
    SecondPerson,
    /// Whoever proposed it, alone in the organization.
    Proposer,
}

/// Why someone can't act alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The proposer or the approver isn't named.
    Nameless,
    /// They proposed the change, and aren't the only person in the organization.
    SecondPersonNeeded,
    /// Others belong to the organization, so projects are added and changed on the command
    /// line.
    ProjectsNeedTheCommand,
    /// Others have accounts on this Tollgate, so a folder on its computer may be theirs.
    FolderOnSharedComputer,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::Nameless => "An approval must name who proposed the change and who approves it.",
            Refusal::SecondPersonNeeded => "A second admin must approve a rule version you proposed.",
            Refusal::ProjectsNeedTheCommand => {
                "Your organization has other people in it, so whoever runs Tollgate adds and changes projects, with `tollgate:project` and `tollgate:change-project`."
            }
            Refusal::FolderOnSharedComputer => {
                "Other people have accounts on this Tollgate, so folders on its computer are added and changed with `tollgate:project` and `tollgate:change-project`."
            }
        })
    }
}

/// Whether `approver` may put in force the rule version `proposer` proposed, in an
/// organization of these `people`, and whose approval it then is. Both are identities such
/// as `user:7`. Callers check the approver's role first.
pub fn approve_rules(proposer: &str, approver: &str, people: People) -> Result<ApprovedBy, Refusal> {
    let (proposer, approver) = (proposer.trim(), approver.trim());
    if proposer.is_empty() || approver.is_empty() {
        return Err(Refusal::Nameless);
    }
    if proposer != approver {
        return Ok(ApprovedBy::SecondPerson);
    }
    if people.alone() {
        Ok(ApprovedBy::Proposer)
    } else {
        Err(Refusal::SecondPersonNeeded)
    }
}

/// Where a project's repository is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// On a code host the organization connected, read with its own credential.
    CodeHost,
    /// In a folder on the computer Tollgate runs on, read as Tollgate itself.
    Folder,
}

/// Whether someone may add a project from the console to an organization of these
/// `people`, or change the image, the branch or the name of one there, on a Tollgate where `accounts` people have an account in all.
pub fn may_add_project(people: People, source: Source, accounts: u64) -> Result<(), Refusal> {
    if !people.alone() {
        return Err(Refusal::ProjectsNeedTheCommand);
    }
    if source == Source::Folder && accounts != 1 {
        return Err(Refusal::FolderOnSharedComputer);
    }
    Ok(())
}
