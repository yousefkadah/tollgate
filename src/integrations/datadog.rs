//! Datadog: the monitors that fired for a project and have recovered, read by a sign-in or
//! with an API key and an application key.
//!
//! Only what a proposal may use is read from each monitor: its ID, name, type, query,
//! status and when it last fired. Its message, which holds notification handles, its
//! notifications, creator and tags are in the answer too, and are never read. A follow-up
//! reads only when a monitor last fired.

use std::cmp::Reverse;

use laravel::time::Timestamp;
use serde_json::Value;
use tollgate_core::improvement::Monitor;

use super::mcp::Refusal;
use super::signals::Place;
use super::{Connection, allowed, expect_success};
use crate::models::Provider;

/// How many days back a monitor's last firing counts.
pub const DAYS: i64 = 14;
/// The most monitors one request asks for.
const PAGE: &str = "100";

/// A monitor that fired in the last [`DAYS`] and is OK again.
pub struct RecoveredMonitor {
    /// Datadog's ID for the monitor.
    pub id: String,
    pub url: String,
    pub name: String,
    pub monitor: Monitor,
    triggered: Timestamp,
}

/// The tags on the monitors, those that name a service first.
pub async fn tags(connection: &Connection) -> Result<Vec<Place>, Refusal> {
    let asked = connection
        .api()
        .get("/api/v1/monitor/search")
        .query([("per_page", "1")]);
    let found: Value = allowed(asked.await)?.json().map_err(|_| Refusal::Unanswered)?;
    let counted = found["counts"]["tag"].as_array().ok_or(Refusal::Unanswered)?.iter();
    let mut tags: Vec<Place> = counted
        .map(|tag| text(&tag["name"]))
        .filter(|tag| is_tag(tag))
        .map(|tag| Place::called(tag, ""))
        .collect();
    tags.sort_by_key(|tag| (!tag.id.starts_with("service:"), tag.id.clone()));
    Ok(tags)
}

/// Pages of monitors that are read at most.
const PAGES: u64 = 10;

/// Every monitor tagged `tag` as Datadog shows it, and whether there are more than are read.
async fn tagged(connection: &Connection, tag: &str) -> laravel::Result<(Vec<Value>, bool)> {
    if !is_tag(tag) {
        return Err(laravel::Error::msg(format!("{tag:?} is not a Datadog tag")));
    }
    let query = format!("tag:\"{tag}\"");
    let mut monitors = Vec::new();
    for page in 0..PAGES {
        let number = page.to_string();
        let response = connection
            .api()
            .get("/api/v1/monitor/search")
            .query([("query", query.as_str()), ("page", number.as_str()), ("per_page", PAGE)])
            .await?;
        let mut found: Value = expect_success(response, Provider::Datadog, "search the monitors")?.json()?;
        let Value::Array(listed) = found["monitors"].take() else {
            return Err(laravel::Error::msg(
                "Datadog answered the monitor search with something else",
            ));
        };
        let pages = found["metadata"]["page_count"].as_u64().unwrap_or(1);
        let last = listed.is_empty() || page + 1 >= pages;
        monitors.extend(listed);
        if last {
            return Ok((monitors, false));
        }
    }
    Ok((monitors, true))
}

/// The monitors that fired and are OK again.
pub struct Recovered {
    /// The most recent first.
    pub found: Vec<RecoveredMonitor>,
    /// Whether there are monitors nobody read.
    pub more: bool,
}

/// The monitors tagged `tag` that fired in the last [`DAYS`] and are OK again.
pub async fn recovered_monitors(connection: &Connection, tag: &str) -> laravel::Result<Recovered> {
    let (monitors, more) = tagged(connection, tag).await?;
    let since = laravel::now().timestamp().as_second() - DAYS * 86_400;
    let mut found: Vec<RecoveredMonitor> = monitors
        .iter()
        .filter_map(|monitor| {
            let id = monitor["id"].as_u64()?.to_string();
            let triggered = triggered_at(&monitor["last_triggered_ts"])?;
            if monitor["status"] != "OK" || triggered.as_second() < since {
                return None;
            }
            Some(RecoveredMonitor {
                url: format!("{}/monitors/{id}", connection.web_url),
                name: text(&monitor["name"]),
                monitor: Monitor {
                    source: Provider::Datadog.label().to_string(),
                    reference: id.clone(),
                    name: text(&monitor["name"]),
                    monitor_type: text(&monitor["type"]),
                    query: text(&monitor["query"]),
                    triggered: triggered.to_string(),
                },
                id,
                triggered,
            })
        })
        .collect();
    found.sort_by_key(|monitor| Reverse(monitor.triggered));
    Ok(Recovered { found, more })
}

/// When the monitor `id` tagged `tag` last fired, if it ever has.
pub async fn last_triggered(connection: &Connection, tag: &str, id: &str) -> laravel::Result<Option<Timestamp>> {
    let (monitors, _) = tagged(connection, tag).await?;
    let is_it = |monitor: &&Value| monitor["id"].as_u64().is_some_and(|found| found.to_string() == id);
    let gone = || laravel::Error::msg(format!("Datadog has no monitor {id} tagged {tag}"));
    let monitor = monitors.iter().find(is_it).ok_or_else(gone)?;
    Ok(triggered_at(&monitor["last_triggered_ts"]))
}

/// The site most people are on.
pub const USUAL_SITE: &str = "https://app.datadoghq.com";

/// Datadog's sites, each a world of its own, where a person can sign in. Those it has for a
/// government take only keys.
const SITES: [&str; 7] = [
    USUAL_SITE,
    "https://us3.datadoghq.com",
    "https://us5.datadoghq.com",
    "https://app.datadoghq.eu",
    "https://ap1.datadoghq.com",
    "https://ap2.datadoghq.com",
    "https://uk1.datadoghq.com",
];

/// Whether someone can sign in at `address`, which is one of Datadog's own.
pub fn signs_in_at(address: &str) -> bool {
    SITES.contains(&address.trim().trim_end_matches('/'))
}

/// The API's address for the Datadog site at `site`, such as `https://api.datadoghq.eu`
/// for `https://app.datadoghq.eu` and `https://api.us3.datadoghq.com` for
/// `https://us3.datadoghq.com`.
pub fn api_url(site: &str) -> String {
    let host = site.trim_start_matches("https://");
    if host.starts_with("api.") {
        return format!("https://{host}");
    }
    format!("https://api.{}", host.strip_prefix("app.").unwrap_or(host))
}

/// A Datadog key, which is hexadecimal.
pub fn is_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= 128 && key.chars().all(|c| c.is_ascii_alphanumeric())
}

/// A Datadog tag such as `service:api`: it starts with a letter and holds lowercase
/// letters, digits, `_`, `-`, `:`, `.` and `/`, so it can be quoted in a search.
pub fn is_tag(tag: &str) -> bool {
    tag.len() <= 200
        && tag.starts_with(|c: char| c.is_ascii_lowercase())
        && tag
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | ':' | '.' | '/'))
}

/// When a monitor last fired. Datadog's reference doesn't say whether it counts seconds or
/// milliseconds, so a value too large to be seconds is read as milliseconds.
fn triggered_at(value: &Value) -> Option<Timestamp> {
    let raw = value.as_i64()?;
    let seconds = if raw > 100_000_000_000 { raw / 1000 } else { raw };
    Timestamp::from_second(seconds).ok()
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}
