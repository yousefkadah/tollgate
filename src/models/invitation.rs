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
    pub email: String,
    pub role: Role,
    pub state: InvitationState,
    pub asked_by_id: u64,
    pub approved_by_id: Option<u64>,
    /// The hash of what the link carries. The link itself is shown once and never stored.
    #[serde(skip)]
    pub link_hash: Option<String>,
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

    /// Whether someone new may come in and nobody made their link yet.
    pub fn wants_link(&self) -> bool {
        self.state == InvitationState::Open && self.user_id.is_none() && self.link_hash.is_none() && !self.expired()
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
    /// Its link works until it ends.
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

    pub async fn share(user: &User, invitation: &Invitation) -> laravel::Result<Access> {
        access(user, invitation.organization_id, Role::manages_people).await
    }
}
