//! Setting Tollgate up for its first person, who then holds every role.
//!
//! The way in is a signed link that `tollgate:setup` prints in the terminal of whoever
//! runs Tollgate, so a stranger who finds a new server can't claim it. It works for an
//! hour, and only until the first account exists.

use laravel::hash::Password;
use laravel::model::create;
use laravel::time::ToSpan;
use laravel::{cache, db};

use crate::actions::rules;
use crate::models::{Membership, Organization, Role, RuleDocument, RuleLevel, RuleSet, User};
use crate::support::slug_or;

/// How long a setup link works.
pub const LINK_MINUTES: i64 = 60;

/// What the first person says about themselves.
pub struct FirstPerson<'a> {
    pub name: &'a str,
    pub email: &'a str,
    pub password: &'a Password,
    pub organization: &'a str,
    /// Whether they want to run their own Claude Code on this computer.
    pub own_computer: bool,
}

/// Whether nobody has an account yet.
pub async fn fresh() -> laravel::Result<bool> {
    Ok(!User::query().exists().await?)
}

/// Makes the first account, its organization and the rules to start from, all or nothing.
/// `None` if someone has an account already.
pub async fn run(first: FirstPerson<'_>) -> laravel::Result<Option<(User, Organization)>> {
    cache::lock("tollgate:setup", 1.minutes())?
        .block(10.seconds())
        .get(async || {
            db::transaction(async |_tx| {
                if !fresh().await? {
                    return Ok(None);
                }
                let user = create!(User {
                    name: first.name,
                    email: first.email,
                    password: first.password,
                })
                .await?;
                let organization = create!(Organization {
                    name: first.organization,
                    slug: slug_or(first.organization, "home"),
                })
                .await?;
                create!(Membership {
                    organization_id: organization.id,
                    user_id: user.id,
                    role: Role::ChiefEngineer,
                })
                .await?;
                let set = create!(RuleSet {
                    organization_id: organization.id,
                    level: RuleLevel::Org,
                    name: "Rules for every project",
                })
                .await?;
                let version = rules::propose(&set, &user, starting_rules(first.own_computer), false).await?;
                // Not where single sign-on lets people in: there a second person approves.
                if organization.people().await?.alone() {
                    rules::activate(version, &user).await?;
                }
                Ok(Some((user, organization)))
            })
            .await
        })
        .await
}

/// What holds for every project until its owner changes it: agents may write anywhere a
/// project doesn't protect, and one person may approve the changes they asked for.
fn starting_rules(own_computer: bool) -> RuleDocument {
    RuleDocument {
        writable: Some(vec!["**".into()]),
        requester_may_approve: Some(true),
        own_computer: own_computer.then_some(true),
        ..RuleDocument::default()
    }
}
