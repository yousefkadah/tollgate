//! Signing in to a service instead of pasting a token: the person allows Tollgate on the
//! service's own page, as OAuth 2 describes it for apps that can't keep a secret.
//!
//! Tollgate is open source, so its apps have no secret. A sign-in is bound to a value
//! that never leaves the server instead (PKCE), or to a code the service hands out (the
//! device flow, for Sentry where it can't send people back). Bitbucket insists on a secret,
//! which another server adds ([`super::secret_app`]).
//!
//! A service has to know an app before anyone can allow it. Jira, Datadog and a system that an
//! organization built itself take Tollgate in by themselves, anew each time someone connects
//! them. At the others a person told them
//! about Tollgate once: whoever makes it, whoever runs this server, or whoever connects.
//!
//! Each server sends people back to a page of its own ([`Service::comes_back_to`]), and an
//! answer on any other page counts for nothing.
//!
//! Nothing here implements `Debug` over a token, and no error quotes a response body.

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::cache;
use laravel::http::client::{self, PendingRequest, Response};
use laravel::model::update;
use laravel::prelude::*;
use laravel::task;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tollgate_core::connect;
use tollgate_core::hash::sha256;

use super::secret_app::{self, App};
use super::{datadog, jira, no_redirects, own_system};
use crate::actions::restorations;
use crate::config::tollgate::Tollgate;
use crate::models::{Integration, Provider};

/// The apps registered for Tollgate at the services' own clouds, which every copy of
/// Tollgate signs in with where it [`fits`]. The IDs are public.
const BUILT_IN: [(Provider, Option<&str>); 5] = [
    (
        Provider::Gitlab,
        Some("6746c7f7a5aae6dba0676d01eaed9fc689c37db54a6c1c9a3be57e0be6c9262b"),
    ),
    (Provider::Linear, Some("15eb8ac844b7f76e89229bc3a1ca169b")),
    // Sends people back to `localhost` and `127.0.0.1` only, on any port.
    (
        Provider::Sentry,
        Some("069ca64c19ce7e8a530ff74c54b9065d10c5acd9a5591d869556288b7e0c5f47"),
    ),
    (Provider::AzureDevops, None),
    (Provider::Pagerduty, None),
];

/// The services a person can sign in to, in the order the page shows them.
const SIGNS_IN: [Provider; 9] = [
    Provider::Gitlab,
    Provider::AzureDevops,
    Provider::Bitbucket,
    Provider::Jira,
    Provider::Linear,
    Provider::OwnSystem,
    Provider::Sentry,
    Provider::Pagerduty,
    Provider::Datadog,
];

/// Where Tollgate runs for someone who uses it on their own computer. Its app at Linear, which
/// compares the port, is registered with these alone.
const USUAL: [&str; 2] = ["http://localhost:8000", "http://127.0.0.1:8000"];

/// How long before it ends a sign-in is renewed.
const RENEW_BEFORE_SECONDS: i64 = 5 * 60;

/// Azure DevOps, as Microsoft's sign-in names it.
const AZURE_DEVOPS: &str = "499b84ac-1321-427f-aa17-267ca6975798";

/// Where a person signs in to a service, and what Tollgate asks for.
#[derive(Clone, Serialize, Deserialize)]
pub struct Service {
    pub provider: Provider,
    /// The address given, if there was one.
    pub url: Option<String>,
    authorize: String,
    token: String,
    /// Where a code is handed out, for a service that takes those too.
    device: Option<String>,
    /// Where Tollgate introduces itself, at a service that takes apps in by itself.
    register: Option<String>,
    /// The server the sign-in is for, where a service has several behind one sign-in.
    resource: Option<String>,
    scope: String,
}

/// A code the person allows at the service.
pub struct Given {
    pub device_code: String,
    pub user_code: String,
    pub url: String,
    pub every: u64,
}

/// What a sign-in is kept as, encrypted in the integration's token.
#[derive(Serialize, Deserialize)]
pub struct Tokens {
    pub access: String,
    refresh: Option<String>,
    /// In seconds since the epoch.
    expires_at: i64,
    /// Which of the service's servers it is for, where it says so beside the tokens. That
    /// goes into the integration's settings instead.
    #[serde(skip)]
    pub meant_for: Vec<String>,
}

impl Tokens {
    fn read(body: &Value) -> Option<Tokens> {
        let text = |name: &str| body[name].as_str().filter(|value| !value.is_empty()).map(String::from);
        Some(Tokens {
            access: text("access_token")?,
            refresh: text("refresh_token"),
            expires_at: now() + body["expires_in"].as_i64().unwrap_or(3600).max(0),
            meant_for: text("id_token").map(|token| audience(&token)).unwrap_or_default(),
        })
    }

