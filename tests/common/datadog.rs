//! A Datadog stand-in, at site `datadog.test`, whose monitors tagged `service:checkout`
//! include two that fired in the last days and are OK again, one that fired a month ago,
//! one still alerting and one that never fired. It reports one trigger time in seconds and
//! one in milliseconds. Each of its `more_pages` holds another one that recovered.
//! Each monitor carries what a proposal must never read: its message, with notification
//! handles, its notifications and its creator.

use std::sync::{Arc, Mutex};

use laravel::http::client::{self, FakeResponse, Request};
use serde_json::{Value, json};

/// The site's address; its API is at `api.datadog.test`.
pub const URL: &str = "https://datadog.test";
pub const API: &str = "https://api.datadog.test";
pub const API_KEY: &str = "0123456789abcdef0123456789abcdef";
pub const APPLICATION_KEY: &str = "fedcba9876543210fedcba9876543210fedcba98";
pub const TAG: &str = "service:checkout";

/// What the fake answers, and the requests it was sent.
#[derive(Clone, Default)]
pub struct Datadog {
    /// Answer everything with 503.
    pub down: bool,
    /// How many pages the monitors fill beside the first.
    pub more_pages: u64,
    pub requests: Arc<Mutex<Vec<String>>>,
}

impl Datadog {
    /// Every request so far, as `path?query`.
    pub fn requested(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

pub fn respond(datadog: &Datadog, request: &Request) -> FakeResponse {
    let url = request.url().trim_start_matches(API).to_string();
    datadog.requests.lock().unwrap().push(url.clone());
    if datadog.down {
        return client::response().status(503);
    }
    if !request.has_header("dd-api-key", API_KEY) || !request.has_header("dd-application-key", APPLICATION_KEY) {
        return client::response().status(403);
    }
    let path = url.split('?').next().unwrap_or_default();
    let tagged = url.contains("service%3Acheckout") || url.contains("service:checkout");
    let pages = 1 + datadog.more_pages;
    match path {
        "/api/v1/monitor/search" if tagged && pages > 1 && !url.contains("&page=0") => client::response().json(json!({
            "monitors": [monitor(506, "Checkout cache misses", "metric alert", "OK", Some(seconds_ago(4)))],
            "metadata": { "page_count": pages, "per_page": 100 },
            "counts": {},
        })),
        "/api/v1/monitor/search" if tagged => client::response().json(json!({
            "monitors": [
                monitor(501, "Checkout p99 latency is high", "query alert", "OK", Some(seconds_ago(3))),
                monitor(502, "Checkout queue depth", "metric alert", "OK", Some(seconds_ago(30))),
                monitor(503, "Checkout 5xx rate", "query alert", "Alert", Some(seconds_ago(1))),
                monitor(504, "Checkout disk space", "metric alert", "OK", None),
                monitor(505, "Checkout error rate", "metric alert", "OK", Some(seconds_ago(2) * 1000)),
            ],
            "metadata": {
                "page": 0,
                "page_count": pages,
                "per_page": 100,
                "total_count": 5,
            },
            "counts": {},
        })),
        "/api/v1/monitor/search" => client::response().json(json!({
            "monitors": [],
            "metadata": { "total_count": 5 },
            "counts": { "tag": [
                { "count": 5, "name": "env:production" },
                { "count": 5, "name": TAG },
                { "count": 1, "name": "Not A Tag" },
                { "count": 2, "name": "service:billing" },
            ] },
        })),
        _ => client::response().status(404),
    }
}

/// When something happened `days` ago, in seconds since the epoch.
pub fn seconds_ago(days: i64) -> i64 {
    laravel::now().timestamp().as_second() - days * 86_400
}

fn monitor(id: u64, name: &str, kind: &str, status: &str, triggered: Option<i64>) -> Value {
    json!({
        "id": id,
        "name": name,
        "type": kind,
        "query": format!("avg(last_5m):p99:trace.http.request{{service:checkout}} > {id}"),
        "status": status,
        "last_triggered_ts": triggered,
        "message": "MESSAGE-SECRET {{#is_alert}} @slack-ops @jane@example.com {{/is_alert}}",
        "creator": { "email": "jane@example.com", "handle": "jane@example.com", "name": "Jane Doe" },
        "notifications": [{ "handle": "oncall@example.com", "name": "On-call" }],
        "tags": [TAG, "team:payments"],
        "classification": "apm",
        "org_id": 1,
    })
}
