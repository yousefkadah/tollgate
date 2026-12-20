use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::journal;
use crate::models::{ExportDestination, Organization, OrganizationPolicy, User};

/// The longest retention period: ten years.
const MAX_DAYS: i64 = 3650;

#[laravel::input]
#[validate(authenticated)]
pub struct SaveRetention {
    /// Days; empty for none.
    days: Option<i64>,
}

/// Sets how long exported objects stay locked. It applies to objects written from now
/// on; those already locked keep their own date.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut organization: Organization,
    Valid(form): Valid<SaveRetention>,
) -> laravel::Result<Redirect> {
    user.authorize(OrganizationPolicy::set_retention, &organization).await?;
    let days = match form.days {
        Some(days) if (1..=MAX_DAYS).contains(&days) => Some(days),
        Some(_) => invalid!(days => "Use a number of days from 1 to 3650."),
        None => {
            let locking = ExportDestination::query()
                .filter(ExportDestination::organization_id.eq(organization.id))
                .get()
                .await?
                .into_iter()
                .any(|destination| destination.settings.object_lock.is_some());
            if locking {
                invalid!(days => "A bucket locks objects for this long. Change or remove it first.");
            }
            None
        }
    };
    let from = organization.retention_days;
    update!(organization { retention_days: days }).await?;
    journal::record_organization(
        organization.id,
        "retention.changed",
        json!({ "from": from, "to": days, "by": { "id": user.id, "name": user.name } }),
    )
    .await?;
    Ok(Redirect::back().with(
        "status",
        "Retention period saved. It applies to objects written from now on.",
    ))
}
