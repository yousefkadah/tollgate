use laravel::model::update;
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::models::{ExportDestination, ExportDestinationPolicy, User};

/// Tries a failing destination again at the next export, within a minute, instead of
/// waiting out its delay.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut export_destination: ExportDestination,
) -> laravel::Result<Redirect> {
    user.authorize(ExportDestinationPolicy::update, &export_destination)
        .await?;
    update!(export_destination {
        next_attempt_at: None::<Timestamp>,
    })
    .await?;
    Ok(Redirect::back().with("status", "Tollgate tries again within a minute."))
}
