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

use super::{Connection, expect_success};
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

/// The monitors tagged `tag` that fired in the last [`DAYS`] and are OK again, the most
/// recent first.
pub async fn recovered_monitors(connection: &Connection, tag: &str) -> laravel::Result<Vec<RecoveredMonitor>> {
    if !is_tag(tag) {
        return Err(laravel::Error::msg(format!("{tag:?} is not a Datadog tag")));
    }
    let query = format!("tag:\"{tag}\"");
    let response = connection
        .api()
        .get("/api/v1/monitor/search")
        .query([("query", query.as_str()), ("page", "0"), ("per_page", PAGE)])
        .await?;
    let found: Value = expect_success(response, Provider::Datadog, "search the monitors")?.json()?;
    let monitors = found["monitors"]
        .as_array()
        .ok_or_else(|| laravel::Error::msg("Datadog answered the monitor search with something else"))?;
    let since = laravel::now().timestamp().as_second() - DAYS * 86_400;
    let mut recovered: Vec<RecoveredMonitor> = monitors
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
    recovered.sort_by_key(|monitor| Reverse(monitor.triggered));
    Ok(recovered)
}

/// Pages of monitors one follow-up reads at most.
const PAGES: u64 = 10;

/// When the monitor `id` tagged `tag` last fired, if it ever has.
pub async fn last_triggered(connection: &Connection, tag: &str, id: &str) -> laravel::Result<Option<Timestamp>> {
    if !is_tag(tag) {
        return Err(laravel::Error::msg(format!("{tag:?} is not a Datadog tag")));
    }
    let query = format!("tag:\"{tag}\"");
    for page in 0..PAGES {
        let number = page.to_string();
        let response = connection
            .api()
            .get("/api/v1/monitor/search")
            .query([("query", query.as_str()), ("page", number.as_str()), ("per_page", PAGE)])
            .await?;
        let found: Value = expect_success(response, Provider::Datadog, "search the monitors")?.json()?;
        let monitors = found["monitors"]
            .as_array()
            .ok_or_else(|| laravel::Error::msg("Datadog answered the monitor search with something else"))?;
        if let Some(monitor) = monitors
            .iter()
            .find(|monitor| monitor["id"].as_u64().is_some_and(|found| found.to_string() == id))
        {
            return Ok(triggered_at(&monitor["last_triggered_ts"]));
        }
        let pages = found["metadata"]["page_count"].as_u64().unwrap_or(1);
        if monitors.is_empty() || page + 1 >= pages {
            break;
        }
    }
    Err(laravel::Error::msg(format!("Datadog has no monitor {id} tagged {tag}")))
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
