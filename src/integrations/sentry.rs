//! Sentry: the errors a project resolved, read with the organization's token.
//!
//! Only what a proposal may use is read from each answer: the issue's reference, link,
//! title, counts and dates, the error's type and message, and the latest event's stack
//! frames as file, function and line. Local variables, source lines, request data, tags,
//! breadcrumbs and users are in the answer too, and are never read. A follow-up reads only
//! when an issue was last seen.

use laravel::time::Timestamp;
use serde_json::Value;
use tollgate_core::improvement::{Frame, ProductionError};

use super::mcp::Refusal;
use super::signals::Place;
use super::{Connection, allowed, expect_success};
use crate::models::Provider;

/// How far back resolved errors are read.
pub const PERIOD: &str = "14d";
/// The most issues one request asks for.
pub(super) const PAGE: &str = "25";

/// An issue Sentry marked resolved.
pub struct ResolvedError {
    /// Sentry's ID for the issue.
    pub id: String,
    /// Its short ID, such as `API-3F`.
    pub reference: String,
    pub url: String,
    pub title: String,
    issue: Value,
}

/// The issues `project` resolved that were seen in the last [`PERIOD`], newest first.
pub async fn resolved_errors(connection: &Connection, project: &str) -> laravel::Result<Vec<ResolvedError>> {
    let organization = organization(connection)?;
    if !is_slug(project) {
        return Err(laravel::Error::msg(format!("{project:?} is not a Sentry project slug")));
    }
    let response = connection
        .api()
        .get("/projects/{organization}/{project}/")
        .url_parameters([("organization", organization), ("project", project)])
        .await?;
    let found: Value = expect_success(response, Provider::Sentry, "show the project")?.json()?;
    let id = text(&found["id"]);
    if !is_id(&id) {
        return Err(laravel::Error::msg("Sentry answered without the project's ID"));
    }

    let response = connection
        .api()
        .get("/organizations/{organization}/issues/")
        .url_parameters([("organization", organization)])
        .query([
            ("project", id.as_str()),
            ("query", "is:resolved"),
            ("statsPeriod", PERIOD),
            ("sort", "date"),
            ("limit", PAGE),
        ])
        .await?;
    let issues: Value = expect_success(response, Provider::Sentry, "list the resolved issues")?.json()?;
    let issues = issues
        .as_array()
        .ok_or_else(|| laravel::Error::msg("Sentry answered the issue list with something else"))?;
    Ok(issues
        .iter()
        .filter(|issue| issue["status"] == "resolved" && is_id(&text(&issue["id"])))
        .map(|issue| ResolvedError {
            id: text(&issue["id"]),
            reference: text(&issue["shortId"]),
            url: text(&issue["permalink"]),
            title: text(&issue["title"]),
            issue: issue.clone(),
        })
        .collect())
}

/// The slug and the name of each organization the person who signed in is in. Sentry's page
/// doesn't ask them for which one it is, and lists those in all of its regions here.
pub async fn organizations(connection: &Connection) -> Result<Vec<(String, String)>, Refusal> {
    let listed = connection.listed("/organizations/").await?;
    let organizations = listed.as_array().ok_or(Refusal::Unanswered)?.iter();
    Ok(organizations
        .map(|organization| (text(&organization["slug"]), text(&organization["name"])))
        .filter(|(slug, _)| is_slug(slug))
        .collect())
}

/// Pages of a hundred projects each that are read at most.
const PROJECT_PAGES: usize = 10;

/// The organization's projects, by name.
pub async fn projects(connection: &Connection) -> Result<Vec<Place>, Refusal> {
    let organization = connection.organization.as_deref().ok_or(Refusal::NotAllowed)?;
    let mut found = Vec::new();
    let mut cursor = String::new();
    for _ in 0..PROJECT_PAGES {
        let mut query = vec![("per_page", "100"), ("collapse", "latestDeploys")];
        if !cursor.is_empty() {
            query.push(("cursor", &cursor));
        }
        let asked = connection
            .api()
            .get("/organizations/{organization}/projects/")
            .url_parameters([("organization", organization)])
            .query(query);
        let response = allowed(asked.await)?;
        let next = response.header("link").and_then(next_page);
        let listed: Value = response.json().map_err(|_| Refusal::Unanswered)?;
        let projects = listed.as_array().ok_or(Refusal::Unanswered)?.iter();
        found.extend(projects.filter_map(|project| {
            let slug = text(&project["slug"]);
            is_slug(&slug).then(|| Place::called(slug, &text(&project["name"])))
        }));
        match next {
            Some(next) => cursor = next,
            None => break,
        }
    }
    found.sort_by_key(|place| place.name.to_lowercase());
    Ok(found)
}

