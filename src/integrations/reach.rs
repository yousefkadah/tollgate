//! Whether a connection works, asked of the service itself: whose it is and what it
//! reaches. Each service is asked for something Tollgate reads anyway, so a token with
//! just the permissions it needs passes.

use laravel::http::client::Response;
use serde_json::{Value, json};

use super::code_host::browse;
use super::mcp::Refusal;
use super::{Connection, jira, own_system};
use crate::models::Provider;

/// What a connection that works reaches, in the words the page shows.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Reach {
    /// Whose token it is, or which organization it is for.
    pub who: Option<String>,
    /// Such as `12 repositories`, if it may be asked.
    pub what: Option<String>,
    /// The lists of tasks in a system of the organization's own, and how to read them.
    pub lists: Vec<own_system::List>,
}

/// The field of the form a problem is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum About {
    Token,
    Address,
    Organization,
}

/// Why a connection doesn't work, for whoever is setting it up. Never what the service
/// answered: that can echo what it was sent.
#[derive(Debug)]
pub struct Problem {
    pub about: About,
    pub says: String,
    /// Whether the service said no. One that is down says nothing about the token.
    pub refused: bool,
}

impl Problem {
    pub fn refused(about: About, says: String) -> Problem {
        Problem {
            about,
            says,
            refused: true,
        }
    }

    pub fn unanswered(provider: Provider) -> Problem {
        let address = match provider {
            Provider::Gitlab
            | Provider::AzureDevops
            | Provider::Jira
            | Provider::OwnSystem
            | Provider::Sentry
            | Provider::Datadog => "Check the address, or try again in a moment.",
            _ => "Try again in a moment.",
        };
        Problem {
            about: About::Address,
            says: format!("{} didn't answer. {address}", provider.label()),
            refused: false,
        }
    }
}

/// Asks the service `settings` and a pasted `secret` are for.
pub async fn ask_with(provider: Provider, settings: &Value, secret: &str) -> Result<Reach, Problem> {
    match Connection::with(provider, settings, Some(secret.to_string())).await {
        Ok(connection) => ask(&connection).await,
        // Only an app signs in before its first call.
        Err(error) => {
            tracing::info!(%error, "a GitHub App could not sign in");
            Err(Problem::refused(
                About::Token,
                "GitHub didn't let the app sign in. Check its ID, its installation's ID and its private key."
                    .to_string(),
            ))
        }
    }
}

/// Asks the service whether `connection` works.
pub async fn ask(connection: &Connection) -> Result<Reach, Problem> {
    match connection.provider {
        Provider::Github | Provider::Gitlab | Provider::AzureDevops | Provider::Bitbucket => {
            code_host(connection).await
        }
        Provider::Jira if connection.signed_in => jira_site(connection).await,
        Provider::Jira => jira(connection).await,
        Provider::Linear => linear(connection).await,
        Provider::OwnSystem => own(connection).await,
        Provider::Sentry => sentry(connection).await,
        Provider::Pagerduty => pagerduty(connection).await,
        Provider::Datadog => datadog(connection).await,
    }
}

async fn code_host(connection: &Connection) -> Result<Reach, Problem> {
    let provider = connection.provider;
    let mut who = match provider {
        Provider::AzureDevops => Some(azure_organization(&connection.web_url).to_string()),
        Provider::Bitbucket => connection.organization.clone(),
        Provider::Github if connection.as_app => None,
        _ => {
            let user = get(connection, "/user", &[]).await?;
            let name = text(&user["login"]).or_else(|| text(&user["username"]));
            Some(name.ok_or_else(|| not_it(provider))?)
        }
    };
    let response = browse::list(connection)
        .await
        .map_err(|_| Problem::unanswered(provider))?;
    let missing = match provider {
        Provider::Bitbucket => About::Organization,
        _ => About::Address,
    };
    let listed = read(provider, response, missing)?;
    let repositories = browse::usable(connection, &listed);
    if connection.as_app {
        // An app is installed on one account.
        who = repositories
            .first()
            .and_then(|repository| Some(repository.name.split_once('/')?.0.to_string()));
    }
    let count = repositories.len() as u64;
    Ok(Reach {
        who,
        what: Some(counted(
            count,
            browse::more(connection, &listed),
            "repository",
            "repositories",
        )),
        ..Reach::default()
    })
}

/// `contoso` in `https://dev.azure.com/contoso` and in `https://contoso.visualstudio.com`.
fn azure_organization(address: &str) -> &str {
    let host = address.trim_start_matches("https://");
    match host.split_once('/') {
        Some((_, organization)) => organization,
        None => host.split('.').next().unwrap_or(host),
    }
}

