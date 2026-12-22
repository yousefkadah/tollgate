//! Listing the open tickets that carry a label, with who wrote each one. Tollgate starts
//! some of them by itself, so nobody reads them first: what a tracker says about the author
//! is kept beside the text, and the trust core decides.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use tollgate_core::automatic::{Author, Ticket as Seen};

use super::tickets::{Ticket, is_key, is_repository, not_a_tracker, text};
use super::{Connection, expect_success};
use crate::models::Provider;

/// The most tickets one check reads, oldest first.
pub const LISTED: usize = 100;

/// The role from which someone manages a GitLab project's issues: planner, and every role
/// above it.
const GITLAB_PLANNER: u64 = 15;

/// A ticket from a tracker's list, with what decides whether it may start by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MarkedIssue {
    pub ticket: Ticket,
    pub labels: Vec<String>,
    pub open: bool,
    pub author: Author,
}

impl MarkedIssue {
    /// The ticket as the trust core judges it.
    pub fn seen(&self) -> Seen<'_> {
        Seen {
            labels: &self.labels,
            open: self.open,
            author: self.author,
            hidden: !self.ticket.source().hidden.is_empty(),
            empty: self.ticket.agent_text().is_empty(),
        }
    }
}

/// Whether tickets can be listed from `provider`.
pub fn lists(provider: Provider) -> bool {
    provider.takes_comments()
}

/// Whether `place` names somewhere `provider` keeps tickets: `owner/repo` on GitHub and
/// GitLab, a project's or team's key on Jira and Linear.
pub fn is_place(provider: Provider, place: &str) -> bool {
    match provider {
        Provider::Github => is_repository(place) && place.matches('/').count() == 1,
        Provider::Gitlab => is_repository(place),
        Provider::Jira | Provider::Linear => is_key(place),
        _ => false,
    }
}

/// The open tickets in `place` that carry every one of `labels`, oldest first.
pub async fn list(connection: &Connection, place: &str, labels: &[&str]) -> laravel::Result<Vec<MarkedIssue>> {
    if !is_place(connection.provider, place) {
        return Err(laravel::abort_with(
            422,
            format!("{place:?} is not where {} keeps tickets.", connection.provider.label()),
        ));
    }
    match connection.provider {
        Provider::Github => from_github(connection, place, labels).await,
        Provider::Gitlab => from_gitlab(connection, place, labels).await,
        Provider::Jira => from_jira(connection, place, labels).await,
        Provider::Linear => from_linear(connection, place, labels).await,
        other => Err(not_a_tracker(other)),
    }
}

async fn from_github(connection: &Connection, place: &str, labels: &[&str]) -> laravel::Result<Vec<MarkedIssue>> {
    let (owner, name) = place.split_once('/').unwrap_or_default();
    let response = connection
        .api()
        .get("/repos/{owner}/{repo}/issues")
        .url_parameters([("owner", owner), ("repo", name)])
        .query([
            ("state", "open"),
            ("labels", &labels.join(",")),
            ("sort", "created"),
            ("direction", "asc"),
            ("per_page", &LISTED.to_string()),
        ])
        .await?;
    let issues: Vec<Value> = expect_success(response, connection.provider, "list the issues")?.json()?;
    Ok(issues
        .iter()
        // GitHub lists pull requests as issues.
        .filter(|issue| issue.get("pull_request").is_none())
        .map(|issue| MarkedIssue {
            ticket: Ticket {
                provider: connection.provider,
                reference: format!("{place}#{}", issue["number"]),
                url: text(&issue["html_url"]),
                title: text(&issue["title"]),
                body: text(&issue["body"]),
                author: issue["user"]["login"].as_str().map(String::from),
                internal_id: None,
            },
            labels: names(&issue["labels"]),
            open: issue["state"] == "open",
            // A bot can copy anyone's text into an issue, so what it writes is from outside.
            author: match (issue["user"]["type"].as_str(), issue["author_association"].as_str()) {
                (Some("User"), Some("OWNER" | "MEMBER" | "COLLABORATOR")) => Author::Member,
                (Some(_), Some(_)) => Author::Outsider,
                _ => Author::Unknown,
            },
        })
        .collect())
}

