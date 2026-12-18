use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::User;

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
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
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