async fn jira(connection: &Connection) -> Result<Reach, Problem> {
    let person = get(connection, "/myself", &[]).await?;
    let who = text(&person["displayName"]).ok_or_else(|| not_it(connection.provider))?;
    let projects = get(connection, "/project", &[]).await?;
    Ok(Reach {
        who: Some(who),
        what: projects
            .as_array()
            .map(|projects| counted(projects.len() as u64, false, "project", "projects")),
        ..Reach::default()
    })
}

/// Jira as someone reaches it who signed in: one site, whose address says all there is to say.
async fn jira_site(connection: &Connection) -> Result<Reach, Problem> {
    match jira::works(connection).await {
        Ok(true) => Ok(Reach::default()),
        Err(Refusal::Unanswered) => Err(Problem::unanswered(connection.provider)),
        Err(Refusal::NotAllowed | Refusal::Refused(Some(403))) => Err(not_accepted(connection.provider)),
        // It takes the sign-in, and not what Tollgate asks. Atlassian may have changed it.
        Ok(false) | Err(Refusal::Refused(_)) => Err(Problem::refused(
            About::Address,
            "Tollgate can't read what Jira answers. Connect it again, or use a token under Another way.".to_string(),
        )),
    }
}

async fn linear(connection: &Connection) -> Result<Reach, Problem> {
    let query =
        "query { viewer { name } organization { name } teams(first: 100) { nodes { key } pageInfo { hasNextPage } } }";
    let response = connection.api().post("").json(json!({ "query": query })).await;
    let response = response.map_err(|_| Problem::unanswered(connection.provider))?;
    // Linear answers a key it can't read with 400.
    if response.status().as_u16() == 400 {
        return Err(not_accepted(connection.provider));
    }
    let answer = read(connection.provider, response, About::Address)?;
    let data = &answer["data"];
    let (Some(person), Some(organization)) = (text(&data["viewer"]["name"]), text(&data["organization"]["name"]))
    else {
        return Err(not_accepted(connection.provider));
    };
    let teams = data["teams"]["nodes"].as_array().map_or(0, Vec::len) as u64;
    let more = data["teams"]["pageInfo"]["hasNextPage"] == true;
    Ok(Reach {
        who: Some(format!("{person} · {organization}")),
        what: Some(counted(teams, more, "team", "teams")),
        ..Reach::default()
    })
}

/// A system of the organization's own, which has to offer something Tollgate can read.
async fn own(connection: &Connection) -> Result<Reach, Problem> {
    let lists = own_system::lists(connection).await.map_err(|refusal| match refusal {
        Refusal::Unanswered => Problem::unanswered(connection.provider),
        Refusal::NotAllowed => not_accepted(connection.provider),
        // The access is good, so it isn't about the token.
        Refusal::Refused(Some(403)) => Problem::refused(
            About::Address,
            format!(
                "{} keeps its tasks from Tollgate. Its API may be switched off there, or whoever allowed Tollgate may \
                 not see the tasks.",
                connection.provider.label()
            ),
        ),
        Refusal::Refused(_) => Problem::refused(
            About::Address,
            "What answers at that address is neither a server for AI tools nor the description of an API. Check it \
             with whoever runs the system."
                .to_string(),
        ),
    })?;
    if lists.is_empty() {
        return Err(Problem::refused(
            About::Address,
            own_system::no_tasks(&connection.provider.label()),
        ));
    }
    Ok(Reach {
        who: None,
        what: Some(own_system::named(&lists)),
        lists,
    })
}

async fn sentry(connection: &Connection) -> Result<Reach, Problem> {
    let organization = connection.organization.as_deref().unwrap_or_default();
    // Reading errors is all Tollgate needs. The list of projects is only shown.
    let query = [("limit", "1")];
    get_in(
        connection,
        "/organizations/{organization}/issues/",
        organization,
        &query,
    )
    .await?;
    let query = [("per_page", "100")];
    let projects = get_in(
        connection,
        "/organizations/{organization}/projects/",
        organization,
        &query,
    )
    .await;
    Ok(Reach {
        who: Some(organization.to_string()),
        what: projects.ok().and_then(|projects| {
            let count = projects.as_array()?.len() as u64;
            Some(counted(count, count == 100, "project", "projects"))
        }),
        ..Reach::default()
    })
}

