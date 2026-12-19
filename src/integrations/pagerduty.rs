//! PagerDuty: the incidents a service resolved, read with a read-only REST API key.
//!
//! Only what a proposal may use is read from each incident: its ID, number, link, title,
//! service name, urgency and times, and whether its first trigger came from a person or
//! from which integration. Its description, body and assignees, the trigger's channel and
//! the name of a person who opened it are in the answer too, and are never read.

use laravel::time::{Dates, ToSpan};
use serde_json::Value;
use tollgate_core::improvement::{Incident, Opener};

use super::{Connection, expect_success};
use crate::models::Provider;

/// How many days back resolved incidents are read.
pub const DAYS: i64 = 14;
/// The most incidents one request asks for.
const PAGE: &str = "25";

/// An incident PagerDuty marked resolved.
pub struct ResolvedIncident {
    /// PagerDuty's ID for the incident.
    pub id: String,
    pub url: String,
    pub title: String,
    pub incident: Incident,
}

/// The incidents `service` resolved that were opened in the last [`DAYS`], newest first.
pub async fn resolved_incidents(connection: &Connection, service: &str) -> laravel::Result<Vec<ResolvedIncident>> {
    if !is_id(service) {
        return Err(laravel::Error::msg(format!(
            "{service:?} is not a PagerDuty service ID"
        )));
    }
    let since = (laravel::now() - DAYS.days()).format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let response = connection
        .api()
        .get("/incidents")
        .query([
            ("service_ids[]", service),
            ("statuses[]", "resolved"),
            ("since", since.as_str()),
            ("sort_by", "created_at:desc"),
            ("include[]", "first_trigger_log_entries"),
            ("time_zone", "UTC"),
            ("limit", PAGE),
        ])
        .await?;
    let found: Value = expect_success(response, Provider::Pagerduty, "list the resolved incidents")?.json()?;
    let incidents = found["incidents"]
        .as_array()
        .ok_or_else(|| laravel::Error::msg("PagerDuty answered the incident list with something else"))?;
    Ok(incidents
        .iter()
        .filter(|incident| incident["status"] == "resolved" && is_id(&text(&incident["id"])))
        .map(resolved)
        .collect())
}

fn resolved(incident: &Value) -> ResolvedIncident {
    let id = text(&incident["id"]);
    let number = text(&incident["incident_number"]);
    let agent = &incident["first_trigger_log_entry"]["agent"];
    // A person's name is never read; anything not known to be a person counts as monitoring.
    let opener = if agent["type"] == "user_reference" {
        Opener::Person
    } else {
        Opener::Integration(text(&agent["summary"]))
    };
    let resolved_at = match text(&incident["resolved_at"]) {
        at if at.is_empty() => text(&incident["last_status_change_at"]),
        at => at,
    };
    ResolvedIncident {
        url: text(&incident["html_url"]),
        title: text(&incident["title"]),
        incident: Incident {
            source: Provider::Pagerduty.label().to_string(),
            reference: if number.is_empty() {
                id.clone()
            } else {
                format!("#{number}")
            },
            title: text(&incident["title"]),
            service: text(&incident["service"]["summary"]),
            urgency: text(&incident["urgency"]),
            opened: text(&incident["created_at"]),
            resolved: resolved_at,
            opener,
        },
        id,
    }
}

/// A PagerDuty ID, such as `PT4KHLK`: capital letters and digits.
pub fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}