    pub fn to_secret(&self) -> laravel::Result<String> {
        Ok(serde_json::to_string(self)?)
    }
}

/// Who an ID token says it is for. It came from the service itself, over the connection that
/// was asked for it, so its signature adds nothing here.
fn audience(id_token: &str) -> Vec<String> {
    let claims: Value = id_token
        .split('.')
        .nth(1)
        .and_then(|part| URL_SAFE_NO_PAD.decode(part).ok())
        .and_then(|json| serde_json::from_slice(&json).ok())
        .unwrap_or_default();
    match &claims["aud"] {
        Value::String(one) => vec![one.clone()],
        Value::Array(all) => all.iter().filter_map(|one| one.as_str().map(String::from)).collect(),
        _ => Vec::new(),
    }
}

impl Service {
    /// How to sign in to `provider` at `url`, or at its own cloud, from the page at `origin`.
    /// `None` for a service that takes only a token there. `Err` says why it can't be done just
    /// now.
    pub async fn find(provider: Provider, url: Option<&str>, origin: &str) -> Result<Option<Service>, String> {
        let Some(service) = Service::of(provider, url) else {
            return Ok(None);
        };
        if provider == Provider::Bitbucket && App::at(secret_app::Service::Bitbucket, origin).is_none() {
            return Ok(None);
        }
        // Atlassian says itself where its sign-in is, and may move it.
        if provider == Provider::Jira {
            let there = jira::sign_in().await?;
            return Ok(Some(Service {
                authorize: there.authorize,
                token: there.token,
                register: Some(there.register),
                ..service
            }));
        }
        if provider == Provider::OwnSystem {
            let there = own_system::sign_in(service.url.as_deref().unwrap_or_default()).await?;
            return Ok(Some(Service {
                authorize: there.authorize,
                token: there.token,
                register: Some(there.register),
                scope: there.scope,
                resource: there.resource,
                ..service
            }));
        }
        Ok(Some(service))
    }

    fn of(provider: Provider, url: Option<&str>) -> Option<Service> {
        let url = url
            .map(|url| url.trim().trim_end_matches('/').to_string())
            .filter(|url| !url.is_empty());
        let at = |cloud: &str| url.clone().unwrap_or_else(|| cloud.to_string());
        let service = |authorize: &str, token: &str, scope: &str| Service {
            provider,
            url: url.clone(),
            authorize: authorize.to_string(),
            token: token.to_string(),
            device: None,
            register: None,
            resource: None,
            scope: scope.to_string(),
        };
        Some(match provider {
            Provider::Gitlab => {
                let host = at("https://gitlab.com");
                service(
                    &format!("{host}/oauth/authorize"),
                    &format!("{host}/oauth/token"),
                    "api",
                )
            }
            Provider::Linear => service(
                "https://linear.app/oauth/authorize",
                "https://api.linear.app/oauth/token",
                "read,write",
            ),
            Provider::AzureDevops => {
                let microsoft = "https://login.microsoftonline.com/organizations/oauth2/v2.0";
                service(
                    &format!("{microsoft}/authorize"),
                    &format!("{microsoft}/token"),
                    &format!("{AZURE_DEVOPS}/vso.code_write {AZURE_DEVOPS}/vso.code_status offline_access"),
                )
            }
            Provider::Sentry => {
                let host = at("https://sentry.io");
                Service {
                    device: Some(format!("{host}/oauth/device/code/")),
                    ..service(
                        &format!("{host}/oauth/authorize/"),
                        &format!("{host}/oauth/token/"),
                        "org:read project:read event:read",
                    )
                }
            }
            Provider::Pagerduty => service(
                "https://identity.pagerduty.com/oauth/authorize",
                "https://identity.pagerduty.com/oauth/token",
                "incidents.read services.read",
            ),
            Provider::Datadog => {
                let site = at(datadog::USUAL_SITE);
                let api = datadog::api_url(&site);
                Service {
                    register: Some(format!("{api}/api/v2/oauth2/register")),
                    ..service(
                        &format!("{site}/oauth2/v1/authorize"),
                        &format!("{api}/api/v2/oauth2/token"),
                        "monitors_read",
                    )
                }
            }
            // Its addresses are found when someone connects it.
            Provider::Jira => Service {
                resource: Some(jira::SERVER.to_string()),
                ..service("", "", jira::SCOPES)
            },
            // It says itself where its sign-in is, and what an app asks for there.
            Provider::OwnSystem => Service {
                resource: Some(url.clone()?),
                ..service("", "", "")
            },
            // Its app says how to get there, and Bitbucket keeps with that what it may do.
            Provider::Bitbucket => service("https://bitbucket.org", "", ""),
            Provider::Github => return None,
        })
    }

