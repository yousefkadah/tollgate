//! PagerDuty: the incidents a service resolved, read by a sign-in or with a read-only REST
//! API key.
//!
//! Only what a proposal may use is read from each incident: its ID, number, link, title,
//! service name, urgency and times, and whether its first trigger came from a person or
//! from which integration. Its description, body and assignees, the trigger's channel and
//! the name of a person who opened it are in the answer too, and are never read. A
//! follow-up reads only an incident's ID, key, title, times and whether a person opened it.

use laravel::time::{Dates, Timestamp, ToSpan};
use serde_json::Value;
use tollgate_core::improvement::{Incident, Opener};

use super::mcp::Refusal;
use super::signals::Place;
use super::{Connection, allowed, expect_success};
use crate::models::Provider;

/// PagerDuty's API for accounts in Europe. Everyone else's is the usual one.
const IN_EUROPE: &str = "https://api.eu.pagerduty.com";

/// The API that a sign-in is for, by the servers it names, if it isn't the usual one.
pub fn region(meant_for: &[String]) -> Option<&'static str> {
    meant_for.iter().any(|server| server == IN_EUROPE).then_some(IN_EUROPE)
}

/// How many days back resolved incidents are read.
pub const DAYS: i64 = 14;
/// The most incidents one request asks for.
pub(super) const PAGE: &str = "25";

/// An incident PagerDuty marked resolved.
pub struct ResolvedIncident {
    /// PagerDuty's ID for the incident.
    pub id: String,
    pub url: String,
    pub title: String,
    pub incident: Incident,
}

/// Pages of a hundred services each that are read at most.
const SERVICE_PAGES: usize = 10;

/// The account's services, by name.
pub async fn services(connection: &Connection) -> Result<Vec<Place>, Refusal> {
    let mut found = Vec::new();
    for page in 0..SERVICE_PAGES {
        let offset = (page * 100).to_string();
        let asked = connection
            .api()
            .get("/services")
            .query([("limit", "100"), ("offset", offset.as_str())]);
        let listed: Value = allowed(asked.await)?.json().map_err(|_| Refusal::Unanswered)?;
        let services = listed["services"].as_array().ok_or(Refusal::Unanswered)?.iter();
        found.extend(services.filter_map(|service| {
            let id = text(&service["id"]);
            is_id(&id).then(|| Place::called(id, &text(&service["name"])))
        }));
        if listed["more"] != true {
            break;
        }
    }
    found.sort_by_key(|place| place.name.to_lowercase());
    Ok(found)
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

/// An incident as a follow-up reads it.
#[derive(Debug)]
pub struct Opened {
    pub id: String,
    /// The key PagerDuty groups an integration's alerts under, if it has one.
    pub key: String,
    pub title: String,
    pub by_person: bool,
    pub opened: Timestamp,
    pub resolved: Option<Timestamp>,
}

impl Opened {
    /// Minutes from opening to resolution, once resolved.
    pub fn resolve_minutes(&self) -> Option<i64> {
        self.resolved
            .map(|resolved| (resolved.as_second() - self.opened.as_second()) / 60)
    }

    /// Whether `other` is this incident again: the same key, or without one the same title.
    pub fn recurs_as(&self, other: &Opened) -> bool {
        other.id != self.id
            && if self.key.is_empty() {
                !self.title.is_empty() && other.title == self.title
            } else {
                other.key == self.key
            }
    }
}

/// The incident `id`, as a follow-up reads it.
pub async fn incident(connection: &Connection, id: &str) -> laravel::Result<Opened> {
    if !is_id(id) {
        return Err(laravel::Error::msg(format!("{id:?} is not a PagerDuty incident ID")));
    }
    let response = connection
        .api()
        .get("/incidents/{id}")
        .url_parameters([("id", id)])
        .query([("include[]", "first_trigger_log_entries")])
        .await?;
    let found: Value = expect_success(response, Provider::Pagerduty, "show the incident")?.json()?;
    opened(&found["incident"])
        .ok_or_else(|| laravel::Error::msg(format!("PagerDuty answered incident {id} without its times")))
}

/// Pages of incidents one follow-up reads at most.
const PAGES: usize = 5;

/// The incidents opened on `service` after `since`, oldest first.
pub async fn opened_since(connection: &Connection, service: &str, since: Timestamp) -> laravel::Result<Vec<Opened>> {
    if !is_id(service) {
        return Err(laravel::Error::msg(format!(
            "{service:?} is not a PagerDuty service ID"
        )));
    }
    let (from, until) = (since.to_string(), laravel::now().timestamp().to_string());
    let mut incidents = Vec::new();
    for page in 0..PAGES {
        let offset = (page * 100).to_string();
        let response = connection
            .api()
            .get("/incidents")
            .query([
                ("service_ids[]", service),
                ("since", from.as_str()),
                ("until", until.as_str()),
                ("sort_by", "created_at:asc"),
                ("include[]", "first_trigger_log_entries"),
                ("time_zone", "UTC"),
                ("limit", "100"),
                ("offset", offset.as_str()),
            ])
            .await?;
        let found: Value = expect_success(response, Provider::Pagerduty, "list the incidents")?.json()?;
        let listed = found["incidents"]
            .as_array()
            .ok_or_else(|| laravel::Error::msg("PagerDuty answered the incident list with something else"))?;
        incidents.extend(listed.iter().filter_map(opened));
        if found["more"] != true {
            break;
        }
    }
    incidents.retain(|incident| incident.opened > since);
    incidents.sort_by_key(|incident| incident.opened);
    Ok(incidents)
}

fn opened(incident: &Value) -> Option<Opened> {
    let id = text(&incident["id"]);
    if !is_id(&id) {
        return None;
    }
    let at = |field: &str| incident[field].as_str().and_then(|at| at.parse::<Timestamp>().ok());
    let resolved = (incident["status"] == "resolved")
        .then(|| at("resolved_at").or_else(|| at("last_status_change_at")))
        .flatten();
    Some(Opened {
        id,
        key: text(&incident["incident_key"]),
        title: text(&incident["title"]),
        by_person: incident["first_trigger_log_entry"]["agent"]["type"] == "user_reference",
        opened: at("created_at")?,
        resolved,
    })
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
