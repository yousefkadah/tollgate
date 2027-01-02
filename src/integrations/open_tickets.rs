//! The open tickets a tracker has, for a person to pick one from. What changed last comes first.
//! It reads no ticket's text: pressing one does that.

use laravel::http::client::{self, Response};
use serde::Serialize;
use serde_json::{Value, json};
use tollgate_core::ticket;

use super::tickets::{is_repository, not_a_tracker};
use super::{Connection, jira, own_system};
use crate::models::Provider;

/// The most tickets a tracker is asked for at once.
const LISTED: usize = 100;

/// How many pages of a repository are read, for those that are full of pull requests.
const PAGES: usize = 3;

/// A ticket as a list shows it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct OpenTicket {
    /// Such as `acme/shop#12`, `ENG-12` or `desk-tickets#12`.
    pub reference: String,
    pub title: String,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub assignee: Option<String>,
    /// Whether anybody has it, if the tracker says so. It may give no name.
    pub taken: Option<bool>,
    pub project: Option<String>,
    pub due: Option<String>,
    /// When it was last changed, where the tracker doesn't put them in order itself.
    #[serde(skip)]
    pub(super) changed: Option<String>,
}

/// What is open `within` a repository of a code host, a list of an organization's own system, or
/// some projects of Jira or teams of Linear, where none means all of them. And whether there may
/// be more.
pub async fn open(connection: &Connection, within: &[String]) -> laravel::Result<(Vec<OpenTicket>, bool)> {
    let place = within.first().map(String::as_str).unwrap_or_default();
    let listed = match connection.provider {
        Provider::Github => from_github(connection, place).await,
        Provider::Gitlab => from_gitlab(connection, place).await,
        Provider::Jira => from_jira(connection, within).await,
        Provider::Linear => from_linear(connection, within).await,
        Provider::OwnSystem => own_system::open(connection, place).await,
        other => Err(not_a_tracker(other)),
    };
    // The page shows why there is no list, so it has to be said as more than an error of ours.
    listed.map_err(|error| match error.status().as_u16() {
        500 => laravel::abort_with(422, error.to_string()),
        _ => error,
    })
}

async fn from_github(connection: &Connection, place: &str) -> laravel::Result<(Vec<OpenTicket>, bool)> {
    let (owner, name) = repository(place)?;
    let mut open = Vec::new();
    for page in 1..=PAGES {
        let response = connection
            .api()
            .get("/repos/{owner}/{repo}/issues")
            .url_parameters([("owner", owner), ("repo", name)])
            .query([
                ("state", "open"),
                ("sort", "updated"),
                ("direction", "desc"),
                ("per_page", &LISTED.to_string()),
                ("page", &page.to_string()),
            ])
            .await;
        if response
            .as_ref()
            .is_ok_and(|response| response.status().as_u16() == 410)
        {
            return Err(laravel::abort_with(
                422,
                format!("Issues are switched off for {place} on GitHub."),
            ));
        }
        let issues = list_in(answered(response, connection.provider)?);
        // GitHub lists pull requests as issues.
        let only = issues.iter().filter(|issue| issue.get("pull_request").is_none());
        open.extend(only.filter_map(|issue| {
            Some(OpenTicket {
                taken: Some(!issue["assignee"].is_null()),
                ..named(
                    format!("{place}#{}", issue["number"].as_u64()?),
                    &issue["title"],
                    &issue["assignee"]["login"],
                )?
            })
        }));
        if issues.len() < LISTED {
            return Ok((open, false));
        }
        if open.len() >= LISTED {
            break;
        }
    }
    Ok((open, true))
}

async fn from_gitlab(connection: &Connection, place: &str) -> laravel::Result<(Vec<OpenTicket>, bool)> {
    repository(place)?;
    let response = connection
        .api()
        .get("/projects/{project}/issues")
        .url_parameters([("project", place)])
        .query([
            ("state", "opened"),
            ("order_by", "updated_at"),
            ("sort", "desc"),
            ("per_page", &LISTED.to_string()),
        ])
        .await;
    let issues = list_in(answered(response, connection.provider)?);
    let open = issues.iter().filter_map(|issue| {
        let who = &issue["assignees"][0]["name"];
        Some(OpenTicket {
            taken: Some(who.is_string()),
            due: shown(&issue["due_date"]),
            ..named(format!("{place}#{}", issue["iid"].as_u64()?), &issue["title"], who)?
        })
    });
    Ok((open.collect(), issues.len() >= LISTED))
}