async fn pagerduty(connection: &Connection) -> Result<Reach, Problem> {
    let listed = get(connection, "/services", &[("limit", "100")]).await?;
    let services = listed["services"]
        .as_array()
        .ok_or_else(|| not_it(connection.provider))?;
    let account = services
        .first()
        .and_then(|service| service["html_url"].as_str())
        .and_then(|url| url.strip_prefix("https://")?.split('.').next());
    if connection.signed_in {
        // PagerDuty leaves out a permission it doesn't give without a word.
        get(connection, "/incidents", &[("limit", "1")]).await?;
    }
    Ok(Reach {
        who: account.map(String::from),
        what: Some(counted(
            services.len() as u64,
            listed["more"] == true,
            "service",
            "services",
        )),
        ..Reach::default()
    })
}

async fn datadog(connection: &Connection) -> Result<Reach, Problem> {
    let found = get(connection, "/api/v1/monitor/search", &[("per_page", "1")]).await?;
    let count = found["metadata"]["total_count"]
        .as_u64()
        .ok_or_else(|| not_it(connection.provider))?;
    Ok(Reach {
        who: None,
        what: Some(counted(count, false, "monitor", "monitors")),
        ..Reach::default()
    })
}

async fn get(connection: &Connection, path: &str, query: &[(&str, &str)]) -> Result<Value, Problem> {
    let response = connection.api().get(path).query(query).await;
    let response = response.map_err(|_| Problem::unanswered(connection.provider))?;
    read(connection.provider, response, About::Address)
}

/// The same, for a path with the organization's name in it, which may be what is wrong.
async fn get_in(
    connection: &Connection,
    path: &str,
    organization: &str,
    query: &[(&str, &str)],
) -> Result<Value, Problem> {
    let response = connection
        .api()
        .get(path)
        .url_parameters([("organization", organization)])
        .query(query)
        .await;
    let response = response.map_err(|_| Problem::unanswered(connection.provider))?;
    read(connection.provider, response, About::Organization)
}

fn read(provider: Provider, response: Response, missing: About) -> Result<Value, Problem> {
    match response.status().as_u16() {
        200 => response.json().map_err(|_| match provider {
            // Azure DevOps answers a token it doesn't know with its sign-in page.
            Provider::AzureDevops => not_accepted(provider),
            _ => not_it(provider),
        }),
        203 | 401 => Err(not_accepted(provider)),
        403 => Err(not_allowed(provider)),
        404 if missing == About::Organization => Err(Problem::refused(
            About::Organization,
            format!(
                "{} shows this token nothing by that name. Check the spelling, and that the token's owner is in it.",
                provider.label()
            ),
        )),
        404 => Err(not_it(provider)),
        _ => Err(Problem::unanswered(provider)),
    }
}

fn not_accepted(provider: Provider) -> Problem {
    let email = match provider {
        Provider::Jira => " Check the email address too.",
        _ => "",
    };
    Problem::refused(
        About::Token,
        format!(
            "{} doesn't accept this token. It may have expired, or been copied only in part.{email}",
            provider.label()
        ),
    )
}

fn not_allowed(provider: Provider) -> Problem {
    let needs = match provider {
        Provider::Github => "Let it read and write contents and pull requests.",
        Provider::Gitlab => "Give it the api scope.",
        Provider::AzureDevops => "Under Code, tick Read & write and Status.",
        Provider::Bitbucket => "Let it read and write repositories and pull requests.",
        Provider::Jira => "Its owner must be able to see the issues.",
        Provider::Linear => "Let the key read and write.",
        Provider::OwnSystem => "It has to show its owner's tasks.",
        Provider::Sentry => "Set Project and Issue & Event to Read.",
        Provider::Pagerduty => "Make a REST API key.",
        // Datadog says the same to keys it doesn't know.
        Provider::Datadog => {
            return Problem::refused(
                About::Token,
                "Datadog doesn't accept these keys. Check both, the site, and that the application key has \
                 monitors_read."
                    .to_string(),
            );
        }
    };
    Problem::refused(
        About::Token,
        format!(
            "{} doesn't let this token do what Tollgate needs. {needs}",
            provider.label()
        ),
    )
}

fn not_it(provider: Provider) -> Problem {
    Problem::refused(
        About::Address,
        format!(
            "What answers at that address isn't {}. Check the address.",
            provider.label()
        ),
    )
}

fn counted(count: u64, more: bool, one: &str, many: &str) -> String {
    let things = if count == 1 && !more { one } else { many };
    format!("{count}{} {things}", if more { "+" } else { "" })
}

fn text(value: &Value) -> Option<String> {
    value.as_str().filter(|text| !text.is_empty()).map(String::from)
}
