//! Code hosts, ticket systems and error trackers, reached with each organization's own
//! integration.
//!
//! Every call goes through [`Connection`], which holds the decrypted token only in memory
//! and never puts it in a URL, a log line or an error message.

pub mod accounts;
pub mod chatgpt;
pub mod code_host;
pub mod datadog;
pub mod exports;
pub mod github_app;
pub mod github_sign_in;
pub mod jira;
pub mod marked;
pub mod mcp;
pub mod microsoft;
pub mod open_api;
pub mod open_tickets;
pub mod own_system;
pub mod pagerduty;
pub mod provider;
pub mod reach;
pub mod repository;
pub mod secret_app;
pub mod sentry;
pub mod sign_in;
pub mod signals;
pub mod signed;
pub mod tickets;

use std::borrow::Cow;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client::{self, PendingRequest, Response};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::{CodeHost, Integration, Provider};
use mcp::Refusal;
use tollgate_core::ticket;

/// Whether `text`, which another service gives as someone's address, can be shown and kept.
fn is_address(text: &str) -> bool {
    let halves = text.split_once('@');
    text.len() <= 255
        && halves.is_some_and(|(name, domain)| !name.is_empty() && !domain.is_empty() && !domain.contains('@'))
        && !text.chars().any(|c| c.is_whitespace() || c.is_control())
        && !ticket::inspect(text).has_hidden()
}

/// Takes a redirect as the answer, for calls that carry a secret or the record: following
/// one would let whoever answers send them on to an address nobody here named.
pub(crate) fn no_redirects(transport: client::reqwest::ClientBuilder) -> client::reqwest::ClientBuilder {
    transport.redirect(client::reqwest::redirect::Policy::none())
}

/// The server `typed` names, in one spelling, if it is a plain `https://` address: a name,
/// perhaps a port, and nothing behind it.
pub(crate) fn server_address(typed: &str) -> Option<String> {
    let address = typed.trim().trim_end_matches('/').to_ascii_lowercase();
    let authority = address.strip_prefix("https://")?;
    let (host, port) = authority.split_once(':').unwrap_or((authority, "443"));
    let named = host
        .split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    (named && port.parse::<u16>().is_ok()).then_some(address)
}

/// How to reach one provider on behalf of one organization.
pub struct Connection {
    pub provider: Provider,
    /// Where people browse, such as `https://github.com` or a self-hosted server.
    pub web_url: String,
    /// The REST (or, for Linear, GraphQL) endpoint.
    pub api_url: String,
    token: Option<String>,
    email: Option<String>,
    /// The organization's slug on Sentry, or the workspace's on Bitbucket.
    pub organization: Option<String>,
    /// Whether it signs in as a GitHub App's installation, rather than with a token.
    pub as_app: bool,
    /// Whether a person allowed it at the service, rather than pasting a token.
    pub signed_in: bool,
    /// The lists of tasks it reads in a system of the organization's own.
    pub lists: Vec<own_system::List>,
}

impl Connection {
    /// The connection `integration` stores, with its sign-in renewed if it is about to end.
    pub async fn of(integration: &Integration) -> laravel::Result<Connection> {
        let provider = integration.provider;
        if sign_in::is_one(&integration.settings) {
            let access = sign_in::access(integration).await?;
            return Ok(Connection::allowed(provider, &integration.settings, access));
        }
        let secret = integration.token.as_ref().map(|token| token.to_string());
        Connection::with(provider, &integration.settings, secret).await
    }

    /// The connection of a person who allowed Tollgate at the service.
    pub fn allowed(provider: Provider, settings: &Value, access: String) -> Connection {
        Connection {
            signed_in: true,
            ..Connection::new(provider, settings, Some(access))
        }
    }

    /// The connection `settings` and a pasted `secret` make, whether they are stored yet or
    /// not.
    pub async fn with(provider: Provider, settings: &Value, secret: Option<String>) -> laravel::Result<Connection> {
        let mut connection = Connection::new(provider, settings, secret);
        // A GitHub App stores its private key as the secret and signs in for each use.
        let setting = |key: &str| settings[key].as_str().map(str::trim).filter(|v| !v.is_empty());
        if provider == Provider::Github
            && let (Some(app_id), Some(installation)) = (setting("app_id"), setting("installation_id"))
        {
            let key = connection
                .token
                .take()
                .ok_or_else(|| laravel::abort_with(422, "The GitHub App integration has no private key."))?;
            let token = github_app::installation_token(&connection.api_url, app_id, installation, &key).await?;
            connection.token = Some(token);
            connection.as_app = true;
        }
        Ok(connection)
    }

