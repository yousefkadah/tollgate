use laravel::db::Json;
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::journal;
use crate::http::handlers::exports;
use crate::models::{
    ExportDestination, ExportDestinationPolicy, ExportKind, ExportSettings, ObjectLock, Organization, User,
};

#[laravel::input]
#[validate(authenticated)]
pub struct NewExport {
    #[validate(required)]
    kind: ExportKind,
    #[validate(required, max_length(100))]
    name: String,
    #[validate(required, max_length(2048))]
    endpoint: String,
    /// The collector's token or API key, or the bucket's secret access key.
    #[validate(max_length(4096))]
    credential: Option<String>,
    /// What HTTPS deliveries are signed with, which the browser makes for you to copy.
    #[validate(max_length(255))]
    secret: Option<String>,
    #[validate(max_length(100))]
    index: Option<String>,
    #[validate(max_length(64))]
    region: Option<String>,
    #[validate(max_length(63))]
    bucket: Option<String>,
    #[validate(max_length(200))]
    prefix: Option<String>,
    #[validate(max_length(128))]
    access_key_id: Option<String>,
    /// `off`, `governance` or `compliance`.
    #[validate(max_length(16))]
    object_lock: Option<String>,
}

/// Sends the organization's record somewhere new: its whole record so far, then each
/// event as it happens.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<NewExport>,
) -> laravel::Result<Redirect> {
    user.authorize(ExportDestinationPolicy::manage, &organization).await?;

    let endpoint = form.endpoint.trim().trim_end_matches('/').to_string();
    let Some(path) = https_path(&endpoint) else {
        invalid!(endpoint => "Use an https:// address, with no user name or password in it.");
    };
    let credential = filled(form.credential.as_deref());
    let mut settings = ExportSettings::default();

    let (credential, secret) = match form.kind {
        ExportKind::S3 => {
            if !path.is_empty() {
                invalid!(endpoint => "Give the S3 endpoint alone, such as https://s3.eu-west-1.amazonaws.com; the bucket goes below.");
            }
            let Some(region) = filled(form.region.as_deref()).filter(|region| valid_region(region)) else {
                invalid!(region => "Give the bucket's region, such as eu-west-1.");
            };
            let Some(bucket) = filled(form.bucket.as_deref()).filter(|bucket| valid_bucket(bucket)) else {
                invalid!(bucket => "Use the bucket's name: 3 to 63 lowercase letters, digits, dots and hyphens.");
            };
            let prefix = match filled(form.prefix.as_deref()) {
                None => None,
                Some(prefix) if valid_prefix(prefix) => Some(format!("{}/", prefix.trim_end_matches('/'))),
                Some(_) => {
                    invalid!(prefix => "Use letters, digits, dots, hyphens, underscores and slashes, with no `..`.")
                }
            };
            let Some(access_key_id) = filled(form.access_key_id.as_deref())
                .filter(|id| id.len() >= 4 && id.chars().all(|c| c.is_ascii_alphanumeric()))
            else {
                invalid!(access_key_id => "Give the access key ID Tollgate writes with.");
            };
            let Some(secret_key) = credential.filter(|key| !key.contains(char::is_whitespace)) else {
                invalid!(credential => "Give the secret access key that goes with it.");
            };
            let object_lock = match form.object_lock.as_deref().map(str::trim).unwrap_or("off") {
                "" | "off" => None,
                "governance" => Some(ObjectLock::Governance),
                "compliance" => Some(ObjectLock::Compliance),
                _ => invalid!(object_lock => "Choose off, governance or compliance."),
            };
            if object_lock.is_some() && organization.retention_days.is_none() {
                invalid!(object_lock => "Set a retention period first: objects are locked for that long.");
            }
            settings.region = Some(region.to_string());
            settings.bucket = Some(bucket.to_string());
            settings.prefix = prefix;
            settings.access_key_id = Some(access_key_id.to_string());
            settings.object_lock = object_lock;
            (Some(secret_key.to_string()), None)
        }
        kind => {
            let credential = match kind {
                ExportKind::Webhook => None,
                _ => match credential.filter(|token| !token.contains(char::is_whitespace)) {
                    Some(token) => Some(token.to_string()),
                    None => invalid!(credential => match kind {
                        ExportKind::Splunk => "Give the HTTP Event Collector token.",
                        ExportKind::Datadog => "Give a Datadog API key.",
                        _ => "Give an Elasticsearch API key, as Elasticsearch encodes it.",
                    }),
                },
            };
            if kind == ExportKind::Elastic {
                let Some(index) = filled(form.index.as_deref()).filter(|index| valid_index(index)) else {
                    invalid!(index => "Use an index name: lowercase letters, digits, dots, hyphens and underscores.");
                };
                settings.index = Some(index.to_string());
            }
            let Some(secret) = filled(form.secret.as_deref())
                .filter(|secret| secret.len() >= 32 && !secret.contains(char::is_whitespace))
            else {
                invalid!(secret => "Use a signing secret of at least 32 characters, with no spaces.");
            };
            (credential, Some(secret.to_string()))
        }
    };

    let destination = create!(ExportDestination {
        organization_id: organization.id,
        kind: form.kind,
        name: form.name.trim(),
        endpoint,
        settings: Json(settings),
        credential,
        secret,
        run_event_cursor: 0,
        organization_event_cursor: 0,
        exported: 0,
        failures: 0,
        created_by_id: user.id,
    })
    .await?;
    journal::record_organization(
        organization.id,
        "export.added",
        json!({ "destination": exports::record_of(&destination), "by": { "id": user.id, "name": user.name } }),
    )
    .await?;
    Ok(Redirect::back().with(
        "status",
        "Destination added. Its first records leave within a minute, starting from the oldest.",
    ))
}

fn filled(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// The path of an `https://` address with a plain host, an optional port and no user,
/// query or fragment; `None` for anything else.
fn https_path(url: &str) -> Option<&str> {
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) || url.contains(['?', '#', '\\']) {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    if authority.contains('@') || authority.is_empty() {
        return None;
    }
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if port.parse::<u16>().is_ok_and(|port| port > 0) => host,
        Some(_) => return None,
        None => authority,
    };
    let plain = !host.is_empty()
        && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        && (host.contains('.') || host == "localhost");
    (plain && !path.split('/').any(|segment| segment == "..")).then_some(path)
}

fn valid_region(region: &str) -> bool {
    region
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn valid_bucket(bucket: &str) -> bool {
    (3..=63).contains(&bucket.len())
        && bucket
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.')
        && bucket.starts_with(|c: char| c.is_ascii_alphanumeric())
        && bucket.ends_with(|c: char| c.is_ascii_alphanumeric())
}

fn valid_prefix(prefix: &str) -> bool {
    !prefix.starts_with('/')
        && prefix
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
        && prefix.split('/').all(|segment| segment != ".." && segment != ".")
}

fn valid_index(index: &str) -> bool {
    !index.starts_with(['-', '_', '+', '.'])
        && index
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
}
