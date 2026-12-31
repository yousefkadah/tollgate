use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::time::Timestamp;

use crate::actions::microsoft;
use crate::models::organization::access;
use crate::models::{Role, User};

/// The company's own Microsoft, whose people sign in here with their work account. It takes no
/// secret: its IDs are public, and Microsoft signs what it says.
#[model]
pub struct MicrosoftSignIn {
    pub id: u64,
    pub organization_id: u64,
    /// The ID of the company at Microsoft.
    pub tenant_id: String,
    /// The domain the company was found by.
    pub domain: String,
    /// The ID of the app at Microsoft that lets people in. It is on once there is one.
    pub client_id: Option<String>,
    /// The one that is to take its place, and until then changes nothing.
    pub asked_client_id: Option<String>,
    pub asked_by_id: Option<u64>,
    /// When someone in charge came back from Microsoft through the one that was asked for.
    pub tried_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl MicrosoftSignIn {
    /// Tells what was asked for apart from anything else, so an approval names what was read.
    pub fn stamp(&self) -> Option<String> {
        self.asked_client_id
            .as_ref()
            .map(|app| format!("{}/{app}", self.tenant_id))
    }
}

pub struct MicrosoftSignInPolicy;

#[policy]
impl MicrosoftSignInPolicy {
    /// Whoever approves rules agrees to the app that lets people in, but never to one they
    /// asked for.
    pub async fn approve(user: &User, setup: &MicrosoftSignIn) -> laravel::Result<Access> {
        let allowed = access(user, setup.organization_id, Role::approves_rules).await?;
        if !allowed.allowed() || setup.asked_client_id.is_none() {
            return Ok(allowed);
        }
        Ok(match microsoft::may_agree(setup, user).await? {
            Ok(()) => Access::allow(),
            Err(refusal) => Access::deny(refusal.to_string()),
        })
    }

    /// Whoever could agree may say no, and so may whoever asked.
    pub async fn decline(user: &User, setup: &MicrosoftSignIn) -> laravel::Result<Access> {
        access(user, setup.organization_id, Role::approves_rules).await
    }
}
