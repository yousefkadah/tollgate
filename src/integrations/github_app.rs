//! Signing in as a GitHub App. A JWT signed with the App's private key, valid for under
//! ten minutes, buys an installation token that expires within the hour and reaches only
//! the repositories the App is installed on. The private key never leaves this process.
//!
//! The one-click connection has GitHub make that App itself, from a manifest: github.com, or
//! the GitHub a company has of its own.

use std::time::{SystemTime, UNIX_EPOCH};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use laravel::http::client::{self, PendingRequest};
use laravel::prelude::*;
use laravel::str;
use serde_json::{Value, json};
use tollgate_core::connect;

use super::{expect_success, no_redirects};
use crate::models::Provider;

/// The JWT that identifies the App itself, issued at `now` (seconds since the epoch).
pub fn app_jwt(app_id: &str, private_key_pem: &str, now: u64) -> laravel::Result<String> {
    let key = parse_key(private_key_pem)?;
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    // Backdated a minute for clock drift; GitHub refuses anything valid for over ten.
    let claims = json!({ "iat": now.saturating_sub(60), "exp": now + 540, "iss": app_id });
    let claims = URL_SAFE_NO_PAD.encode(claims.to_string());
    let message = format!("{header}.{claims}");
    let mut signature = vec![0; key.public_modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        message.as_bytes(),
        &mut signature,
    )
    .map_err(|_| laravel::Error::msg("could not sign the GitHub App token"))?;
    Ok(format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature)))
}

/// A fresh installation token for `installation_id`.
pub async fn installation_token(
    api_url: &str,
    app_id: &str,
    installation_id: &str,
    private_key_pem: &str,
) -> laravel::Result<String> {
    let response = as_app(api_url, app_id, private_key_pem)?
        .post("/app/installations/{installation}/access_tokens")
        .url_parameters([("installation", installation_id)])
        .await?;
    let body: Value = expect_success(response, Provider::Github, "issue an installation token")?.json()?;
    body["token"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| laravel::Error::msg("GitHub returned no installation token"))
}

/// The GitHub everyone shares.
pub const GITHUB: &str = "https://github.com";

/// The API of the GitHub at `server`: everyone's, one GitHub runs for a company at
/// `ghe.com`, or a server the company runs itself.
pub fn api_of(server: &str) -> String {
    if is_run_by_github(server) {
        format!("https://api.{}", host_of(server))
    } else {
        format!("{server}/api/v3")
    }
}

/// What people call the GitHub at `server`: its address without the front.
pub fn host_of(server: &str) -> &str {
    server.trim_start_matches("https://")
}

fn is_run_by_github(server: &str) -> bool {
    server == GITHUB || server.ends_with(".ghe.com")
}

/// An app GitHub just made, with the key that signs in as it. GitHub shows the key once.
pub struct MadeApp {
    pub id: String,
    pub slug: String,
    /// The account it was made on.
    pub owner: String,
    /// Its own page there.
    pub page_url: String,
    pub private_key: String,
}

/// Where an app is installed.
pub struct Installation {
    pub id: String,
    /// The account or organization whose repositories it may use.
    pub account: String,
    /// `all` of them, or only the `selected` ones.
    pub repositories: String,
    /// Where the person changes that.
    pub manage_url: Option<String>,
}

/// Whether `owner` can be an account's name on GitHub.
pub fn is_login(owner: &str) -> bool {
    (1..=39).contains(&owner.len())
        && owner.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !owner.starts_with('-')
        && !owner.ends_with('-')
}

/// The page at `server` that makes an app from a manifest: for the person, or for `owner`.
pub fn new_app_url(server: &str, owner: Option<&str>, state: &str) -> String {
    match owner {
        Some(owner) => format!("{server}/organizations/{owner}/settings/apps/new?state={state}"),
        None => format!("{server}/settings/apps/new?state={state}"),
    }
}

/// The page of the app `slug` at `server`, which `named` is if it is one: the person is
/// sent there, so what the server says counts only in the two forms GitHub has.
pub(super) fn page_url(server: &str, slug: &str, named: Option<&str>) -> String {
    let [shared, own] = ["apps", "github-apps"].map(|place| format!("{server}/{place}/{slug}"));
    match named {
        Some(named) if named == shared => shared,
        Some(named) if named == own => own,
        _ if is_run_by_github(server) => shared,
        _ => own,
    }
}

/// What Tollgate asks GitHub for. `here` is the organization's address in this Tollgate,
/// where GitHub sends the person back to.
///
/// The app is private, so only the account that owns it can install it, and it may do
/// what Tollgate does and nothing else: no workflows, and no settings.
pub fn manifest(here: &str) -> Value {
    json!({
        // Names are unique across GitHub, and at most 34 characters.
        "name": format!("Tollgate {}", str::random(6).to_lowercase()),
        "url": "https://github.com/yousefkadah/tollgate",
        "description": "Reads the repositories you choose, and opens pull requests with changes you approved.",
        "public": false,
        "redirect_url": format!("{here}/github-app"),
        "setup_url": format!("{here}/github-installation"),
        "setup_on_update": true,
        // GitHub wants an address even for a webhook that is off. This one belongs to nobody.
        "hook_attributes": { "url": "https://example.com/", "active": false },
        "default_events": [],
        "default_permissions": {
            "contents": "write",
            "pull_requests": "write",
            "statuses": "write",
            "checks": "read",
            "actions": "read",
            "issues": "write",
        },
    })
}

/// Whether the GitHub at `server` answers at all. One that shows nobody anything who isn't
/// signed in does too.
pub async fn answers(server: &str) -> bool {
    let asked = client::base_url(api_of(server))
        .configure_transport(no_redirects)
        .timeout(10.seconds())
        .get("/meta");
    asked.await.is_ok()
}