    pub fn new(provider: Provider, settings: &Value, token: Option<String>) -> Connection {
        let setting = |key: &str| {
            settings[key]
                .as_str()
                .map(|value| value.trim().trim_end_matches('/').to_string())
                .filter(|value| !value.is_empty())
        };
        let web_url = setting("url").unwrap_or_else(|| provider.default_url().to_string());
        let api_url = setting("api_url").unwrap_or_else(|| match provider {
            Provider::Github => github_app::api_of(&web_url),
            Provider::Gitlab => format!("{web_url}/api/v4"),
            Provider::Jira => format!("{web_url}/rest/api/2"),
            Provider::Linear => "https://api.linear.app/graphql".into(),
            // It says itself where the rest is.
            Provider::OwnSystem => web_url.clone(),
            // The organization's address, such as `https://dev.azure.com/contoso`.
            Provider::AzureDevops => web_url.clone(),
            // Bitbucket Cloud's; Bitbucket Data Center has another API.
            Provider::Bitbucket => "https://api.bitbucket.org/2.0".into(),
            Provider::Sentry => format!("{web_url}/api/0"),
            Provider::Pagerduty => web_url.clone(),
            Provider::Datadog => datadog::api_url(&web_url),
        });
        Connection {
            provider,
            web_url,
            api_url,
            token,
            email: setting("email"),
            organization: setting("organization"),
            as_app: false,
            signed_in: false,
            lists: serde_json::from_value(settings["lists"].clone()).unwrap_or_default(),
        }
    }

    /// The token itself, for what isn't asked through [`Self::api`].
    fn secret(&self) -> &str {
        self.token.as_deref().unwrap_or_default()
    }

    /// A request template for the provider's API, authenticated.
    pub fn api(&self) -> PendingRequest {
        self.api_in("7.1")
    }

    /// [`Self::api`], naming the version of Azure DevOps's API a call needs. Others ignore it.
    pub fn api_in(&self, version: &str) -> PendingRequest {
        let mut request = client::base_url(&self.api_url).accept_json().timeout(30.seconds());
        if self.provider == Provider::AzureDevops {
            // Every call names the API version Tollgate was written against.
            request = request.query([("api-version", version)]);
        }
        let Some(token) = &self.token else { return request };
        match self.provider {
            Provider::Github => request
                .token(token)
                .header("accept", "application/vnd.github+json")
                .header("x-github-api-version", "2022-11-28"),
            // An access token, or an API token, which Bitbucket also takes as a bearer token.
            Provider::Gitlab | Provider::Bitbucket | Provider::OwnSystem => request.token(token),
            // An internal integration's or a user's auth token, read-only.
            Provider::Sentry => request.token(token),
            Provider::Pagerduty => {
                let request = request.header("accept", "application/vnd.pagerduty+json;version=2");
                match self.signed_in {
                    true => request.token(token),
                    // A read-only REST API key.
                    false => request.header("authorization", format!("Token token={token}")),
                }
            }
            Provider::Datadog if self.signed_in => request.token(token),
            // An API key and an application key, stored together as `api:application`. Unlike
            // the usual header, theirs would go along to wherever an answer points.
            Provider::Datadog => {
                let request = request.configure_transport(no_redirects);
                match token.split_once(':') {
                    Some((api_key, application_key)) => request
                        .header("dd-api-key", api_key)
                        .header("dd-application-key", application_key),
                    None => request.header("dd-api-key", token.as_str()),
                }
            }
            Provider::Jira => match &self.email {
                Some(email) => request.basic_auth(email, token),
                None => request.token(token),
            },
            Provider::Linear | Provider::AzureDevops if self.signed_in => request.token(token),
            Provider::Linear => request.header("authorization", token.as_str()),
            // A personal access token, as Basic credentials with an empty user name.
            Provider::AzureDevops => request.basic_auth("", token),
        }
    }

    /// What the service lists at `path` for the person who just signed in.
    async fn listed(&self, path: &str) -> Result<Value, Refusal> {
        let response = allowed(self.api().get(path).await)?;
        response.json().map_err(|_| Refusal::Unanswered)
    }

    /// The `Authorization` header Git sends when fetching, if there is a token.
    pub fn git_authorization(&self) -> Option<String> {
        let token = self.token.as_ref()?;
        if self.provider == Provider::AzureDevops && self.signed_in {
            return Some(format!("Bearer {token}"));
        }
        let user = match self.provider {
            Provider::Github => "x-access-token",
            Provider::AzureDevops => "",
            Provider::Bitbucket => "x-token-auth",
            _ => "oauth2",
        };
        Some(format!("Basic {}", STANDARD.encode(format!("{user}:{token}"))))
    }
}

