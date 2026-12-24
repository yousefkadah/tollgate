//! Signing in to a service instead of pasting a token: the person allows Tollgate on the
//! service's own page, as OAuth 2 describes it for apps that can't keep a secret.
//!
//! Tollgate is open source, so its apps have no secret. A sign-in is bound to a value
//! that never leaves the server instead (PKCE), or to a code the service hands out
//! (Sentry's device flow). Services that insist on a secret, or that review an app before
//! others may use it, still take a token: Jira, Bitbucket, PagerDuty and Datadog.
//!
//! Nothing here implements `Debug` over a token, and no error quotes a response body.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::cache;
use laravel::http::client::{self, Response};
use laravel::model::update;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tollgate_core::hash::sha256;

use crate::actions::restorations;
use crate::config::tollgate::Tollgate;
use crate::models::{Integration, Provider};

/// The apps registered for Tollgate at the services' own clouds, which every copy of
/// Tollgate signs in with. The IDs are public.
const BUILT_IN: [(Provider, Option<&str>); 4] = [
    (Provider::Gitlab, None),
    (Provider::Linear, None),
    (Provider::Sentry, None),
    (Provider::AzureDevops, None),
];

/// How long before it ends a sign-in is renewed.
const RENEW_BEFORE_SECONDS: i64 = 5 * 60;

/// Azure DevOps, as Microsoft's sign-in names it.
const AZURE_DEVOPS: &str = "499b84ac-1321-427f-aa17-267ca6975798";

/// Where a person signs in to a service, and what Tollgate asks for.
pub struct Service {
    pub provider: Provider,
    /// The address given, if there was one.
    pub url: Option<String>,
    authorize: String,
    token: String,
    /// Where a code is handed out, for a service that takes those instead.
    device: Option<String>,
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
}

impl Tokens {
    fn read(body: &Value) -> Option<Tokens> {
        let text = |name: &str| body[name].as_str().filter(|value| !value.is_empty()).map(String::from);
        Some(Tokens {
            access: text("access_token")?,
            refresh: text("refresh_token"),
            expires_at: now() + body["expires_in"].as_i64().unwrap_or(3600).max(0),
        })
    }

    pub fn to_secret(&self) -> laravel::Result<String> {
        Ok(serde_json::to_string(self)?)
    }
}

impl Service {
    /// How to sign in to `provider` at `url`, or at its own cloud. `None` for a service
    /// that takes only a token.
    pub fn of(provider: Provider, url: Option<&str>) -> Option<Service> {
        let url = url
            .map(|url| url.trim().trim_end_matches('/').to_string())
            .filter(|url| !url.is_empty());
        let at = |cloud: &str| url.clone().unwrap_or_else(|| cloud.to_string());
        let (authorize, token, device, scope) = match provider {
            Provider::Gitlab => {
                let host = at("https://gitlab.com");
                (
                    format!("{host}/oauth/authorize"),
                    format!("{host}/oauth/token"),
                    None,
                    "api".to_string(),
                )
            }
            Provider::Linear => (
                "https://linear.app/oauth/authorize".to_string(),
                "https://api.linear.app/oauth/token".to_string(),
                None,
                "read,write".to_string(),
            ),
            Provider::AzureDevops => {
                let microsoft = "https://login.microsoftonline.com/organizations/oauth2/v2.0";
                (
                    format!("{microsoft}/authorize"),
                    format!("{microsoft}/token"),
                    None,
                    format!("{AZURE_DEVOPS}/vso.code_write {AZURE_DEVOPS}/vso.code_status offline_access"),
                )
            }
            Provider::Sentry => {
                let host = at("https://sentry.io");
                (
                    String::new(),
                    format!("{host}/oauth/token/"),
                    Some(format!("{host}/oauth/device/code/")),
                    "org:read project:read event:read".to_string(),
                )
            }
            _ => return None,
        };
        Some(Service {
            provider,
            url,
            authorize,
            token,
            device,
            scope,
        })
    }

    /// The app to sign in with: the one `given`, or else the one Tollgate has there. Its
    /// app at a service's cloud is unknown to a server of someone's own.
    pub fn client_id(&self, given: Option<&str>) -> Option<String> {
        given
            .map(str::trim)
            .filter(|given| !given.is_empty())
            .map(String::from)
            .or_else(|| {
                let cloud = match self.provider {
                    Provider::Gitlab => self.url.as_deref().is_none_or(|url| url == "https://gitlab.com"),
                    Provider::Sentry => self.url.as_deref().is_none_or(|url| url == "https://sentry.io"),
                    _ => true,
                };
                registered_as(self.provider).filter(|_| cloud)
            })
    }

