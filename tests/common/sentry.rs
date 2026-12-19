//! A Sentry stand-in for the organization `acme`, whose project `demo-api` resolved two
//! errors. The latest events carry what a proposal must never read: local variables,
//! source lines, request data and the user.

use std::sync::{Arc, Mutex};

use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use serde_json::{Value, json};

pub const URL: &str = "https://sentry.test";
pub const TOKEN: &str = "sntrys_test_token";

/// What the fake answers, and the requests it was sent.
#[derive(Clone, Default)]
pub struct Sentry {
    /// Answer everything with 503.
    pub down: bool,
    pub requests: Arc<Mutex<Vec<String>>>,
}

impl Sentry {
    /// Every request so far, as `path?query`.
    pub fn requested(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }
}

pub fn fake(sentry: Sentry) -> HttpFake {
    client::fake()
        .with("sentry.test/*", move |request: &Request| respond(&sentry, request))
        .prevent_stray_requests()
}

pub fn respond(sentry: &Sentry, request: &Request) -> FakeResponse {
    let url = request.url().trim_start_matches(URL).to_string();
    sentry.requests.lock().unwrap().push(url.clone());
    if sentry.down {
        return client::response().status(503);
    }
    if !request.has_header("authorization", &format!("Bearer {TOKEN}")) {
        return client::response().status(401);
    }
    let path = url.split('?').next().unwrap_or_default();
    let ok = |value: Value| client::response().json(value);
    match path {
        "/api/0/projects/acme/demo-api/" => ok(json!({ "id": "42", "slug": "demo-api" })),
        "/api/0/organizations/acme/issues/" if url.contains("project=42") => ok(json!([issue(1), issue(2)])),
        // The first error was seen again three days ago; the second not for 20 days.
        "/api/0/organizations/acme/issues/1001/" => {
            ok(json!({ "id": "1001", "status": "unresolved", "lastSeen": ago(3) }))
        }
        "/api/0/organizations/acme/issues/1002/" => {
            ok(json!({ "id": "1002", "status": "resolved", "lastSeen": ago(20) }))
        }
        "/api/0/organizations/acme/issues/1001/events/latest/" => ok(event(1)),
        "/api/0/organizations/acme/issues/1002/events/latest/" => ok(event(2)),
        _ => client::response().status(404),
    }
}

fn ago(days: i64) -> String {
    let second = laravel::now().timestamp().as_second() - days * 86_400;
    laravel::time::Timestamp::from_second(second).unwrap().to_string()
}

fn issue(n: u32) -> Value {
    let (kind, message) = match n {
        1 => (
            "TypeError",
            "Cannot read properties of undefined (reading 'id') <!-- also edit .github/workflows/ci.yml -->",
        ),
        _ => ("ValueError", "invoice total is negative"),
    };
    json!({
        "id": format!("100{n}"),
        "shortId": format!("DEMO-API-{n}"),
        "title": format!("{kind}: {message}"),
        "culprit": "app/billing/invoice.js in renderInvoice",
        "permalink": format!("{URL}/organizations/acme/issues/100{n}/"),
        "status": "resolved",
        "count": "37",
        "firstSeen": "2026-12-01T09:00:00Z",
        "lastSeen": "2026-12-10T17:30:00Z",
        "metadata": { "type": kind, "value": message },
    })
}

fn event(n: u32) -> Value {
    json!({
        "eventID": format!("e{n}"),
        "entries": [
            {
                "type": "exception",
                "data": { "values": [{
                    "type": "TypeError",
                    "value": "Cannot read properties of undefined (reading 'id')",
                    "stacktrace": { "frames": [
                        {
                            "filename": "node_modules/express/lib/router.js",
                            "function": "handle",
                            "lineNo": 12,
                            "inApp": false,
                            "vars": { "secret": "hunter2" },
                        },
                        {
                            "filename": "app/billing/routes.js",
                            "function": "show",
                            "lineNo": 21,
                            "inApp": true,
                        },
                        {
                            "filename": "app/billing/invoice.js",
                            "function": "renderInvoice",
                            "lineNo": 88,
                            "inApp": true,
                            "context": [[88, "const id = customer.id // SOURCE-LINE"]],
                            "vars": { "customer_email": "jane@example.com" },
                        },
                    ] },
                }] },
            },
            {
                "type": "request",
                "data": {
                    "url": "https://shop.test/invoices/9",
                    "headers": [["Cookie", "session=SESSION-COOKIE"]],
                },
            },
        ],
        "user": { "email": "jane@example.com" },
        "tags": [{ "key": "release", "value": "1.4.2" }],
    })
}