    /// The service an integration's `settings` are signed in to, for renewing that.
    fn kept(provider: Provider, settings: &Value) -> Option<Service> {
        let service = Service::of(provider, settings["url"].as_str())?;
        if provider == Provider::Jira {
            let token = settings["token_url"].as_str().filter(|url| jira::is_atlassians(url))?;
            return Some(Service {
                token: token.to_string(),
                ..service
            });
        }
        if provider == Provider::OwnSystem {
            let own = service.url.as_deref()?;
            let token = settings["token_url"].as_str().filter(|url| connect::is_on(url, own))?;
            return Some(Service {
                token: token.to_string(),
                resource: service.resource.filter(|_| !own_system::has_an_api(settings)),
                ..service
            });
        }
        if provider == Provider::Bitbucket {
            // What one server gave out is no other's business.
            let app = service.secret_app(settings["client_id"].as_str()?)?;
            settings["token_url"].as_str().filter(|url| *url == app.renews_at())?;
        }
        Some(service)
    }

    /// The app `client_id`, at a service that insists on a secret.
    fn secret_app(&self, client_id: &str) -> Option<App> {
        match self.provider {
            Provider::Bitbucket => App::named(secret_app::Service::Bitbucket, client_id),
            _ => None,
        }
    }

    /// Where a sign-in of the app `client_id` is renewed, where that isn't always the same.
    pub fn renewed_at(&self, client_id: &str) -> Option<String> {
        match self.provider {
            Provider::Jira | Provider::OwnSystem => Some(self.token.clone()),
            _ => Some(self.secret_app(client_id)?.renews_at().to_string()),
        }
    }

    /// Whether it takes Tollgate in by itself, so nobody needs an app's ID.
    pub fn takes_apps_in(&self) -> bool {
        self.register.is_some()
    }

    /// Tells the service about this Tollgate, and returns the ID it gets for sign-ins from the
    /// page at `origin`.
    pub async fn introduce(&self, origin: &str) -> Result<String, String> {
        let mut about = json!({
            "client_name": "Tollgate",
            "redirect_uris": [self.own_page(origin)],
            "grant_types": ["authorization_code", "refresh_token"],
        });
        // Datadog takes every such app as one without a secret, and documents no more fields.
        if self.provider != Provider::Datadog {
            about["response_types"] = json!(["code"]);
            about["token_endpoint_auth_method"] = json!("none");
        }
        let sent = request(self.register.as_deref().unwrap_or_default()).json(about).await;
        let response = sent.map_err(|_| self.unanswered())?;
        let body: Value = response.json().unwrap_or_default();
        let known = body["client_id"].as_str().filter(|id| is_client_id(id));
        if let Some(id) = known.filter(|_| response.successful()) {
            return Ok(id.to_string());
        }
        Err(match self.system() {
            Some(system) if body["error"] == "invalid_redirect_uri" => format!(
                "{system} sends people back only to addresses it knows. Ask whoever runs it to allow {origin}, then \
                 connect it again. Or use a key instead."
            ),
            Some(system) => {
                format!("{system} doesn't take Tollgate in just now. Try again in a moment, or use a key instead.")
            }
            None => format!(
                "{} doesn't take Tollgate in just now. Try again in a moment, or connect it another way.",
                self.provider.label()
            ),
        })
    }

    /// What people call a system of the organization's own, if it is one.
    fn system(&self) -> Option<String> {
        let url = self.url.as_deref().filter(|_| self.provider == Provider::OwnSystem)?;
        Some(own_system::name(url))
    }

    /// The app to sign in with from the page at `origin`: the one `given`, or else the one
    /// Tollgate has there. Its app at a service's cloud is unknown to a server of someone's
    /// own.
    pub fn client_id(&self, given: Option<&str>, origin: &str) -> Option<String> {
        given
            .map(str::trim)
            // Without its secret an app is no use at Bitbucket.
            .filter(|given| !given.is_empty() && self.provider != Provider::Bitbucket)
            .map(String::from)
            .or_else(|| registered_as(self.provider, origin).filter(|_| self.is_the_cloud()))
    }

    /// Whether it is the service's own cloud, and not a server of someone's own.
    fn is_the_cloud(&self) -> bool {
        let cloud = match self.provider {
            Provider::Gitlab => "https://gitlab.com",
            Provider::Sentry => "https://sentry.io",
            _ => return true,
        };
        self.url.as_deref().is_none_or(|url| url == cloud)
    }

    /// Where it sends someone back to who uses Tollgate at `origin`, and allowed the app
    /// `client_id`.
    pub fn comes_back_to(&self, client_id: &str, origin: &str) -> String {
        match self.was_told_the_shared_page(client_id) {
            true => comes_back_to(self.provider, origin),
            false => self.own_page(origin),
        }
    }

