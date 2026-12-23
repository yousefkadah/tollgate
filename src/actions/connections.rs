//! Whether each connection still works. The service is asked when a token is saved, when
//! someone presses Check, and once a day, since tokens expire while nobody looks.
//!
//! And connecting one by allowing Tollgate there: the person goes to the service, says
//! yes, and comes back connected.

use std::collections::BTreeMap;

use laravel::model::{create, update};
use laravel::str;
use laravel::time::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::github_connection;
use crate::integrations::reach::{self, About, Problem, Reach};
use crate::integrations::sign_in::{self, Service, Tokens};
use crate::integrations::{Connection, sentry};
use crate::models::{Integration, Organization, PolicyRepository, Project, Provider, TicketWatch, User};

/// What one round of checks found.
#[derive(Debug, Default)]
pub struct Checked {
    pub asked: usize,
    /// Connections their service refused.
    pub broken: usize,
}

/// What works only while one of an organization's services is connected.
#[derive(Debug, Default, Serialize)]
pub struct Uses {
    pub projects: Vec<UsedBy>,
    /// The repository the organization's rules are read from.
    pub rules: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct UsedBy {
    pub id: u64,
    pub name: String,
    #[serde(rename = "for")]
    pub purposes: Vec<Purpose>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// Its runs start from the code there, and approved changes go there.
    Code,
    /// Marked tickets there start its runs.
    Tickets,
    /// What goes wrong in production there proposes improvements.
    Signals,
}

/// What in `organization` uses each of `providers`, in their order.
pub async fn uses(organization: &Organization, providers: &[Provider]) -> laravel::Result<Vec<Uses>> {
    let projects = Project::kept()
        .filter(Project::organization_id.eq(organization.id))
        .order_by(Project::id.asc())
        .get()
        .await?;
    let watched: BTreeMap<u64, Provider> = TicketWatch::query()
        .filter(TicketWatch::project_id.is_in(projects.iter().map(|project| project.id).collect::<Vec<_>>()))
        .get()
        .await?
        .iter()
        .map(|watch| (watch.project_id, watch.provider))
        .collect();
    let rules = PolicyRepository::first_where(PolicyRepository::organization_id.eq(organization.id)).await?;
    let purposes = |project: &Project, provider| {
        let signals = match provider {
            Provider::Sentry => project.sentry_project.is_some(),
            Provider::Pagerduty => project.pagerduty_service.is_some(),
            Provider::Datadog => project.datadog_monitor_tag.is_some(),
            _ => false,
        };
        [
            (project.code_host.provider() == Some(provider), Purpose::Code),
            (watched.get(&project.id) == Some(&provider), Purpose::Tickets),
            (signals, Purpose::Signals),
        ]
        .into_iter()
        .filter_map(|(uses, purpose)| uses.then_some(purpose))
        .collect::<Vec<_>>()
    };
    Ok(providers
        .iter()
        .map(|&provider| Uses {
            projects: projects
                .iter()
                .map(|project| UsedBy {
                    id: project.id,
                    name: project.name.clone(),
                    purposes: purposes(project, provider),
                })
                .filter(|used| !used.purposes.is_empty())
                .collect(),
            rules: rules
                .as_ref()
                .filter(|kept| kept.code_host.provider() == Some(provider))
                .map(|kept| kept.repo.clone()),
        })
        .collect())
}

/// Puts what the service said into a connection's settings, for the page.
pub fn note(settings: &mut Value, reach: &Reach) {
    settings["who"] = json!(reach.who);
    settings["reaches"] = json!(reach.what);
    settings["checked_at"] = json!(laravel::now().timestamp());
    settings["problem"] = Value::Null;
}

/// When a connection was made, which tells it from the one before.
pub fn made(settings: &mut Value) {
    settings["connected_at"] = json!(laravel::now().timestamp());
}

/// Asks the service about a stored connection and remembers what it said. One that is
/// down changes nothing: it says nothing about the token.
pub async fn check(integration: Integration) -> laravel::Result<Result<Reach, Problem>> {
    let provider = integration.provider;
    let asked = if sign_in::is_one(&integration.settings) {
        match Connection::of(&integration).await {
            Ok(connection) => reach::ask(&connection).await.map_err(|problem| match problem.about {
                About::Token => Problem::refused(About::Token, sign_in::ended(provider)),
                _ => problem,
            }),
            Err(error) if error.to_string() == sign_in::ended(provider) => {
                Err(Problem::refused(About::Token, sign_in::ended(provider)))
            }
            Err(_) => Err(Problem::unanswered(provider)),
        }
    } else {
        let secret = integration.token.as_ref().map(|token| token.to_string());
        reach::ask_with(provider, &integration.settings, secret.as_deref().unwrap_or_default()).await
    };
    // Someone may have connected it anew, or disconnected it, while the service answered.
    let Some(mut now) = Integration::find(integration.id).await? else {
        return Ok(asked);
    };
    let same = |key: &str| now.settings[key] == integration.settings[key];
    if !["connected_at", "url", "organization"].into_iter().all(same) {
        return Ok(asked);
    }
    let mut settings = now.settings.clone();
    match &asked {
        Ok(reach) => note(&mut settings, reach),
        Err(problem) => {
            settings["checked_at"] = json!(laravel::now().timestamp());
            if problem.refused {
                settings["problem"] = json!(problem.says);
            }
        }
    }
    update!(now { settings }).await?;
    Ok(asked)
}

/// Checks every connection nobody has asked about for a day.
pub async fn check_due() -> laravel::Result<Checked> {
    let since = (laravel::now() - 24.hours()).timestamp();
    let mut checked = Checked::default();
    for integration in Integration::query().order_by(Integration::id.asc()).get().await? {
        let at: Option<Timestamp> = integration.settings["checked_at"]
            .as_str()
            .and_then(|at| at.parse().ok());
        if integration.token.is_none() || at.is_some_and(|at| at > since) {
            continue;
        }
        checked.asked += 1;
        if check(integration).await?.is_err_and(|problem| problem.refused) {
            checked.broken += 1;
        }
    }
    Ok(checked)
}

/// A sign-in under way, kept in the person's session. What proves it is Tollgate that
/// asked never leaves the server, so an answer is worthless without this session.
#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    asked: github_connection::Attempt,
    pub provider: Provider,
    /// The server's address, if it is one of their own or everyone has their own.
    url: Option<String>,
    client_id: String,
    verifier: String,
    redirect_uri: String,
    /// The code Sentry gives out, which is asked about until the person allowed it.
    device_code: Option<String>,
}