impl Provider {
    /// What the service is called in every Tollgate, for what has to stay the same.
    pub fn service(self) -> &'static str {
        match self {
            Provider::Github => "GitHub",
            Provider::Gitlab => "GitLab",
            Provider::Jira => "Jira",
            Provider::Linear => "Linear",
            Provider::OwnSystem => "Your system",
            Provider::AzureDevops => "Azure DevOps",
            Provider::Bitbucket => "Bitbucket",
            Provider::Sentry => "Sentry",
            Provider::Pagerduty => "PagerDuty",
            Provider::Datadog => "Datadog",
        }
    }

    /// What people call it here.
    pub fn label(self) -> Cow<'static, str> {
        match self {
            Provider::OwnSystem => own_system::known().map_or(self.service().into(), |known| known.name.into()),
            _ => self.service().into(),
        }
    }

    /// [`Self::label`] in the middle of a sentence.
    pub fn within(self) -> Cow<'static, str> {
        match self {
            Provider::OwnSystem if own_system::known().is_none() => "your system".into(),
            _ => self.label(),
        }
    }

    /// Whether repositories live there.
    pub fn is_code_host(self) -> bool {
        matches!(
            self,
            Provider::Github | Provider::Gitlab | Provider::AzureDevops | Provider::Bitbucket
        )
    }

    fn default_url(self) -> &'static str {
        match self {
            Provider::Github => github_app::GITHUB,
            Provider::Gitlab => "https://gitlab.com",
            Provider::Jira => "https://jira.invalid",
            Provider::Linear => "https://linear.app",
            Provider::OwnSystem => "https://system.invalid",
            Provider::AzureDevops => "https://dev.azure.com",
            Provider::Bitbucket => "https://bitbucket.org",
            Provider::Sentry => "https://sentry.io",
            Provider::Pagerduty => "https://api.pagerduty.com",
            Provider::Datadog => "https://app.datadoghq.com",
        }
    }

    /// Whether Tollgate posts a run's progress on tickets from this provider.
    pub fn takes_comments(self) -> bool {
        matches!(
            self,
            Provider::Github | Provider::Gitlab | Provider::Jira | Provider::Linear
        )
    }
}

impl CodeHost {
    /// The integration that serves this code host, if it is not a local repository.
    pub fn provider(self) -> Option<Provider> {
        match self {
            CodeHost::Local => None,
            CodeHost::Github => Some(Provider::Github),
            CodeHost::Gitlab => Some(Provider::Gitlab),
            CodeHost::AzureDevops => Some(Provider::AzureDevops),
            CodeHost::Bitbucket => Some(Provider::Bitbucket),
        }
    }
}

/// What a service answered to someone who wants to choose from it, if it lets them.
fn allowed(answered: Result<Response, client::Error>) -> Result<Response, Refusal> {
    let response = answered.map_err(|_| Refusal::Unanswered)?;
    match response.status().as_u16() {
        200 => Ok(response),
        401 | 403 => Err(Refusal::NotAllowed),
        _ => Err(Refusal::Unanswered),
    }
}

/// Fails with the provider's status, never its body: bodies can echo request data.
pub(crate) fn expect_success(response: Response, provider: Provider, what: &str) -> laravel::Result<Response> {
    if response.successful() {
        Ok(response)
    } else {
        Err(laravel::Error::msg(format!(
            "{} refused to {what}: HTTP {}",
            provider.label(),
            response.status().as_u16()
        )))
    }
}

/// The ticket a run came from, as the person starting it saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TicketSource {
    pub provider: Provider,
    pub reference: String,
    pub url: String,
    pub title: String,
    pub author: Option<String>,
    /// Hidden text found in the ticket, described for the reviewer. Never sent to the agent.
    pub hidden: Vec<String>,
    pub acceptance_criteria: Vec<String>,
    /// SHA-256 of the title and body as fetched, so a start request can prove the person
    /// saw this exact version.
    pub digest: String,
    /// The provider's internal ID, where commenting needs one (Linear).
    pub internal_id: Option<String>,
}

impl TicketSource {
    /// Where the service keeps it: the repository of `owner/name#7`, or the whole reference.
    pub fn place(&self) -> &str {
        place_of(&self.reference)
    }
}

/// The part of a ticket's reference before its number.
pub fn place_of(reference: &str) -> &str {
    reference.trim().split('#').next().unwrap_or_default()
}

/// Who owns the changed paths and what the target branch requires, read before approval.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    /// Where the CODEOWNERS file was found in the sealed base revision.
    pub codeowners: Option<String>,
    pub owners: Vec<OwnedPath>,
    pub problems: Vec<String>,
    pub branch_rules: Option<BranchRules>,
    /// The change's risk score and what its approval needs, from Tollgate's own rules.
    #[serde(default)]
    pub risk: Option<crate::support::artifacts::StoredAssessment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnedPath {
    pub path: String,
    pub owners: Vec<String>,
    pub optional: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchRules {
    pub branch: String,
    /// Whether the rules could be read; when not, `note` says why.
    pub readable: bool,
    pub required_approvals: Option<u64>,
    pub code_owner_review: bool,
    pub required_checks: Vec<String>,
    pub note: Option<String>,
}

/// Where an approved change was delivered on the code host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryRecord {
    pub provider: Provider,
    pub branch: String,
    pub commit: String,
    pub url: String,
    pub number: Option<u64>,
    /// Whether it opened ready for review, not as a draft.
    #[serde(default)]
    pub ready: bool,
}

impl DeliveryRecord {
    /// The same request, once it ends at `commit`.
    pub fn at(&self, commit: String) -> DeliveryRecord {
        DeliveryRecord { commit, ..self.clone() }
    }
}

/// What became of a delivered pull or merge request, once the code host has merged or
/// closed it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub state: OutcomeState,
    /// When the host merged or closed it.
    pub at: laravel::time::Timestamp,
    /// The request's head commit when it ended. On a merge, a head other than the
    /// delivered commit means commits were added that no one approved in Tollgate.
    pub head: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeState {
    Merged,
    Closed,
    /// It goes on: a later attempt was delivered to the same request.
    Updated,
}