    /// The address that only this server sends people back to. One that somebody else runs sees
    /// what they were sent there with, and could send them on to another service with it: that
    /// one's answer comes back elsewhere, and so isn't handed to it ([`connect::accept`]).
    fn own_page(&self, origin: &str) -> String {
        let shared = match self.provider {
            // Tollgate's own app there. GitLab ignores the port at `127.0.0.1`, and not at `localhost`.
            Provider::Gitlab if self.is_the_cloud() => by_number(origin),
            _ => comes_back_to(self.provider, origin),
        };
        format!("{shared}/{}", connect::page_of(&self.authorize))
    }

    /// Whether the app `client_id` knows only the page that all services had in common: whoever
    /// registered it at a service's cloud told it that one. Nobody but such a cloud is asked
    /// with it.
    fn was_told_the_shared_page(&self, client_id: &str) -> bool {
        match self.provider {
            Provider::Jira | Provider::OwnSystem | Provider::Datadog | Provider::Bitbucket => false,
            _ => self.is_the_cloud() && built_in(self.provider) != Some(client_id),
        }
    }

    /// How the person allows the app `client_id` there from the page at `origin`. Sentry
    /// sends people back only to the addresses an app was told: Tollgate's own knows those on
    /// this computer, and apps that others made for it were never told one.
    pub fn way(&self, client_id: &str, origin: &str) -> Way {
        let ours = self.is_the_cloud() && built_in(self.provider) == Some(client_id);
        match self.device {
            Some(_) if !ours || loopback(origin).is_none() => Way::Code,
            _ => self.secret_app(client_id).map_or(Way::Back, |app| app.way()),
        }
    }

    /// The page where the person allows Tollgate.
    pub fn authorize_url(&self, client_id: &str, redirect_uri: &str, state: &str, verifier: &str) -> String {
        if let Some(app) = self.secret_app(client_id) {
            return app.authorize_url(redirect_uri, state, verifier);
        }
        let challenge = challenge(verifier);
        let query = [
            ("client_id", client_id),
            ("redirect_uri", redirect_uri),
            ("response_type", "code"),
            ("state", state),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
        ]
        .into_iter()
        // A system may not say what an app has to ask for.
        .chain((!self.scope.is_empty()).then_some(("scope", self.scope.as_str())))
        .chain(self.resource())
        // Who allowed Tollgate before is sent straight back, and could never switch to another account.
        .chain((self.provider == Provider::Sentry).then_some(("prompt", "consent")));
        address(&self.authorize, query)
    }

    fn resource(&self) -> Option<(&'static str, &str)> {
        self.resource.as_deref().map(|resource| ("resource", resource))
    }

    /// Exchanges the one-time code the person came back with.
    pub async fn exchange(
        &self,
        client_id: &str,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> Result<Tokens, String> {
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", redirect_uri),
        ];
        let sent = match self.secret_app(client_id) {
            Some(app) => app.exchange(code, verifier, redirect_uri).await,
            None => post(&self.token, form.into_iter().chain(self.resource())).await,
        };
        let response = sent.map_err(|_| self.unanswered())?;
        let body: Value = response.json().unwrap_or_default();
        Tokens::read(&body)
            .filter(|_| response.successful())
            .ok_or_else(|| self.refused(&body))
    }

    /// Asks for a code the person allows at the service.
    pub async fn code(&self, client_id: &str) -> Result<Given, String> {
        let device = self.device.as_deref().unwrap_or_default();
        let sent = post(device, [("client_id", client_id), ("scope", self.scope.as_str())]).await;
        let response = sent.map_err(|_| self.unanswered())?;
        let body: Value = response.json().unwrap_or_default();
        let text = |name: &str| body[name].as_str().filter(|value| !value.is_empty()).map(String::from);
        // The page must be the service's own: the person is about to sign in there.
        let host = device.split_once("/oauth/").map_or(device, |(host, _)| host);
        let page = text("verification_uri_complete")
            .or_else(|| text("verification_uri"))
            .filter(|page| page.starts_with(&format!("{host}/")));
        match (text("device_code"), text("user_code"), page) {
            (Some(device_code), Some(user_code), Some(url)) if response.successful() => Ok(Given {
                device_code,
                user_code,
                url,
                every: body["interval"].as_u64().unwrap_or(5).clamp(2, 60),
            }),
            _ => Err(self.refused(&body)),
        }
    }