async fn from_gitlab(connection: &Connection, place: &str, labels: &[&str]) -> laravel::Result<Vec<MarkedIssue>> {
    let response = connection
        .api()
        .get("/projects/{project}/issues")
        .url_parameters([("project", place)])
        .query([
            ("state", "opened"),
            ("labels", &labels.join(",")),
            ("order_by", "created_at"),
            ("sort", "asc"),
            ("per_page", &LISTED.to_string()),
        ])
        .await?;
    let issues: Vec<Value> = expect_success(response, connection.provider, "list the issues")?.json()?;
    let mut authors: BTreeMap<u64, Author> = BTreeMap::new();
    let mut marked = Vec::new();
    for issue in &issues {
        let username = issue["author"]["username"].as_str();
        let author = match issue["author"]["id"].as_u64() {
            None => Author::Unknown,
            Some(_) if username.is_some_and(is_gitlab_bot) => Author::Outsider,
            Some(id) => match authors.get(&id) {
                Some(author) => *author,
                None => {
                    let author = gitlab_member(connection, place, id).await?;
                    authors.insert(id, author);
                    author
                }
            },
        };
        marked.push(MarkedIssue {
            ticket: Ticket {
                provider: connection.provider,
                reference: format!("{place}#{}", issue["iid"]),
                url: text(&issue["web_url"]),
                title: text(&issue["title"]),
                body: text(&issue["description"]),
                author: username.map(String::from),
                internal_id: None,
            },
            labels: names(&issue["labels"]),
            open: issue["state"] == "opened",
            author,
        });
    }
    Ok(marked)
}

/// Whether the user belongs to the project with a role that manages its issues.
pub(super) async fn gitlab_member(connection: &Connection, project: &str, user: u64) -> laravel::Result<Author> {
    let response = connection
        .api()
        .get("/projects/{project}/members/all/{user}")
        .url_parameters([("project", project), ("user", &user.to_string())])
        .await?;
    if response.status().as_u16() == 404 {
        return Ok(Author::Outsider);
    }
    let member: Value = expect_success(response, connection.provider, "show the issue's author")?.json()?;
    Ok(match member["access_level"].as_u64() {
        Some(level) if level >= GITLAB_PLANNER => Author::Member,
        _ => Author::Outsider,
    })
}

