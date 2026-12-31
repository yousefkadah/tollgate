//! Signing in with a work account at Microsoft (Entra ID), as Microsoft documents it for apps
//! that only need to know who someone is
//! (<https://learn.microsoft.com/entra/identity-platform/v2-protocols-oidc>, December 2026).
//!
//! The company registers Tollgate in its own Microsoft. Microsoft then posts a signed answer
//! straight to Tollgate, so there is no secret to keep and no access to anything of the
//! company's. The signature is checked here; whether the answer counts is the trust core's
//! decision (`tollgate_core::microsoft::accept`).

use laravel::cache;
use laravel::http::client;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tollgate_core::microsoft::{Answer, NoCompany, SIGN_IN, company_of};
use tollgate_core::ticket;

use crate::integrations::{sign_in, signed};
use crate::models::MicrosoftSignIn;

/// Where Microsoft sends people back to. The company names this address in its Microsoft.
pub const CALLBACK_PATH: &str = "/auth/microsoft/callback";

/// Why no company was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotFound {
    /// Microsoft knows none at that domain, or keeps personal accounts there.
    No(NoCompany),
    /// Microsoft didn't answer.
    Unreachable,
}

/// The ID of the company with this domain at Microsoft, from the page it publishes for each.
pub async fn company(domain: &str) -> Result<String, NotFound> {
    let page = format!("/{domain}/v2.0/.well-known/openid-configuration");
    let answer = microsoft().get(&page).await.map_err(|_| NotFound::Unreachable)?;
    if answer.client_error() {
        return Err(NotFound::No(NoCompany::Unknown));
    }
    if !answer.successful() {
        return Err(NotFound::Unreachable);
    }
    let said: Value = answer.json().map_err(|_| NotFound::Unreachable)?;
    company_of(said["issuer"].as_str().unwrap_or_default()).map_err(NotFound::No)
}

/// Where someone signs in. `choose` lets them pick one of several accounts, rather than taking
/// the one their browser is signed in with.
pub fn authorize_url(setup: &MicrosoftSignIn, back: &str, state: &str, nonce: &str, choose: bool) -> String {
    let page = format!("{SIGN_IN}/{}/oauth2/v2.0/authorize", setup.tenant_id);
    let mut query = vec![
        ("client_id", setup.client_id.as_str()),
        ("response_type", "id_token"),
        ("response_mode", "form_post"),
        ("redirect_uri", back),
        ("scope", "openid profile"),
        ("state", state),
        ("nonce", nonce),
    ];
    if choose {
        query.push(("prompt", "select_account"));
    }
    sign_in::address(&page, query)
}

/// What a signed answer says.
#[derive(Clone, Serialize, Deserialize)]
pub struct Said {
    issuer: String,
    company: String,
    apps: Vec<String>,
    person: String,
    nonce: Option<String>,
    expires_at: u64,
    pub name: String,
    /// What they sign in with there. It is for people to read, and says nothing about whose
    /// account here is theirs.
    pub address: Option<String>,
    /// Whether another company or a personal account vouches for them.
    pub guest: bool,
}

impl Said {
    pub fn answer(&self) -> Answer {
        Answer {
            issuer: self.issuer.clone(),
            company: self.company.clone(),
            apps: self.apps.clone(),
            person: self.person.clone(),
            nonce: self.nonce.clone(),
            expires_at: self.expires_at,
        }
    }
}

/// What `token` says, if the company's Microsoft signed it.
pub async fn read(setup: &MicrosoftSignIn, token: &str) -> laravel::Result<Option<Said>> {
    let keys = format!("microsoft:keys:{}", setup.tenant_id);
    if let Some(claims) = signed::claims(token, &known_keys(&keys, setup).await?) {
        return Ok(Some(said(&claims)));
    }
    // Microsoft changes its keys now and then. Anyone can post something here, so it is asked
    // again once a minute at most.
    if !cache::add(&format!("{keys}:again"), true, 1.minutes()).await? {
        return Ok(None);
    }
    cache::forget(&keys).await?;
    Ok(signed::claims(token, &known_keys(&keys, setup).await?).map(|claims| said(&claims)))
}

async fn known_keys(name: &str, setup: &MicrosoftSignIn) -> laravel::Result<Value> {
    if let Some(keys) = cache::get::<Value>(name).await? {
        return Ok(keys);
    }
    let page = format!("/{}/discovery/v2.0/keys", setup.tenant_id);
    let answer = microsoft().get(&page).await?;
    if !answer.successful() {
        return Err(laravel::Error::msg(format!(
            "Microsoft answered {} for its keys",
            answer.status()
        )));
    }
    let keys: Value = answer.json()?;
    cache::put(name, &keys, 1.hours()).await?;
    Ok(keys)
}

fn said(claims: &Value) -> Said {
    let text = |name: &str| claims[name].as_str().unwrap_or_default().to_string();
    let issuer = text("iss");
    let address = text("preferred_username").trim().to_lowercase();
    let guest = claims["idp"].as_str().is_some_and(|from| from != issuer);
    Said {
        name: ticket::headline(&text("name"), 120).unwrap_or_else(|| address.clone()),
        address: Some(address).filter(|address| is_address(address)),
        guest,
        issuer,
        company: text("tid"),
        apps: match &claims["aud"] {
            Value::Array(apps) => apps.iter().filter_map(Value::as_str).map(String::from).collect(),
            Value::String(app) => vec![app.clone()],
            _ => Vec::new(),
        },
        person: text("oid"),
        nonce: claims["nonce"].as_str().map(String::from),
        expires_at: claims["exp"].as_u64().unwrap_or(0),
    }
}

/// Whether `text` can be shown and kept as someone's address.
fn is_address(text: &str) -> bool {
    let halves = text.split_once('@');
    text.len() <= 255
        && halves.is_some_and(|(name, domain)| !name.is_empty() && !domain.is_empty() && !domain.contains('@'))
        && !text.chars().any(|c| c.is_whitespace() || c.is_control())
        && !ticket::inspect(text).has_hidden()
}

/// What went wrong at Microsoft, in words of our own. What its page posts comes through the
/// person's browser, so none of its text is repeated, only the number.
pub fn problem(error: &str, description: &str) -> String {
    let number: String = description
        .split_once("AADSTS")
        .map(|(_, rest)| rest.chars().take_while(char::is_ascii_digit).take(9).collect())
        .unwrap_or_default();
    match (number.as_str(), error) {
        ("700054", _) | (_, "unsupported_response" | "unsupported_response_type") => {
            "The app at Microsoft doesn't give ID tokens yet. Open it there, choose Authentication, tick \u{201c}ID \
             tokens\u{201d} and save. Then try again."
                .to_string()
        }
        ("50105", _) => "At Microsoft, Tollgate is only for people it was given to. Ask whoever looks after your \
                         company's Microsoft to add you."
            .to_string(),
        ("65001" | "90094" | "90097", _) | (_, "consent_required" | "admin_consent_required") => {
            "Whoever looks after your company's Microsoft has to allow Tollgate once.".to_string()
        }
        ("65004", _) | (_, "access_denied") => "You didn't allow it at Microsoft, so nothing changed.".to_string(),
        ("", _) => "Microsoft didn't sign you in. Try again.".to_string(),
        (number, _) => format!("Microsoft didn't sign you in. It says AADSTS{number}."),
    }
}

fn microsoft() -> client::PendingRequest {
    client::base_url(SIGN_IN).accept_json().timeout(15.seconds())
}
