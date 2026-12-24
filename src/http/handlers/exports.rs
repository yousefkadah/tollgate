use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::{backups, exports, journal, runs};
use crate::models::{ExportDestination, ExportDestinationPolicy, Membership, Organization, OrganizationEvent, User};
use crate::support::program_here;

/// Where each organization's record goes and how far behind each destination is, for
/// those who answer for it. Credentials are never shown.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let mut organizations = Vec::new();
    for membership in Membership::of(&user).await? {
        if !membership.role.reads_exports() {
            continue;
        }
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        let can_manage = user.can(ExportDestinationPolicy::manage, &organization).await?;
        let rows = ExportDestination::query()
            .filter(ExportDestination::organization_id.eq(organization.id))
            .order_by(ExportDestination::id.asc())
            .get()
            .await?;
        let mut destinations = Vec::new();
        for destination in &rows {
            let (pending, oldest) = exports::backlog(destination).await?;
            destinations.push(json!({
                "id": destination.id,
                "kind": destination.kind,
                "name": destination.name,
                "endpoint": destination.endpoint,
                "settings": settings_of(destination),
                "exported": destination.exported,
                "pending": pending,
                "oldest_pending_at": oldest,
                "failures": destination.failures,
                "last_error": destination.last_error,
                "last_attempt_at": destination.last_attempt_at,
                "last_success_at": destination.last_success_at,
                "next_attempt_at": destination.next_attempt_at,
                "created_at": destination.created_at,
            }));
        }
        let events = OrganizationEvent::query()
            .filter(OrganizationEvent::organization_id.eq(organization.id))
            .count()
            .await?;
        let head = journal::verify_organization(organization.id).await.ok();
        organizations.push(json!({
            "organization": { "id": organization.id, "name": organization.name },
            "retentionDays": organization.retention_days,
            "canManage": can_manage,
            "destinations": destinations,
            "journal": { "events": events, "verified": head.is_some(), "head": head },
        }));
    }
    let in_charge = organizations.iter().any(|entry| entry["canManage"] == true);
    let program = program_here().map_or("tollgate".into(), |program| program.display().to_string());
    let backups = in_charge.then(|| {
        json!({
            "daily": backups::dir().is_some(),
            "late": backups::is_late(),
            "keep": runs::settings().backup_keep,
            "kept": backups::kept(&backups::folder()),
            "command": format!("{program} tollgate:backup"),
        })
    });
    Ok(inertia::render("Exports/Index", props! { organizations, backups }))
}

/// Stops sending the organization's record to a destination. Its removal is recorded in
/// the organization's journal, which the other destinations receive.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    export_destination: ExportDestination,
) -> laravel::Result<Redirect> {
    user.authorize(ExportDestinationPolicy::destroy, &export_destination)
        .await?;
    let organization_id = export_destination.organization_id;
    let record = record_of(&export_destination);
    export_destination.delete().await?;
    journal::record_organization(
        organization_id,
        "export.removed",
        json!({ "destination": record, "by": { "id": user.id, "name": user.name } }),
    )
    .await?;
    Ok(Redirect::back().with("status", "Destination removed. Nothing more is sent there."))
}

/// A destination as the organization's journal names it.
pub fn record_of(destination: &ExportDestination) -> Value {
    json!({
        "id": destination.id,
        "kind": destination.kind,
        "name": destination.name,
        "endpoint": destination.endpoint,
        "bucket": destination.settings.bucket,
        "object_lock": destination.settings.object_lock,
    })
}

/// The settings people may see: the access key ID only by its last four characters.
fn settings_of(destination: &ExportDestination) -> Value {
    let settings = &destination.settings;
    json!({
        "index": settings.index,
        "region": settings.region,
        "bucket": settings.bucket,
        "prefix": settings.prefix,
        "access_key_id": settings.access_key_id.as_deref().map(|id| {
            let tail: String = id.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
            format!("…{tail}")
        }),
        "object_lock": settings.object_lock,
    })
}