/// What the person's browser is told to do next.
#[derive(Serialize)]
pub struct Next {
    /// The page at the service to open.
    pub url: String,
    /// The code that page shows, for them to compare.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// How many seconds to wait between asking whether they allowed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub every: Option<u64>,
}

impl Attempt {
    /// Starts a sign-in to `service` from the page at `origin`.
    pub async fn begin(
        user: &User,
        organization: &Organization,
        service: &Service,
        client_id: String,
        origin: &str,
    ) -> laravel::Result<Result<(Attempt, Next), String>> {
        let mut attempt = Attempt {
            asked: github_connection::Attempt::begin(user, organization),
            provider: service.provider,
            url: service.url.clone(),
            client_id,
            verifier: str::random(64),
            redirect_uri: format!("{origin}/integrations/callback"),
            device_code: None,
        };
        let next = if service.gives_codes() {
            let given = match service.code(&attempt.client_id).await {
                Ok(given) => given,
                Err(problem) => return Ok(Err(problem)),
            };
            attempt.device_code = Some(given.device_code);
            Next {
                url: given.url,
                code: Some(given.user_code),
                every: Some(given.every),
            }
        } else {
            Next {
                url: service.authorize_url(
                    &attempt.client_id,
                    &attempt.redirect_uri,
                    &attempt.asked.state,
                    &attempt.verifier,
                ),
                code: None,
                every: None,
            }
        };
        Ok(Ok((attempt, next)))
    }

    pub fn organization_id(&self) -> u64 {
        self.asked.organization_id
    }

    /// Whether the `state` the service sent `user` back with answers this.
    pub fn answered_by(&self, state: Option<&str>, user: &User, organization: &Organization) -> bool {
        self.asked.answered_by(state, user, organization)
    }

    /// Whether `user` started this for `organization`, and not too long ago.
    pub fn is_from(&self, user: &User, organization: &Organization) -> bool {
        self.asked.answered_by(Some(&self.asked.state), user, organization)
    }

    fn service(&self) -> laravel::Result<Service> {
        Service::of(self.provider, self.url.as_deref())
            .ok_or_else(|| laravel::Error::msg("nobody signs in to that service"))
    }

    /// Finishes with the `code` the service sent the person back with. `Err` says why
    /// nothing was connected.
    pub async fn exchange(&self, organization: &Organization, code: &str) -> laravel::Result<Result<(), String>> {
        let tokens = self
            .service()?
            .exchange(&self.client_id, code, &self.verifier, &self.redirect_uri)
            .await;
        match tokens {
            Ok(tokens) => self.keep(organization, tokens).await,
            Err(problem) => Ok(Err(problem)),
        }
    }

    /// Asks whether the person allowed it yet, and connects the service if they did.
    pub async fn ask(&self, organization: &Organization) -> laravel::Result<Result<bool, String>> {
        let Some(device_code) = &self.device_code else {
            return Ok(Ok(false));
        };
        Ok(match self.service()?.allowed(&self.client_id, device_code).await {
            Ok(Some(tokens)) => self.keep(organization, tokens).await?.map(|()| true),
            Ok(None) => Ok(false),
            Err(problem) => Err(problem),
        })
    }

    /// Stores the sign-in, once the service itself says what it reaches.
    async fn keep(&self, organization: &Organization, tokens: Tokens) -> laravel::Result<Result<(), String>> {
        let provider = self.provider;
        let mut settings = json!({
            "url": self.url,
            "client_id": self.client_id,
            "redirect_uri": self.redirect_uri,
            "signed_in": true,
        });
        let mut connection = Connection::allowed(provider, &settings, tokens.access.clone());
        if provider == Provider::Sentry {
            // Sentry's sign-in is for one organization, which they chose there.
            let Some(slug) = sentry::only_organization(&connection).await else {
                return Ok(Err(
                    "Sentry didn't say which organization this is for. Connect it again.".to_string(),
                ));
            };
            settings["organization"] = json!(slug);
            connection.organization = Some(slug);
        }
        match reach::ask(&connection).await {
            Ok(reach) => note(&mut settings, &reach),
            Err(problem) if problem.about == About::Token => {
                return Ok(Err(format!(
                    "{} signed you in, but doesn't let Tollgate do what it needs. Check that your account may, and \
                     that the app was given the permissions.",
                    provider.label()
                )));
            }
            Err(problem) => return Ok(Err(problem.says)),
        }
        made(&mut settings);
        let token = tokens.to_secret()?;
        let existing = Integration::first_where(
            Integration::organization_id.eq(organization.id) & Integration::provider.eq(provider),
        )
        .await?;
        match existing {
            Some(mut integration) => {
                update!(integration { settings, token }).await?;
            }
            None => {
                create!(Integration {
                    organization_id: organization.id,
                    provider,
                    settings,
                    token,
                })
                .await?;
            }
        }
        Ok(Ok(()))
    }
}
