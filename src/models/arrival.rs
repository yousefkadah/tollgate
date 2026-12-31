use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::organization::access;
use crate::models::{Door, Role, User};

/// Someone who signed in with their account at the company's Microsoft or GitHub and has no role
/// here yet. They have no account either, so nothing opens for them.
#[model]
pub struct Arrival {
    pub id: u64,
    pub organization_id: u64,
    /// Where they signed in.
    pub door: Door,
    /// The company and the person in it, as the trust core names them.
    #[serde(skip)]
    pub identity: String,
    pub name: String,
    pub email: String,
    /// What they are called at GitHub.
    pub login: Option<String>,
    /// Whether their account belongs to another company, which invited them there as a guest.
    pub guest: bool,
    pub seen_at: Timestamp,
    pub turned_away_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct ArrivalPolicy;

#[policy]
impl ArrivalPolicy {
    /// Whoever is in charge gives them a role or turns them away.
    pub async fn decide(user: &User, arrival: &Arrival) -> laravel::Result<Access> {
        access(user, arrival.organization_id, Role::manages_people).await
    }
}
