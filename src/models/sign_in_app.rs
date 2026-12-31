use laravel::auth::{Access, policy};
use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::prelude::Enum;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::{github, microsoft};

use crate::actions::doors;
use crate::models::organization::access;
use crate::models::{Role, User};

/// Another service whose accounts open one here, once the company's is connected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Door {
    Microsoft,
    Github,
}

impl Door {
    pub const ALL: [Door; 2] = [Door::Microsoft, Door::Github];

    /// How accounts that come in this way name it.
    pub fn key(self) -> &'static str {
        match self {
            Door::Microsoft => "microsoft",
            Door::Github => "github",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Door::Microsoft => "Microsoft",
            Door::Github => "GitHub",
        }
    }
}

/// An app the company has at Microsoft or GitHub, through which its people sign in here. For
/// each of the two there is at most one in force, and one that was asked for.
#[model]
pub struct SignInApp {
    pub id: u64,
    pub organization_id: u64,
    pub door: Door,
    /// What the company is known by there for good: its ID at Microsoft, or the number of its
    /// organization at GitHub.
    pub company: String,
    /// What people call that: the domain it was found by, or the organization's name.
    pub named: String,
    pub client_id: String,
    /// What GitHub knows Tollgate by. Microsoft signs what it says, so there is none for it.
    #[serde(skip)]
    pub client_secret: Option<Encrypted<String>>,
    /// The app's own page at GitHub.
    pub page_url: Option<String>,
    /// Where GitHub sends people back to. It was told when the app was made, and takes no other.
    pub address: Option<String>,
    /// Whether it lets people in. Until then it changes nothing.
    pub in_force: bool,
    pub asked_by_id: Option<u64>,
    /// When someone in charge came back through it.
    pub tried_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl SignInApp {
    /// Tells it apart from any other, so an approval names what was read.
    pub fn stamp(&self) -> String {
        format!("{}/{}", self.company, self.client_id)
    }

    /// Whether `identity`, as the trust core names people, is one of the company's.
    pub fn speaks_for(&self, identity: &str) -> bool {
        match self.door {
            Door::Microsoft => microsoft::speaks_for(&self.company, identity),
            Door::Github => github::speaks_for(self.company_number(), identity),
        }
    }

    /// The number of the organization at GitHub.
    pub fn company_number(&self) -> u64 {
        self.company.parse().unwrap_or(0)
    }
}

pub struct SignInAppPolicy;

#[policy]
impl SignInAppPolicy {
    /// Whoever approves rules agrees to the app that lets people in, but never to one they
    /// asked for.
    pub async fn approve(user: &User, app: &SignInApp) -> laravel::Result<Access> {
        let allowed = access(user, app.organization_id, Role::approves_rules).await?;
        if !allowed.allowed() || app.in_force {
            return Ok(allowed);
        }
        Ok(match doors::may_agree(app, user).await? {
            Ok(()) => Access::allow(),
            Err(refusal) => Access::deny(refusal.to_string()),
        })
    }

    /// Whoever could agree may say no, and so may whoever asked.
    pub async fn decline(user: &User, app: &SignInApp) -> laravel::Result<Access> {
        access(user, app.organization_id, Role::approves_rules).await
    }
}