/// The user behind a project's or group's access token, such as `project_12_bot_a1b2`.
pub(super) fn is_gitlab_bot(username: &str) -> bool {
    ["project_", "group_"].iter().any(|prefix| {
        username
            .strip_prefix(prefix)
            .and_then(|rest| rest.split_once("_bot"))
            .is_some_and(|(id, _)| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
    })
}

async fn from_jira(connection: &Connection, place: &str, labels: &[&str]) -> laravel::Result<Vec<MarkedIssue>> {
    // Labels hold no quotes or backslashes, which the trust core checked, and a key only
    // letters, digits and underscores.
    let mut wanted = vec![format!("project = \"{}\"", place.to_ascii_uppercase())];
    wanted.extend(labels.iter().map(|label| format!("labels = \"{label}\"")));
    wanted.push("statusCategory != Done".to_string());
    let jql = format!("{} ORDER BY created ASC", wanted.join(" AND "));
    // Jira Cloud, which signs in with an email address, has replaced the older search.
    let path = if connection.email.is_some() {
        "/search/jql"
    } else {
        "/search"
    };
    let response = connection
        .api()
        .get(path)
        .query([
            ("jql", jql.as_str()),
            ("fields", "summary,description,reporter,labels,status"),
            ("maxResults", &LISTED.to_string()),
        ])
        .await?;
    let found: Value = expect_success(response, connection.provider, "search the issues")?.json()?;
    Ok(items(&found["issues"])
        .map(|issue| {
            let fields = &issue["fields"];
            let key = text(&issue["key"]);
            MarkedIssue {
                ticket: Ticket {
                    provider: connection.provider,
                    url: format!("{}/browse/{key}", connection.web_url),
                    reference: key,
                    title: text(&fields["summary"]),
                    body: text(&fields["description"]),
                    author: fields["reporter"]["displayName"].as_str().map(String::from),
                    internal_id: None,
                },
                labels: names(&fields["labels"]),
                open: fields["status"]["statusCategory"]["key"]
                    .as_str()
                    .is_some_and(|key| key != "done"),
                // A customer of a service desk reports issues without belonging to the
                // company. A self-hosted Jira doesn't say who is one.
                author: match fields["reporter"]["accountType"].as_str() {
                    Some("atlassian") => Author::Member,
                    Some("customer" | "app") => Author::Outsider,
                    _ => Author::Unknown,
                },
            }
        })
        .collect())
}

async fn from_linear(connection: &Connection, place: &str, labels: &[&str]) -> laravel::Result<Vec<MarkedIssue>> {
    let carries: Vec<Value> = labels
        .iter()
        .map(|label| json!({ "labels": { "name": { "eqIgnoreCase": label } } }))
        .collect();
    let response = connection
        .api()
        .post("")
        .json(json!({
            "query": "query Marked($filter: IssueFilter!, $first: Int!) { issues(filter: $filter, first: $first) { nodes { id identifier title description url createdAt creator { name app guest } labels { nodes { name } } state { type } } } }",
            "variables": {
                "first": LISTED,
                "filter": {
                    "team": { "key": { "eq": place.to_ascii_uppercase() } },
                    "state": { "type": { "nin": ["completed", "canceled", "duplicate"] } },
                    "and": carries,
                },
            },
        }))
        .await?;
    let body: Value = expect_success(response, connection.provider, "list the issues")?.json()?;
    // GraphQL answers a query it refuses with 200.
    let Some(nodes) = body["data"]["issues"]["nodes"].as_array() else {
        return Err(laravel::Error::msg("Linear refused to list the issues."));
    };
    let mut nodes: Vec<&Value> = nodes.iter().collect();
    nodes.sort_by_key(|issue| text(&issue["createdAt"]));
    Ok(nodes
        .into_iter()
        .map(|issue| MarkedIssue {
            ticket: Ticket {
                provider: connection.provider,
                reference: text(&issue["identifier"]),
                url: text(&issue["url"]),
                title: text(&issue["title"]),
                body: text(&issue["description"]),
                author: issue["creator"]["name"].as_str().map(String::from),
                internal_id: issue["id"].as_str().map(String::from),
            },
            labels: names(&issue["labels"]["nodes"]),
            open: !matches!(
                issue["state"]["type"].as_str(),
                None | Some("completed" | "canceled" | "duplicate")
            ),
            // An issue an integration made, from Slack or a customer, has no creator.
            author: match (issue["creator"]["app"].as_bool(), issue["creator"]["guest"].as_bool()) {
                (Some(false), Some(false)) => Author::Member,
                _ if issue["creator"].is_null() => Author::Unknown,
                _ => Author::Outsider,
            },
        })
        .collect())
}

/// The names in a list of labels, given as text or as objects with a name.
fn names(labels: &Value) -> Vec<String> {
    items(labels)
        .filter_map(|label| label.as_str().or_else(|| label["name"].as_str()))
        .map(String::from)
        .collect()
}

fn items(list: &Value) -> impl Iterator<Item = &Value> {
    list.as_array().into_iter().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_checked_before_any_request() {
        for (provider, good) in [
            (Provider::Github, "acme/api"),
            (Provider::Gitlab, "group/sub/project"),
            (Provider::Jira, "ENG"),
            (Provider::Linear, "eng"),
        ] {
            assert!(is_place(provider, good), "{good}");
        }
        for (provider, bad) in [
            (Provider::Github, "acme"),
            (Provider::Github, "acme/api/x"),
            (Provider::Github, "../x"),
            (Provider::Gitlab, "a//b"),
            (Provider::Jira, "ENG\" OR project = \"HR"),
            (Provider::Jira, "ENG-1"),
            (Provider::Linear, ""),
            (Provider::Sentry, "acme/api"),
        ] {
            assert!(!is_place(provider, bad), "{bad}");
        }
    }

    #[test]
    fn users_behind_gitlab_access_tokens_are_bots() {
        assert!(is_gitlab_bot("project_12_bot_a1b2"));
        assert!(is_gitlab_bot("group_7_bot"));
        for person in ["ada", "project_lead", "project_x_bot", "robot"] {
            assert!(!is_gitlab_bot(person), "{person}");
        }
    }
}
