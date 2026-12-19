//! One HTTP fake for every service production signals are read from.

use laravel::http::client::{self, HttpFake, Request};

use super::datadog::{self, Datadog};
use super::pagerduty::{self, PagerDuty};
use super::sentry::{self, Sentry};

pub fn fake(sentry: Sentry, pagerduty: PagerDuty, datadog: Datadog) -> HttpFake {
    client::fake()
        .with("sentry.test/*", move |request: &Request| {
            sentry::respond(&sentry, request)
        })
        .with("pagerduty.test/*", move |request: &Request| {
            pagerduty::respond(&pagerduty, request)
        })
        .with("api.datadog.test/*", move |request: &Request| {
            datadog::respond(&datadog, request)
        })
        .prevent_stray_requests()
}
