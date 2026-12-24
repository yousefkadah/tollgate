use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::time::Timestamp;

use crate::models::{Membership, Role, User};

/// That this Tollgate was put back from a backup. Until someone in charge says that it is the
/// one in use, it does nothing by itself: it may be only a try, with the real one at work.
#[model]
pub struct Restoration {
    pub id: u64,
    /// The Tollgate that made the backup.
    pub version: String,
    /// When the backup was made.
    pub made_at: Timestamp,
    pub went_on_by_id: Option<u64>,
    pub went_on_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct RestorationPolicy;

#[policy]
impl RestorationPolicy {
    /// There is one Tollgate, however many organizations are in it, so whoever is in charge of
    /// any of them may.
    pub async fn go_on(user: &User, _restoration: &Restoration) -> laravel::Result<Access> {
        let charge = |membership: &Membership| membership.role == Role::ChiefEngineer;
        Ok(if Membership::of(user).await?.iter().any(charge) {
            Access::allow()
        } else {
            Access::deny("A chief engineer says so.")
        })
    }
}