    /// The tokens for a code the person allowed, or `None` while they haven't yet.
    pub async fn allowed(&self, client_id: &str, device_code: &str) -> Result<Option<Tokens>, String> {
        let sent = post(
            &self.token,
            [
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ("client_id", client_id),
                ("device_code", device_code),
            ],
        )
        .await;
        let response = sent.map_err(|_| self.unanswered())?;
        let body: Value = response.json().unwrap_or_default();
        if matches!(body["error"].as_str(), Some("authorization_pending" | "slow_down")) {
            return Ok(None);
        }
        Tokens::read(&body)
            .filter(|_| response.successful())
            .map(Some)
            .ok_or_else(|| self.refused(&body))
    }

    fn unanswered(&self) -> String {
        format!("{} didn't answer. Try again in a moment.", self.provider.label())
    }

    /// Why the service said no, from its error code: its own text is never shown.
    pub fn refused(&self, body: &Value) -> String {
        if self.provider == Provider::Bitbucket {
            return secret_app::Service::Bitbucket.refused(body);
        }
        let name = self.provider.label();
        match body["error"].as_str() {
            Some("access_denied") => {
                format!(
                    "Nothing was connected, because it wasn't allowed at {}.",
                    self.provider.within()
                )
            }
            Some("expired_token") => "That took too long. Connect it again.".to_string(),
            Some("invalid_client" | "unauthorized_client") => {
                format!("{name} doesn't know this app. Check its ID, and that it needs no secret.")
            }
            _ => format!("{name} didn't accept the sign-in. Connect it again."),
        }
    }
}

/// How a person allows Tollgate at a service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// The service sends them back.
    Back,
    /// It does, by way of Tollgate's sign-in server.
    Relayed,
    /// They allow a code there, and Tollgate notices.
    Code,
}

/// The services one press connects from the page at `origin`, with nothing to register, and
/// how.
pub fn one_press(origin: &str) -> BTreeMap<String, Way> {
    SIGNS_IN
        .into_iter()
        .filter_map(|provider| {
            if matches!(provider, Provider::Jira | Provider::OwnSystem | Provider::Datadog) {
                return Some((name(provider), Way::Back));
            }
            let client_id = registered_as(provider, origin)?;
            Some((name(provider), Service::of(provider, None)?.way(&client_id, origin)))
        })
        .collect()
}

/// What the page calls `provider`.
pub(crate) fn name(provider: Provider) -> String {
    json!(provider).as_str().unwrap_or_default().to_string()
}

fn registered_as(provider: Provider, origin: &str) -> Option<String> {
    let config = laravel::config().section::<Tollgate>().clone();
    let set = match provider {
        Provider::Gitlab => &config.gitlab_app_id,
        Provider::Linear => &config.linear_app_id,
        Provider::Sentry => &config.sentry_app_id,
        Provider::AzureDevops => &config.azure_devops_app_id,
        Provider::Pagerduty => &config.pagerduty_app_id,
        Provider::Bitbucket => return App::at(secret_app::Service::Bitbucket, origin).map(|app| app.client_id),
        _ => return None,
    };
    set.clone()
        .filter(|id| is_client_id(id))
        .or_else(|| built_in(provider).filter(|_| fits(provider, origin)).map(String::from))
}

fn built_in(provider: Provider) -> Option<&'static str> {
    BUILT_IN.iter().find(|(known, _)| *known == provider)?.1
}

/// Whether the app Tollgate comes with at `provider` works from the page at `origin`. A
/// service sends people back only to the addresses it was told, and those are on their own
/// computer.
fn fits(provider: Provider, origin: &str) -> bool {
    match provider {
        // Elsewhere they allow a code there.
        Provider::Sentry => true,
        // These ignore the port.
        Provider::AzureDevops => origin.starts_with("http://localhost") && loopback(origin).is_some(),
        Provider::Gitlab | Provider::Pagerduty => loopback(origin).is_some(),
        _ => USUAL.contains(&origin),
    }
}

/// The path that passes people on who come back to `127.0.0.1` but use Tollgate at
/// `localhost`.
pub const PASSED_ON: &str = "/integrations/back";
pub const CALLBACK: &str = "/integrations/callback";

/// The page of Tollgate that whoever is sent to `address` ends up on.
pub fn page_behind(address: &str) -> String {
    let page = address.splitn(4, '/').nth(3).unwrap_or_default();
    format!("/{page}").replacen(PASSED_ON, CALLBACK, 1)
}

/// Where `provider` sends someone back to who uses Tollgate at `origin`, unless the server has
/// a page of its own ([`Service::comes_back_to`]).
pub fn comes_back_to(provider: Provider, origin: &str) -> String {
    match provider {
        // They accept `127.0.0.1` and refuse `localhost`.
        Provider::Pagerduty | Provider::Datadog => by_number(origin),
        _ => format!("{origin}{CALLBACK}"),
    }
}

