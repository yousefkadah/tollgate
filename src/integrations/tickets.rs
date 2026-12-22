//! Importing a ticket to start a run from, and posting the run's link back to it.

use serde_json::{Value, json};
use tollgate_core::hash::FieldHasher;
use tollgate_core::ticket;

use super::{Connection, TicketSource, expect_success};
use crate::models::Provider;

/// A ticket as the tracker returned it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub provider: Provider,
    pub reference: String,
    pub url: String,
    pub title: String,
    pub body: String,
    pub author: Option<String>,
    pub internal_id: Option<String>,
}

impl Ticket {
    /// What the agent reads: title and body with every hidden part removed.
    pub fn agent_text(&self) -> String {
        ticket::inspect(&self.combined()).visible.trim().to_string()
    }

    /// The record kept with the run, including what was hidden.
    pub fn source(&self) -> TicketSource {
        let inspected = ticket::inspect(&self.combined());
        TicketSource {
            provider: self.provider,
            reference: self.reference.clone(),
            url: self.url.clone(),
            title: self.title.clone(),
            author: self.author.clone(),
            hidden: inspected.hidden.iter().map(|hidden| hidden.describe()).collect(),
            acceptance_criteria: ticket::acceptance_criteria(&inspected.visible),
            digest: self.digest(),
            internal_id: self.internal_id.clone(),
        }
    }

    pub fn digest(&self) -> String {
        let mut hasher = FieldHasher::new("tollgate.ticket.v1");
        hasher
            .text(self.provider.label())
            .text(&self.reference)
            .text(&self.title)
            .text(&self.body);
        hasher.finish().to_hex()
    }

    fn combined(&self) -> String {
        format!("{}\n\n{}", self.title, self.body)
    }
}

/// Fetches a ticket: `owner/repo#12` on GitHub, `group/project#12` on GitLab, `ABC-12`
/// on Jira or Linear.
pub async fn fetch(connection: &Connection, reference: &str) -> laravel::Result<Ticket> {
    let reference = reference.trim();
    match connection.provider {
        Provider::Github => {
            let (repo, number) = issue_reference(reference)?;
            let (owner, name) = repo.split_once('/').ok_or_else(|| invalid_reference(reference))?;
            let response = connection
                .api()
                .get("/repos/{owner}/{repo}/issues/{number}")
                .url_parameters([("owner", owner), ("repo", name), ("number", &number.to_string())])
                .await?;
            let issue: Value = expect_success(response, connection.provider, "show the issue")?.json()?;
            if issue.get("pull_request").is_some() {
                return Err(laravel::abort_with(422, "That is a pull request, not an issue."));
            }
            Ok(Ticket {
                provider: connection.provider,
                reference: reference.to_string(),
                url: text(&issue["html_url"]),
                title: text(&issue["title"]),
                body: text(&issue["body"]),
                author: issue["user"]["login"].as_str().map(String::from),
                internal_id: None,
            })
        }
        Provider::Gitlab => {
            let (project, number) = issue_reference(reference)?;
            let response = connection
                .api()
                .get("/projects/{project}/issues/{iid}")
                .url_parameters([("project", project), ("iid", &number.to_string())])
                .await?;
            let issue: Value = expect_success(response, connection.provider, "show the issue")?.json()?;
            Ok(Ticket {
                provider: connection.provider,
                reference: reference.to_string(),
                url: text(&issue["web_url"]),
                title: text(&issue["title"]),
                body: text(&issue["description"]),
                author: issue["author"]["username"].as_str().map(String::from),
                internal_id: None,
            })
        }
        Provider::Jira => {
            let key = key_reference(reference)?;
            let response = connection
                .api()
                .get("/issue/{key}")
                .url_parameters([("key", key.as_str())])
                .query([("fields", "summary,description,reporter")])
                .await?;
            let issue: Value = expect_success(response, connection.provider, "show the issue")?.json()?;
            Ok(Ticket {
                provider: connection.provider,
                reference: key.clone(),
                url: format!("{}/browse/{key}", connection.web_url),
                title: text(&issue["fields"]["summary"]),
                body: text(&issue["fields"]["description"]),
                author: issue["fields"]["reporter"]["displayName"].as_str().map(String::from),
                internal_id: None,
            })
        }
        Provider::Linear => {
            let key = key_reference(reference)?;
            let response = connection
                .api()
                .post("")
                .json(json!({
                    "query": "query Issue($id: String!) { issue(id: $id) { id identifier title description url creator { name } } }",
                    "variables": { "id": key },
                }))
                .await?;
            let body: Value = expect_success(response, connection.provider, "show the issue")?.json()?;
            let issue = &body["data"]["issue"];
            if issue.is_null() {
                return Err(laravel::abort_with(404, format!("Linear has no issue {key}.")));
            }
            Ok(Ticket {
                provider: connection.provider,
                reference: text(&issue["identifier"]),
                url: text(&issue["url"]),
                title: text(&issue["title"]),
                body: text(&issue["description"]),
                author: issue["creator"]["name"].as_str().map(String::from),
                internal_id: issue["id"].as_str().map(String::from),
            })
        }
        Provider::AzureDevops | Provider::Bitbucket | Provider::Sentry | Provider::Pagerduty | Provider::Datadog => {
            Err(not_a_tracker(connection.provider))
        }
    }
}