/// What to tell someone whose browser reaches the GitHub at `server`, and whose Tollgate
/// doesn't.
pub fn out_of_reach(server: &str) -> String {
    format!(
        "Tollgate can't reach {} from the computer it runs on. Check that computer's connection, its VPN, and that it \
         trusts the server's certificate.",
        host_of(server)
    )
}

/// What the GitHub at `server` says about the app it made, for the code it gave. The code works
/// once, for an hour.
pub(super) async fn converted(server: &str, code: &str) -> Result<Value, String> {
    let response = client::base_url(api_of(server))
        .configure_transport(no_redirects)
        .timeout(30.seconds())
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .post("/app-manifests/{code}/conversions")
        .url_parameters([("code", code)])
        // Whoever has the code gets the app's key.
        .redact_url()
        .await
        .map_err(|_| out_of_reach(server))?;
    Ok(response
        .json()
        .ok()
        .filter(|_| response.successful())
        .unwrap_or_default())
}

/// Whether `slug` can be an app's name in GitHub's addresses.
pub(super) fn is_slug(slug: &str) -> bool {
    !slug.is_empty() && slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Exchanges the code of the GitHub at `server` for the app it made. `Err` says why there is
/// none. The app's other secrets are not kept, since nothing uses them.
pub async fn collect(server: &str, code: &str) -> Result<MadeApp, String> {
    let body = converted(server, code).await?;
    let text = |key: &str| body[key].as_str().unwrap_or_default().to_string();
    let owner = body["owner"]["login"].as_str().unwrap_or_default().to_string();
    let (id, slug, private_key) = (body["id"].as_u64(), text("slug"), text("pem"));
    // The slug becomes part of an address the person is sent to.
    match id {
        Some(id) if is_slug(&slug) && !owner.is_empty() && parse_key(&private_key).is_ok() => Ok(MadeApp {
            id: id.to_string(),
            page_url: page_url(server, &slug, body["html_url"].as_str()),
            slug,
            owner,
            private_key,
        }),
        _ => Err("GitHub did not hand over the app. Start again.".to_string()),
    }
}

/// Where the app is installed on `owner`, the account at `server` it was made on, asked as
/// the app itself.
pub async fn installation(
    server: &str,
    app_id: &str,
    owner: &str,
    private_key_pem: &str,
) -> laravel::Result<Option<Installation>> {
    let response = as_app(&api_of(server), app_id, private_key_pem)?
        .get("/app/installations")
        .await?;
    let found: Vec<Value> = expect_success(response, Provider::Github, "say where the app is installed")?.json()?;
    Ok(found.iter().find_map(|installation| {
        let suspended = !installation["suspended_at"].is_null();
        let account = installation["account"]["login"]
            .as_str()
            .filter(|account| connect::counts(owner, account, suspended))?;
        Some(Installation {
            id: installation["id"].as_u64()?.to_string(),
            account: account.to_string(),
            repositories: installation["repository_selection"].as_str()?.to_string(),
            manage_url: installation["html_url"]
                .as_str()
                .filter(|url| url.starts_with(&format!("{server}/")))
                .map(String::from),
        })
    }))
}

/// A request signed in as the app itself, rather than as one of its installations.
fn as_app(api_url: &str, app_id: &str, private_key_pem: &str) -> laravel::Result<PendingRequest> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    Ok(client::base_url(api_url)
        .timeout(30.seconds())
        .token(app_jwt(app_id, private_key_pem, now)?)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28"))
}

/// Accepts the PKCS#1 key GitHub hands out and the PKCS#8 form `openssl` converts it to.
fn parse_key(pem: &str) -> laravel::Result<RsaKeyPair> {
    let rejected = || laravel::Error::msg("the GitHub App private key is not an RSA key in PEM form");
    // Splitting on the dashes rather than on lines also reads a key pasted into a
    // single-line field, which drops the line breaks.
    let body: String = pem
        .split("-----")
        .filter(|part| !part.starts_with("BEGIN") && !part.starts_with("END"))
        .flat_map(|part| part.chars().filter(|c| !c.is_whitespace()))
        .collect();
    let der = STANDARD.decode(body).map_err(|_| rejected())?;
    let key = if pem.contains("BEGIN RSA PRIVATE KEY") {
        RsaKeyPair::from_der(&der)
    } else {
        RsaKeyPair::from_pkcs8(&der)
    };
    key.map_err(|_| rejected())
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::encoding::AsDer;
    use aws_lc_rs::rsa::KeySize;
    use aws_lc_rs::signature::{KeyPair, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};

    use super::*;

    #[test]
    fn the_app_token_is_signed_by_the_key_and_short_lived() {
        let key = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
        let der = AsDer::<aws_lc_rs::encoding::Pkcs8V1Der>::as_der(&key).unwrap();
        let pem = format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            STANDARD.encode(der.as_ref())
        );

        let jwt = app_jwt("12345", &pem, 1_800_000_000).unwrap();
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(
            claims,
            json!({ "iat": 1_799_999_940u64, "exp": 1_800_000_540u64, "iss": "12345" })
        );

        let signature = URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
        let public = UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, key.public_key().as_ref());
        public
            .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature)
            .unwrap();

        let pasted_on_one_line = pem.replace('\n', "");
        assert!(app_jwt("12345", &pasted_on_one_line, 1_800_000_000).is_ok());
    }

    #[test]
    fn a_key_that_is_not_rsa_is_refused() {
        assert!(
            app_jwt(
                "1",
                "-----BEGIN PRIVATE KEY-----\nbm90IGEga2V5\n-----END PRIVATE KEY-----",
                0
            )
            .is_err()
        );
        assert!(app_jwt("1", "not pem at all", 0).is_err());
    }
}