async fn from_jira(connection: &Connection, keys: &[String]) -> laravel::Result<(Vec<OpenTicket>, bool)> {
    let keys: Vec<String> = keys.iter().map(|key| format!("\"{key}\"")).collect();
    let within = match keys.as_slice() {
        [] => String::new(),
        keys => format!("project in ({}) AND ", keys.join(", ")),
    };
    let jql = format!("{within}statusCategory != Done ORDER BY updated DESC");
    let issues = jira::open(connection, &jql, LISTED).await?;
    let open = issues.iter().filter_map(|issue| {
        let (fields, key) = (&issue["fields"], issue["key"].as_str()?);
        let who = &fields["assignee"];
        Some(OpenTicket {
            status: shown(&fields["status"]["name"]),
            priority: shown(&fields["priority"]["name"]),
            // What the server leaves out isn't said to be nobody's.
            taken: fields.get("assignee").map(|who| !who.is_null()),
            project: shown(&fields["project"]["name"]),
            due: shown(&fields["duedate"]),
            ..named(key.to_string(), &fields["summary"], &who["displayName"])?
        })
    });
    Ok((open.collect(), issues.len() >= LISTED))
}

async fn from_linear(connection: &Connection, keys: &[String]) -> laravel::Result<(Vec<OpenTicket>, bool)> {
    let mut filter = json!({ "state": { "type": { "nin": ["completed", "canceled", "duplicate"] } } });
    if !keys.is_empty() {
        filter["team"] = json!({ "key": { "in": keys } });
    }
    let response = connection
        .api()
        .post("")
        .json(json!({
            "query": "query Open($filter: IssueFilter!, $first: Int!) { issues(filter: $filter, first: $first, orderBy: updatedAt) { pageInfo { hasNextPage } nodes { identifier title priorityLabel dueDate state { name } assignee { name } team { name } } } }",
            "variables": { "first": LISTED, "filter": filter },
        }))
        .await;
    let body = answered(response, connection.provider)?;
    let issues = &body["data"]["issues"];
    // GraphQL answers a query it refuses with 200.
    let Some(nodes) = issues["nodes"].as_array() else {
        return Err(laravel::abort_with(422, "Linear refused to list the tickets."));
    };
    let open = nodes.iter().filter_map(|issue| {
        Some(OpenTicket {
            status: shown(&issue["state"]["name"]),
            priority: shown(&issue["priorityLabel"]).filter(|priority| priority != "No priority"),
            taken: Some(!issue["assignee"].is_null()),
            project: shown(&issue["team"]["name"]),
            due: shown(&issue["dueDate"]),
            ..named(
                issue["identifier"].as_str()?.to_string(),
                &issue["title"],
                &issue["assignee"]["name"],
            )?
        })
    });
    Ok((open.collect(), issues["pageInfo"]["hasNextPage"] == true))
}

/// A ticket of which nothing is known but what every tracker says.
fn named(reference: String, title: &Value, assignee: &Value) -> Option<OpenTicket> {
    Some(OpenTicket {
        reference,
        title: ticket::headline(title.as_str()?, 200)?,
        status: None,
        priority: None,
        assignee: shown(assignee),
        taken: None,
        project: None,
        due: None,
        changed: None,
    })
}

/// A word or two as a list shows them.
fn shown(value: &Value) -> Option<String> {
    ticket::headline(value.as_str()?, 100)
}

fn list_in(said: Value) -> Vec<Value> {
    match said {
        Value::Array(listed) => listed,
        _ => Vec::new(),
    }
}

fn repository(place: &str) -> laravel::Result<(&str, &str)> {
    place
        .split_once('/')
        .filter(|_| is_repository(place))
        .ok_or_else(|| laravel::abort_with(422, format!("`{place}` isn't a repository.")))
}

/// What a tracker answered, or why it didn't, for people to read.
fn answered(answer: Result<Response, client::Error>, provider: Provider) -> laravel::Result<Value> {
    let name = provider.label();
    let response =
        answer.map_err(|_| laravel::abort_with(503, format!("{name} didn't answer. Try again in a moment.")))?;
    let why = match response.status().as_u16() {
        _ if response.successful() => return Ok(response.json()?),
        401 | 403 => format!("{name} doesn't let Tollgate list the tickets there."),
        status => format!("{name} refused to list the tickets: HTTP {status}."),
    };
    Err(laravel::abort_with(422, why))
}