    /// Whether the person allows a code there, instead of being sent back.
    pub fn gives_codes(&self) -> bool {
        self.device.is_some()
    }

    /// The page where the person allows Tollgate.
    pub fn authorize_url(&self, client_id: &str, redirect_uri: &str, state: &str, verifier: &str) -> String {
        let challenge = URL_SAFE_NO_PAD.encode(sha256(verifier.as_bytes()).0);
        let query: Vec<String> = [
            ("client_id", client_id),
            ("redirect_uri", redirect_uri),
            ("response_type", "code"),
            ("scope", self.scope.as_str()),
            ("state", state),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
        ]
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect();
        format!("{}?{}", self.authorize, query.join("&"))
    }

    /// Exchanges the one-time code the person came back with.
    pub async fn exchange(
        &self,
        client_id: &str,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
    ) -> Result<Tokens, String> {
        let sent = post(
            &self.token,
            [
                ("grant_type", "authorization_code"),
                ("client_id", client_id),
                ("code", code),
                ("code_verifier", verifier),
                ("redirect_uri", redirect_uri),
            ],
        )
        .await;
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
        let name = self.provider.label();
        match body["error"].as_str() {
            Some("access_denied") => format!("Nothing was connected, because it wasn't allowed at {name}."),
            Some("expired_token") => "That took too long. Connect it again.".to_string(),
            Some("invalid_client" | "unauthorized_client") => {
                format!("{name} doesn't know this app. Check its ID, and that it needs no secret.")
            }
            _ => format!("{name} didn't accept the sign-in. Connect it again."),
        }
    }
}

/// The services Tollgate has an app with at their own cloud.
pub fn registered() -> Vec<Provider> {
    BUILT_IN
        .into_iter()
        .map(|(provider, _)| provider)
        .filter(|provider| registered_as(*provider).is_some())
        .collect()
}

fn registered_as(provider: Provider) -> Option<String> {
    let config = laravel::config().section::<Tollgate>().clone();
    let set = match provider {
        Provider::Gitlab => &config.gitlab_app_id,
        Provider::Linear => &config.linear_app_id,
        Provider::Sentry => &config.sentry_app_id,
        Provider::AzureDevops => &config.azure_devops_app_id,
        _ => return None,
    };
    let built_in = BUILT_IN.iter().find(|(known, _)| *known == provider)?.1;
    set.clone()
        .filter(|id| is_client_id(id))
        .or_else(|| built_in.map(String::from))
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
    let provider = integration.provider;
    cache::lock(&format!("integration-sign-in:{}", integration.id), 90.seconds())?
        .block(60.seconds())
        .get(async || {
            let mut integration = Integration::find_or_fail(integration.id).await?;
            let Some(tokens) = stored(&integration) else {
                return Err(laravel::abort_with(422, ended(provider)));
            };
            if is_fresh(&tokens) {
                return Ok(tokens.access);
            }
            if !restorations::acts().await? {
                return Err(laravel::abort_with(409, restorations::WAITS));
            }
            match renew(&integration, &tokens).await {
                Renewal::Renewed(renewed) => {
                    // A service that keeps the refresh token doesn't send it again.
                    let renewed = Tokens {
                        refresh: renewed.refresh.or(tokens.refresh),
                        ..renewed
                    };
                    update!(integration {
                        token: renewed.to_secret()?
                    })
                    .await?;
                    Ok(renewed.access)
                }
                Renewal::Ended => {
                    let mut settings = integration.settings.clone();
                    settings["problem"] = json!(ended(provider));
                    update!(integration { settings }).await?;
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
    let (Some(refresh), Some(client_id), Some(at)) = (
        tokens.refresh.as_deref(),
        setting("client_id"),
        Service::of(integration.provider, setting("url")),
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
    let Ok(response) = post(&at.token, form).await else {
        return Renewal::Unanswered;
    };
    let body: Value = response.json().unwrap_or_default();
    match (response.status().as_u16(), body["error"].as_str()) {
        (200..=299, _) => Tokens::read(&body).map_or(Renewal::Unanswered, Renewal::Renewed),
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
    let path = address
        .find("://")
        .and_then(|scheme| Some(scheme + 3 + address[scheme + 3..].find('/')?))
        .unwrap_or(address.len());
    let form: Vec<(&str, &str)> = form.into_iter().collect();
    Ok(client::base_url(&address[..path])
        .accept_json()
        .timeout(30.seconds())
        .post(&address[path..])
        .form(form)
        .await?)
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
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
