use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::people::{self, Refusal};
use tollgate_core::solo::ApprovedBy;

use crate::models::organization::access;
use crate::models::{Membership, Organization, Role, User};

/// Someone's way into an organization, or a role with more of a say for someone in it.
#[model]
pub struct Invitation {
    pub id: u64,
    pub organization_id: u64,
    /// Whoever already belongs and gets another role. None for someone new.
    pub user_id: Option<u64>,
    /// Whoever signed in at Microsoft or GitHub and gets their first role. They need no link.
    pub arrival_id: Option<u64>,
    pub email: String,
    pub role: Role,
    pub state: InvitationState,
    pub asked_by_id: u64,
    pub approved_by_id: Option<u64>,
    /// The hash of what the link carries. The link itself is shown once and never stored.
    #[serde(skip)]
    pub link_hash: Option<String>,
    pub link_made_by_id: Option<u64>,
    /// The hash of the code whoever agreed tells the person themselves. It was shown once
    /// too. None where nobody had to agree, and after too many wrong ones.
    #[serde(skip)]
    pub code_hash: Option<String>,
    pub wrong_codes: i32,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
    #[belongs_to]
    pub asked_by: BelongsTo<User>,
}

impl Invitation {
    pub fn expired(&self) -> bool {
        self.expires_at <= laravel::now().timestamp()
    }

    /// Whether it is for an address, and so opens with a link, rather than for someone known.
    pub fn takes_link(&self) -> bool {
        self.user_id.is_none() && self.arrival_id.is_none()
    }

    /// Whether someone new may come in and nobody made their link yet.
    pub fn wants_link(&self) -> bool {
        self.state == InvitationState::Open && self.takes_link() && self.link_hash.is_none() && !self.expired()
    }

    /// Whether a member's new role waits only for the code they enter.
    pub fn wants_code_of(&self, user: &User) -> bool {
        self.state == InvitationState::Open && self.user_id == Some(user.id) && !self.expired()
    }

    /// Whose approval `user`'s would be, as the trust core decides, or why they can't give it.
    pub async fn approval_by(&self, user: &User) -> laravel::Result<Result<ApprovedBy, Refusal>> {
        let people = Organization::people_of(self.organization_id).await?;
        let identity = |id: u64| format!("user:{id}");
        Ok(people::approve(&identity(self.asked_by_id), &identity(user.id), people))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum InvitationState {
    /// Someone else who approves rules has to agree first.
    Asked,
    /// Its link and its code, whichever it takes, work until it ends.
    Open,
    /// They joined, or have their new role.
    Accepted,
    /// Someone in charge took it back or turned it down.
    Withdrawn,
}

pub struct InvitationPolicy;

#[policy]
impl InvitationPolicy {
    /// Whoever approves rules may be the second person, but never for what they asked for.
    pub async fn approve(user: &User, invitation: &Invitation) -> laravel::Result<Access> {
        Ok(match Membership::role_of(invitation.organization_id, user.id).await? {
            None => Access::deny_as_not_found(),
            Some(role) if role.approves_rules() => match invitation.approval_by(user).await? {
                Ok(_) => Access::allow(),
                Err(refusal) => Access::deny(refusal.to_string()),
            },
            Some(_) => Access::deny("Your role does not allow this."),
        })
    }

    /// Whoever could say yes may say no, and so may whoever is in charge.
    pub async fn withdraw(user: &User, invitation: &Invitation) -> laravel::Result<Access> {
        access(user, invitation.organization_id, Role::approves_rules).await
    }

    /// Whoever is in charge makes the link of someone new, unless they have the code.
    pub async fn share(user: &User, invitation: &Invitation) -> laravel::Result<Access> {
        let role = access(user, invitation.organization_id, Role::manages_people).await?;
        if role.allowed() && !invitation.takes_link() {
            return Ok(Access::deny("There is no link to make: they are known here already."));
        }
        let approver = invitation.approved_by_id.map(|id| format!("user:{id}"));
        Ok(
            match people::may_share_link(approver.as_deref(), &format!("user:{}", user.id)) {
                Err(refusal) if role.allowed() => Access::deny(refusal.to_string()),
                _ => role,
            },
        )
    }

    /// Whoever agreed, and nobody else, may have another code.
    pub async fn make_code(user: &User, invitation: &Invitation) -> laravel::Result<Access> {
        let role = access(user, invitation.organization_id, Role::approves_rules).await?;
        Ok(if role.allowed() && invitation.approved_by_id != Some(user.id) {
            Access::deny("Only whoever agreed makes a new code.")
        } else {
            role
        })
    }

    /// A new role is accepted by the person it is for.
    pub async fn accept(user: &User, invitation: &Invitation) -> laravel::Result<Access> {
        Ok(if invitation.user_id == Some(user.id) {
            access(user, invitation.organization_id, |_| true).await?
        } else {
            Access::deny_as_not_found()
        })
    }
}