/// The page at `127.0.0.1` for who uses Tollgate at `localhost`. A browser keeps a session of
/// its own there, so they come back by way of [`PASSED_ON`].
fn by_number(origin: &str) -> String {
    match loopback(origin).filter(|_| origin.starts_with("http://localhost")) {
        Some(there) => format!("{there}{PASSED_ON}"),
        None => format!("{origin}{CALLBACK}"),
    }
}

/// [`comes_back_to`] for each service, which a person may have to tell it.
pub fn all_come_back_to(origin: &str) -> BTreeMap<String, String> {
    SIGNS_IN
        .into_iter()
        .map(|provider| (name(provider), comes_back_to(provider, origin)))
        .collect()
}

/// The same place on `127.0.0.1` as a page at `origin`, if that is on this computer.
pub fn loopback(origin: &str) -> Option<String> {
    let authority = origin.strip_prefix("http://")?;
    let (host, port) = authority.split_once(':').unwrap_or((authority, "80"));
    (matches!(host, "127.0.0.1" | "localhost") && port.parse::<u16>().is_ok())
        .then(|| format!("http://127.0.0.1:{port}"))
}

/// Whether `text` is shaped like an app's ID.
pub fn is_client_id(text: &str) -> bool {
    (1..=200).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// Whether an integration's token is a sign-in rather than one that was pasted.
pub fn is_one(settings: &Value) -> bool {
    settings["signed_in"] == true
}

/// What a person is told once the service no longer renews their sign-in.
pub fn ended(provider: Provider) -> String {
    format!(
        "{} ended Tollgate's sign-in. Connect it again on the Integrations page.",
        provider.label()
    )
}

/// The access token of `integration`'s sign-in, renewed first if it is about to end.
///
/// Most refresh tokens work once, so renewals take turns: whoever waited finds the token
/// the first one stored.
pub async fn access(integration: &Integration) -> laravel::Result<String> {
    if let Some(tokens) = stored(integration).filter(is_fresh) {
        return Ok(tokens.access);
    }
    // On its own task, so closing the page can't lose the refresh token that ended the last one.
    let integration = integration.clone();
    task::spawn(async move { renewed(&integration).await }).await?
}

async fn renewed(integration: &Integration) -> laravel::Result<String> {
    let provider = integration.provider;
    // Someone may connect it anew meanwhile, perhaps to another server. That one's token isn't
    // for where `integration` leads, and nothing here is written over it.
    let current = async || -> laravel::Result<Option<Integration>> {
        let now = Integration::find(integration.id).await?;
        Ok(now.filter(|now| now.settings["connected_at"] == integration.settings["connected_at"]))
    };
    cache::lock(&format!("integration-sign-in:{}", integration.id), 90.seconds())?
        .block(60.seconds())
        .get(async || {
            let Some(kept) = current().await? else {
                let name = provider.label();
                return Err(laravel::abort_with(
                    409,
                    format!("{name} was connected anew or disconnected just now. Try again."),
                ));
            };
            let Some(tokens) = stored(&kept) else {
                return Err(laravel::abort_with(422, ended(provider)));
            };
            if is_fresh(&tokens) {
                return Ok(tokens.access);
            }
            if !restorations::acts().await? {
                return Err(laravel::abort_with(409, restorations::WAITS));
            }
            match renew(&kept, &tokens).await {
                Renewal::Renewed(renewed) => {
                    // A service that keeps the refresh token doesn't send it again.
                    let renewed = Tokens {
                        refresh: renewed.refresh.or(tokens.refresh),
                        ..renewed
                    };
                    if let Some(mut kept) = current().await? {
                        let mut settings = kept.settings.clone();
                        // It was refused once, and goes on after all.
                        if settings["problem"] == json!(ended(provider)) {
                            settings["problem"] = Value::Null;
                        }
                        update!(kept {
                            token: renewed.to_secret()?,
                            settings
                        })
                        .await?;
                    }
                    Ok(renewed.access)
                }
                Renewal::Ended => {
                    if let Some(mut kept) = current().await? {
                        let mut settings = kept.settings.clone();
                        settings["problem"] = json!(ended(provider));
                        update!(kept { settings }).await?;
                    }
                    Err(laravel::abort_with(422, ended(provider)))
                }
                // It still works for a few minutes more, perhaps.
                Renewal::Unanswered if tokens.expires_at > now() => Ok(tokens.access),
                Renewal::Unanswered => Err(laravel::Error::msg(format!(
                    "{} didn't renew Tollgate's sign-in",
                    provider.label()
                ))),
            }
        })
        .await
}

enum Renewal {
    Renewed(Tokens),
    /// The person took the access back, or it wasn't used for too long.
    Ended,
    Unanswered,
}

async fn renew(integration: &Integration, tokens: &Tokens) -> Renewal {
    let setting = |key: &str| integration.settings[key].as_str();
    let (Some(refresh), Some(client_id), Some(service)) = (
        tokens.refresh.as_deref(),
        setting("client_id"),
        Service::kept(integration.provider, &integration.settings),
    ) else {
        return Renewal::Ended;
    };
    let mut form = vec![
        ("grant_type", "refresh_token"),
        ("client_id", client_id),
        ("refresh_token", refresh),
    ];
    // GitLab asks for it again.
    if let Some(redirect_uri) = setting("redirect_uri") {
        form.push(("redirect_uri", redirect_uri));
    }
    form.extend(service.resource());
    let secret_app = service.secret_app(client_id);
    let sent = match &secret_app {
        Some(app) => app.renew(refresh).await,
        None => post(&service.token, form).await,
    };
    let Ok(response) = sent else {
        return Renewal::Unanswered;
    };
    let body: Value = response.json().unwrap_or_default();
    match (response.status().as_u16(), body["error"].as_str()) {
        (200..=299, _) => Tokens::read(&body).map_or(Renewal::Unanswered, Renewal::Renewed),
        // Its secret can be put right, and then the sign-in goes on.
        (400 | 401, Some(error)) if secret_app.is_some() && error.contains("client") => {
            let name = integration.provider.label();
            tracing::warn!("{name} doesn't accept the ID or the secret of this server's app, so no sign-in is renewed");
            Renewal::Unanswered
        }
        (400 | 401, Some(_)) => Renewal::Ended,
        _ => Renewal::Unanswered,
    }
}

fn stored(integration: &Integration) -> Option<Tokens> {
    let secret = integration.token.as_ref()?.to_string();
    serde_json::from_str(&secret).ok()
}

fn is_fresh(tokens: &Tokens) -> bool {
    tokens.expires_at - now() > RENEW_BEFORE_SECONDS
}

async fn post<'a>(address: &str, form: impl IntoIterator<Item = (&'a str, &'a str)>) -> laravel::Result<Response> {
    let form: Vec<(&str, &str)> = form.into_iter().collect();
    Ok(request(address).form(form).await?)
}

