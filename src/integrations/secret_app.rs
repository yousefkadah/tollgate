//! Signing in at services that let only an app with a secret do that: Bitbucket and Slack.
//!
//! Everyone can read Tollgate, so a secret in it would be none. For people who use it on
//! their own computer, Tollgate's sign-in server keeps the secrets of its apps
//! (`sign-in-server/` in the repository): it stands in for the service, as one that needs
//! none. It sends people back only to their own computer. So whoever runs Tollgate as a
//! server registers an app of their own, and gives its secret in the settings.
//!
//! A sign-in is renewed only by the app it was made with, and what that needs goes nowhere
//! else.

use laravel::http::client::Response;
use serde_json::Value;

use super::server_address;
use super::sign_in::{Way, address, challenge, is_client_id, loopback, request};
use crate::config::tollgate::{Hidden, Tollgate};

/// Where Tollgate's sign-in server is. Every release keeps the address it came with, and a
/// sign-in is renewed only where it was made. So if it ever moves, [`App::renews_at`] has to
/// know the old address too.
const SERVER: &str = "https://connect.tollgate-app.workers.dev";

/// What Tollgate is called there.
const TOLLGATE: &str = "tollgate";

/// What says that the service, or the sign-in server before it, has a problem of its own.
/// Slack says so with a 200.
const FAULTS: [&str; 7] = [
    "temporarily_unavailable",
    "server_error",
    "fatal_error",
    "internal_error",
    "service_unavailable",
    "request_timeout",
    "ratelimited",
];

/// A service that insists on a secret.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Service {
    Bitbucket,
    Slack,
}

impl Service {
    /// Why it said no, from its error code: its own text is never shown.
    pub fn refused(self, body: &Value) -> String {
        let name = match self {
            Service::Bitbucket => "Bitbucket",
            Service::Slack => "Slack",
        };
        match body["error"].as_str() {
            Some(error) if FAULTS.contains(&error) => format!("{name} didn't answer. Try again in a moment."),
            Some(error) if error.contains("client") => {
                format!("{name} doesn't know this server's app. Whoever runs it checks the app's ID and secret.")
            }
            _ => format!("{name} didn't accept the sign-in. Connect it again."),
        }
    }
}

/// An app there, and where it signs people in.
pub struct App {
    pub client_id: String,
    /// `None` if the sign-in server adds it.
    secret: Option<Hidden>,
    authorize: String,
    token: String,
    /// What it asks for, where that isn't kept with the app.
    scope: Option<&'static str>,
}

impl App {
    /// The app for people who use Tollgate at `origin`, if there is one.
    pub fn at(service: Service, origin: &str) -> Option<App> {
        // Slack sends nobody to an address without HTTPS.
        let comes_back = service != Service::Slack || origin.starts_with("https://");
        App::own(service)
            .filter(|_| comes_back)
            .or_else(|| App::ours(service).filter(|_| loopback(origin).is_some()))
    }

    /// The app called `client_id`, unless it is gone from this server's settings.
    pub fn named(service: Service, client_id: &str) -> Option<App> {
        match client_id {
            TOLLGATE => App::ours(service),
            _ => App::own(service).filter(|app| app.client_id == client_id),
        }
    }

    /// The one that whoever runs this server registered.
    fn own(service: Service) -> Option<App> {
        let config = laravel::config().section::<Tollgate>().clone();
        let (id, secret, authorize, token, scope) = match service {
            Service::Bitbucket => (
                config.bitbucket_app_id,
                config.bitbucket_app_secret,
                "https://bitbucket.org/site/oauth2/authorize",
                "https://bitbucket.org/site/oauth2/access_token",
                None,
            ),
            Service::Slack => (
                config.slack_app_id,
                config.slack_app_secret,
                "https://slack.com/oauth/v2/authorize",
                "https://slack.com/api/oauth.v2.access",
                Some("incoming-webhook"),
            ),
        };
        Some(App {
            client_id: id.filter(|id| is_client_id(id) && id != TOLLGATE)?,
            secret: Some(secret?),
            authorize: authorize.to_string(),
            token: token.to_string(),
            scope,
        })
    }

    /// Tollgate's own, whose secret its sign-in server keeps.
    fn ours(service: Service) -> Option<App> {
        let server = match &laravel::config().section::<Tollgate>().sign_in_server {
            Some(given) => server_address(given).or_else(|| loopback(given))?,
            None => SERVER.to_string(),
        };
        let name = match service {
            Service::Bitbucket => "bitbucket",
            Service::Slack => "slack",
        };
        Some(App {
            client_id: TOLLGATE.to_string(),
            secret: None,
            authorize: format!("{server}/{name}/authorize"),
            token: format!("{server}/{name}/token"),
            // The server knows.
            scope: None,
        })
    }

    /// Whether people go there by way of Tollgate's sign-in server.
    fn is_relayed(&self) -> bool {
        self.secret.is_none()
    }

    pub fn way(&self) -> Way {
        if self.is_relayed() { Way::Relayed } else { Way::Back }
    }

    /// Where its sign-ins are renewed.
    pub fn renews_at(&self) -> &str {
        &self.token
    }

    /// The page where the person allows it.
    pub fn authorize_url(&self, redirect_uri: &str, state: &str, verifier: &str) -> String {
        let challenge = challenge(verifier);
        let mut query = vec![
            ("client_id", self.client_id.as_str()),
            ("redirect_uri", redirect_uri),
            ("response_type", "code"),
            ("state", state),
        ];
        query.extend(self.scope.map(|scope| ("scope", scope)));
        if self.is_relayed() {
            query.extend([
                ("code_challenge", challenge.as_str()),
                ("code_challenge_method", "S256"),
            ]);
        }
        address(&self.authorize, query)
    }

    /// Exchanges the one-time code the person came back with.
    pub async fn exchange(&self, code: &str, verifier: &str, redirect_uri: &str) -> laravel::Result<Response> {
        let mut form = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
        ];
        if self.is_relayed() {
            form.push(("code_verifier", verifier));
        }
        self.ask(form).await
    }

    pub async fn renew(&self, refresh: &str) -> laravel::Result<Response> {
        self.ask(vec![("grant_type", "refresh_token"), ("refresh_token", refresh)])
            .await
    }

    async fn ask(&self, mut form: Vec<(&str, &str)>) -> laravel::Result<Response> {
        let request = request(&self.token);
        let request = match &self.secret {
            Some(secret) => request.basic_auth(&self.client_id, secret.expose()),
            None => {
                form.push(("client_id", &self.client_id));
                request
            }
        };
        Ok(request.form(form).await?)
    }
}