/// Where the next page starts, if there is one. The address beside it isn't read: only the
/// service that was connected is asked, with its token.
fn next_page(link: &str) -> Option<String> {
    let next = link
        .split(',')
        .find(|page| page.contains("rel=\"next\"") && page.contains("results=\"true\""))?;
    let cursor = next.split("cursor=\"").nth(1)?.split('"').next()?;
    Some(cursor.to_string()).filter(|cursor| !cursor.is_empty())
}

/// What a proposal may read of `error`: its issue and its latest event's stack.
pub async fn signal(connection: &Connection, error: &ResolvedError) -> laravel::Result<ProductionError> {
    let organization = organization(connection)?;
    let response = connection
        .api()
        .get("/organizations/{organization}/issues/{issue}/events/latest/")
        .url_parameters([("organization", organization), ("issue", error.id.as_str())])
        .await?;
    let event: Value = expect_success(response, Provider::Sentry, "show the issue's latest event")?.json()?;
    // Sentry lists chained exceptions with the one that was raised last at the end.
    let exception = event["entries"]
        .as_array()
        .and_then(|entries| entries.iter().find(|entry| entry["type"] == "exception"))
        .and_then(|entry| entry["data"]["values"].as_array())
        .and_then(|values| values.last())
        .cloned()
        .unwrap_or(Value::Null);
    let frames = exception["stacktrace"]["frames"]
        .as_array()
        .map(|frames| {
            frames
                .iter()
                .map(|frame| Frame {
                    file: text(&frame["filename"]),
                    function: text(&frame["function"]),
                    line: frame["lineNo"].as_u64().and_then(|line| u32::try_from(line).ok()),
                    in_app: frame["inApp"].as_bool().unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default();

    let issue = &error.issue;
    let or = |first: String, second: &Value| if first.is_empty() { text(second) } else { first };
    Ok(ProductionError {
        source: Provider::Sentry.label().to_string(),
        reference: error.reference.clone(),
        error: or(text(&issue["metadata"]["type"]), &exception["type"]),
        message: or(text(&issue["metadata"]["value"]), &exception["value"]),
        culprit: text(&issue["culprit"]),
        events: issue["count"]
            .as_u64()
            .or_else(|| issue["count"].as_str().and_then(|count| count.parse().ok()))
            .unwrap_or(0),
        first_seen: text(&issue["firstSeen"]),
        last_seen: text(&issue["lastSeen"]),
        frames,
    })
}

/// When Sentry last saw the error `issue`.
pub async fn last_seen(connection: &Connection, issue: &str) -> laravel::Result<Timestamp> {
    let organization = organization(connection)?;
    if !is_id(issue) {
        return Err(laravel::Error::msg(format!("{issue:?} is not a Sentry issue ID")));
    }
    let response = connection
        .api()
        .get("/organizations/{organization}/issues/{issue}/")
        .url_parameters([("organization", organization), ("issue", issue)])
        .await?;
    let found: Value = expect_success(response, Provider::Sentry, "show the issue")?.json()?;
    found["lastSeen"]
        .as_str()
        .and_then(|at| at.parse().ok())
        .ok_or_else(|| laravel::Error::msg(format!("Sentry answered issue {issue} without when it was last seen")))
}

/// A Sentry slug: lowercase letters, digits, `-` and `_`, not starting with `-`.
pub fn is_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 100
        && !slug.starts_with('-')
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
}

fn organization(connection: &Connection) -> laravel::Result<&str> {
    connection
        .organization
        .as_deref()
        .filter(|organization| is_slug(organization))
        .ok_or_else(|| laravel::Error::msg("the Sentry integration names no organization"))
}

fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 32 && id.chars().all(|c| c.is_ascii_digit())
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}
