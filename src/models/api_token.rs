use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Membership, Role, User};

/// A token for scripts and CI. It can start runs and read them, nothing more: approving
/// changes, editing rules and reading integration secrets need a browser session.
#[model]
pub struct ApiToken {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    #[serde(skip)]
    pub token_hash: String,
    pub scopes: Json<Vec<Scope>>,
    pub last_used_at: Option<Timestamp>,
    /// When it stops working. One without an end doesn't work.
    pub expires_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct ApiTokenPolicy;

#[policy]
impl ApiTokenPolicy {
    /// Its owner cancels a token, and so does whoever manages the people its owner works with.
    pub async fn cancel(user: &User, token: &ApiToken) -> laravel::Result<Access> {
        if token.user_id == user.id {
            return Ok(Access::allow());
        }
        let owner = User::find_or_fail(token.user_id).await?;
        for membership in Membership::of(&owner).await? {
            let role = Membership::role_of(membership.organization_id, user.id).await?;
            if role.is_some_and(Role::manages_people) {
                return Ok(Access::allow());
            }
        }
        Ok(Access::deny_as_not_found())
    }
}

/// Everything an API token can ever be allowed to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
pub enum Scope {
    #[serde(rename = "runs:submit")]
    SubmitRuns,
    #[serde(rename = "runs:read")]
    ReadRuns,
}

impl Scope {
    pub fn parse(name: &str) -> Option<Scope> {
        match name {
            "runs:submit" => Some(Scope::SubmitRuns),
            "runs:read" => Some(Scope::ReadRuns),
            _ => None,
        }
    }
}

/// The scopes of the token that authenticated this request.
#[derive(Clone, Debug)]
pub struct TokenScopes(pub Vec<Scope>);