pub(super) fn not_a_tracker(provider: Provider) -> laravel::Error {
    laravel::abort_with(
        422,
        format!("Tollgate doesn't read tickets from {} yet.", provider.label()),
    )
}

/// Posts `message` as a comment on the ticket.
pub async fn comment(connection: &Connection, source: &TicketSource, message: &str) -> laravel::Result<()> {
    let response = match connection.provider {
        Provider::Github => {
            let (repo, number) = issue_reference(&source.reference)?;
            let (owner, name) = repo
                .split_once('/')
                .ok_or_else(|| invalid_reference(&source.reference))?;
            connection
                .api()
                .post("/repos/{owner}/{repo}/issues/{number}/comments")
                .url_parameters([("owner", owner), ("repo", name), ("number", &number.to_string())])
                .json(json!({ "body": message }))
                .await?
        }
        Provider::Gitlab => {
            let (project, number) = issue_reference(&source.reference)?;
            connection
                .api()
                .post("/projects/{project}/issues/{iid}/notes")
                .url_parameters([("project", project), ("iid", &number.to_string())])
                .json(json!({ "body": message }))
                .await?
        }
        Provider::Jira => {
            connection
                .api()
                .post("/issue/{key}/comment")
                .url_parameters([("key", source.reference.as_str())])
                .json(json!({ "body": message }))
                .await?
        }
        Provider::Linear => {
            let id = source
                .internal_id
                .as_deref()
                .ok_or_else(|| laravel::Error::msg("the Linear issue's ID was not recorded"))?;
            connection
                .api()
                .post("")
                .json(json!({
                    "query": "mutation Comment($input: CommentCreateInput!) { commentCreate(input: $input) { success } }",
                    "variables": { "input": { "issueId": id, "body": message } },
                }))
                .await?
        }
        Provider::AzureDevops | Provider::Bitbucket | Provider::Sentry | Provider::Pagerduty | Provider::Datadog => {
            return Err(not_a_tracker(connection.provider));
        }
    };
    expect_success(response, connection.provider, "add the comment")?;
    Ok(())
}

fn issue_reference(reference: &str) -> laravel::Result<(&str, u64)> {
    let (repo, number) = reference.rsplit_once('#').ok_or_else(|| invalid_reference(reference))?;
    let number: u64 = number.parse().map_err(|_| invalid_reference(reference))?;
    if !is_repository(repo) || number == 0 {
        return Err(invalid_reference(reference));
    }
    Ok((repo, number))
}

/// Whether `path` is a repository's path, such as `owner/repo`.
pub(super) fn is_repository(path: &str) -> bool {
    path.contains('/')
        && path.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
        })
}

/// Whether `key` is a Jira project's or a Linear team's, such as `ENG`.
pub(super) fn is_key(key: &str) -> bool {
    key.starts_with(|c: char| c.is_ascii_alphabetic()) && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn key_reference(reference: &str) -> laravel::Result<String> {
    let key = reference.to_ascii_uppercase();
    let valid = key.split_once('-').is_some_and(|(project, number)| {
        is_key(project) && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
    });
    if valid {
        Ok(key)
    } else {
        Err(invalid_reference(reference))
    }
}

fn invalid_reference(reference: &str) -> laravel::Error {
    laravel::abort_with(
        422,
        format!(
            "`{reference}` is not a ticket reference. Use owner/repo#12 for GitHub and GitLab, or ABC-12 for Jira and Linear."
        ),
    )
}

pub(super) fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_are_checked_before_any_request() {
        assert_eq!(issue_reference("acme/api#12").unwrap(), ("acme/api", 12));
        assert_eq!(
            issue_reference("group/sub/project#3").unwrap(),
            ("group/sub/project", 3)
        );
        for bad in ["acme#1", "acme/api#0", "acme/api", "../x/y#1", "acme/api#1x", "a//b#1"] {
            assert!(issue_reference(bad).is_err(), "{bad}");
        }
        assert_eq!(key_reference("eng-42").unwrap(), "ENG-42");
        for bad in ["42", "ENG-", "-1", "EN G-1", "ENG-1/../x"] {
            assert!(key_reference(bad).is_err(), "{bad}");
        }
    }
}
