//! A Tollgate that was put back from a backup waits before it does anything by itself.
//!
//! Someone may only be trying a backup while the real Tollgate is at work. Two of them would
//! start the same tickets, send the same records and use up each other's sign-ins, which
//! most services let one of them renew once.

use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde_json::json;

use crate::actions::journal;
use crate::models::{Organization, Restoration, User};

/// What stands where Tollgate would renew a sign-in.
pub const WAITS: &str = "Tollgate was put back from a backup and waits. A chief engineer lets it go on, on the \
                         dashboard.";

/// Whether Tollgate does things by itself.
pub async fn acts() -> laravel::Result<bool> {
    Ok(waiting().await?.is_none())
}

/// The restoration nobody has answered yet.
pub async fn waiting() -> laravel::Result<Option<Restoration>> {
    Restoration::query()
        .filter(Restoration::went_on_at.is_null())
        .latest(Restoration::id)
        .first()
        .await
}

/// Has Tollgate wait, because it was just put back from a backup that `version` made.
pub async fn wait(version: &str, made_at: Timestamp) -> laravel::Result<Restoration> {
    create!(Restoration {
        version: version,
        made_at: made_at,
        went_on_by_id: None::<u64>,
        went_on_at: None::<Timestamp>,
    })
    .await
}

/// `user` says that this is the Tollgate in use. Callers authorize.
pub async fn go_on(restoration: &Restoration, user: &User) -> laravel::Result<()> {
    let answered = update!(Restoration::query().filter(Restoration::went_on_at.is_null()) {
        went_on_by_id: Some(user.id),
        went_on_at: Some(laravel::now().timestamp()),
    })
    .await?;
    if answered == 0 {
        return Ok(());
    }
    let said = json!({
        "made_at": restoration.made_at,
        "by": { "id": user.id, "name": user.name },
    });
    for organization in Organization::all().await? {
        // Nothing can be added to a journal that was changed, and that is no reason to wait.
        if journal::verify_organization(organization.id).await.is_ok() {
            journal::record_organization(organization.id, "backup.went_on", said.clone()).await?;
        }
    }
    Ok(())
}