/// A request that posts to `address`, and to nowhere it might point on to.
pub(super) fn request(address: &str) -> PendingRequest {
    client::post(address)
        .configure_transport(no_redirects)
        // Cloudflare, where the sign-in server runs, turns away programs it doesn't know.
        .user_agent("Tollgate")
        .accept_json()
        .timeout(30.seconds())
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

/// What a person is sent there with, so that only who has the `verifier` can use the answer.
pub(super) fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(sha256(verifier.as_bytes()).0)
}

/// The address of `page` with that `query`.
pub(super) fn address<'a>(page: &str, query: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let query: Vec<String> = query
        .into_iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect();
    format!("{page}?{}", query.join("&"))
}

/// Percent-encodes everything but unreserved characters.
fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_page_on_this_computer_is_returned_to_by_its_number() {
        for (origin, there) in [
            ("http://localhost:8000", "http://127.0.0.1:8000"),
            ("http://127.0.0.1:3000", "http://127.0.0.1:3000"),
            ("http://localhost", "http://127.0.0.1:80"),
        ] {
            assert_eq!(loopback(origin).as_deref(), Some(there));
        }
        for elsewhere in [
            "https://localhost:8000",
            "https://tollgate.example.com",
            "http://localhost.evil.test:8000",
            "http://localhost:8000@evil.test",
            "http://127.0.0.1.evil.test",
        ] {
            assert_eq!(loopback(elsewhere), None, "{elsewhere}");
        }
    }

    #[test]
    fn people_come_back_to_where_they_were() {
        let back = |provider, origin: &str| comes_back_to(provider, origin);
        for origin in [
            "http://localhost:8000",
            "http://127.0.0.1:8000",
            "https://tollgate.example.com",
        ] {
            assert_eq!(
                back(Provider::Gitlab, origin),
                format!("{origin}/integrations/callback")
            );
            assert_eq!(back(Provider::Jira, origin), format!("{origin}/integrations/callback"));
        }
        for provider in [Provider::Pagerduty, Provider::Datadog] {
            for (origin, there) in [
                ("http://localhost:8000", "http://127.0.0.1:8000/integrations/back"),
                ("http://127.0.0.1:8000", "http://127.0.0.1:8000/integrations/callback"),
                ("http://127.0.0.1", "http://127.0.0.1/integrations/callback"),
                (
                    "https://tollgate.example.com",
                    "https://tollgate.example.com/integrations/callback",
                ),
            ] {
                assert_eq!(back(provider, origin), there);
            }
        }
    }

    #[test]
    fn each_server_sends_people_back_to_a_page_of_its_own() {
        let back = |provider, url: Option<&str>, origin: &str| {
            let service = Service::of(provider, url).unwrap();
            service.comes_back_to("an-app-they-registered", origin)
        };
        let here = "http://localhost:8000";
        for (provider, url, there) in [
            (
                Provider::Gitlab,
                Some("https://GitLab.example.com:8443/"),
                "gitlab.example.com_3a8443",
            ),
            (Provider::Bitbucket, None, "bitbucket.org"),
            (
                Provider::Sentry,
                Some("https://sentry.example.com"),
                "sentry.example.com",
            ),
        ] {
            assert_eq!(back(provider, url, here), format!("{here}{CALLBACK}/{there}"));
        }
        let datadog = back(Provider::Datadog, Some("https://app.datadoghq.eu"), here);
        assert_eq!(datadog, "http://127.0.0.1:8000/integrations/back/app.datadoghq.eu");
        // Nobody can tell an app what it isn't told: these were registered for one page.
        for (provider, url) in [
            (Provider::Gitlab, None),
            (Provider::Gitlab, Some("https://gitlab.com")),
            (Provider::Linear, None),
            (Provider::AzureDevops, Some("https://dev.azure.com/contoso")),
            (Provider::Sentry, None),
        ] {
            assert_eq!(back(provider, url, here), format!("{here}{CALLBACK}"), "{url:?}");
        }
    }

    #[test]
    fn an_answer_is_expected_on_the_page_people_end_up_on() {
        for (address, page) in [
            ("http://localhost:8000/integrations/callback", "/integrations/callback"),
            (
                "http://127.0.0.1:8000/integrations/back/app.datadoghq.eu",
                "/integrations/callback/app.datadoghq.eu",
            ),
            (
                "https://tollgate.example.com/integrations/callback/bitbucket.org",
                "/integrations/callback/bitbucket.org",
            ),
        ] {
            assert_eq!(page_behind(address), page);
        }
    }

    /// Where an app that Tollgate comes with doesn't fit, the person would be sent to an
    /// error page. There the page asks for an app of their own instead.
    #[test]
    fn an_app_tollgate_comes_with_is_used_only_where_people_come_back_from() {
        let fits_at = |origin: &str| -> Vec<Provider> {
            BUILT_IN
                .into_iter()
                .map(|(provider, _)| provider)
                .filter(|provider| fits(*provider, origin))
                .collect()
        };
        use Provider::{AzureDevops, Gitlab, Linear, Pagerduty, Sentry};
        assert_eq!(
            fits_at("http://localhost:8000"),
            [Gitlab, Linear, Sentry, AzureDevops, Pagerduty]
        );
        assert_eq!(
            fits_at("http://localhost:3000"),
            [Gitlab, Sentry, AzureDevops, Pagerduty]
        );
        assert_eq!(fits_at("http://127.0.0.1:8000"), [Gitlab, Linear, Sentry, Pagerduty]);
        assert_eq!(fits_at("https://tollgate.example.com"), [Sentry]);
        assert_eq!(fits_at("http://localhost.evil.test"), [Sentry]);
    }

    #[test]
    fn sentry_sends_people_back_only_where_it_was_told_to() {
        let ours = built_in(Provider::Sentry).unwrap();
        let way = |url: Option<&str>, client_id: &str, origin: &str| {
            Service::of(Provider::Sentry, url).unwrap().way(client_id, origin)
        };
        for here in [
            "http://localhost:8000",
            "http://localhost:3000",
            "http://localhost",
            "http://127.0.0.1:8000",
        ] {
            assert_eq!(way(None, ours, here), Way::Back, "{here}");
            // Nobody told an app of their own, or their own server, where to send people.
            assert_eq!(way(None, "an-app-of-their-own", here), Way::Code, "{here}");
            assert_eq!(way(Some("https://sentry.example.com"), ours, here), Way::Code, "{here}");
        }
        for elsewhere in [
            "https://tollgate.example.com",
            "https://localhost:8000",
            "http://192.168.1.5:8000",
            "http://localhost.evil.test",
        ] {
            assert_eq!(way(None, ours, elsewhere), Way::Code, "{elsewhere}");
        }
    }

    #[test]
    fn an_id_token_says_who_it_is_for() {
        let token = |claims: Value| format!("e30.{}.x", URL_SAFE_NO_PAD.encode(claims.to_string()));
        assert_eq!(audience(&token(json!({ "aud": "one" }))), ["one"]);
        assert_eq!(audience(&token(json!({ "aud": ["one", 2, "two"] }))), ["one", "two"]);
        for nothing in ["", "a.b.c", "one", &token(json!({}))] {
            assert!(audience(nothing).is_empty(), "{nothing}");
        }
    }
}
