//! Signing in as a GitHub App. A JWT signed with the App's private key, valid for under
//! ten minutes, buys an installation token that expires within the hour and reaches only
//! the repositories the App is installed on. The private key never leaves this process.
//!
//! The one-click connection has GitHub make that App itself, from a manifest.

use std::time::{SystemTime, UNIX_EPOCH};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use laravel::http::client::{self, PendingRequest};
use laravel::prelude::*;
use laravel::str;
use serde::Serialize;
use serde_json::{Value, json};
use tollgate_core::connect;

use super::{Connection, expect_success};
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

/// GitHub's own API. A GitHub Enterprise server has another.
pub const API: &str = "https://api.github.com";

/// An app GitHub just made, with the key that signs in as it. GitHub shows the key once.
pub struct MadeApp {
    pub id: String,
    pub slug: String,
    /// The account it was made on.
    pub owner: String,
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

/// GitHub's page that makes an app from a manifest: for the person, or for `owner`.
pub fn new_app_url(owner: Option<&str>, state: &str) -> String {
    match owner {
        Some(owner) => format!("https://github.com/organizations/{owner}/settings/apps/new?state={state}"),
        None => format!("https://github.com/settings/apps/new?state={state}"),
    }
}

/// The page where the person chooses the repositories an app may use.
pub fn install_url(slug: &str) -> String {
    format!("https://github.com/apps/{slug}/installations/new")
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
        "description": "Reads the repositories you choose, and opens draft pull requests with changes you approved.",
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
            "issues": "write",
        },
    })
}

/// Exchanges GitHub's code for the app it made. `None` when GitHub doesn't know the code:
/// it works once, for an hour. The app's other secrets are not kept, since nothing uses them.
pub async fn collect(code: &str) -> laravel::Result<Option<MadeApp>> {
    let response = client::base_url(API)
        .timeout(30.seconds())
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .post("/app-manifests/{code}/conversions")
        .url_parameters([("code", code)])
        .await?;
    if !response.successful() {
        return Ok(None);
    }
    let body: Value = response.json()?;
    let text = |key: &str| body[key].as_str().unwrap_or_default().to_string();
    let owner = body["owner"]["login"].as_str().unwrap_or_default().to_string();
    let (id, slug, private_key) = (body["id"].as_u64(), text("slug"), text("pem"));
    // The slug becomes part of an address the person is sent to.
    let readable = !slug.is_empty() && slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    Ok(match id {
        Some(id) if readable && !owner.is_empty() && parse_key(&private_key).is_ok() => Some(MadeApp {
            id: id.to_string(),
            slug,
            owner,
            private_key,
        }),
        _ => None,
    })
}

/// Where the app is installed on `owner`, the account it was made on, asked as the app
/// itself.
pub async fn installation(app_id: &str, owner: &str, private_key_pem: &str) -> laravel::Result<Option<Installation>> {
    let response = as_app(API, app_id, private_key_pem)?.get("/app/installations").await?;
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
                .filter(|url| url.starts_with("https://github.com/"))
                .map(String::from),
        })
    }))
}

/// A repository Tollgate may use.
#[derive(Clone, Debug, Serialize)]
pub struct Repository {
    /// Its path, such as `owner/name`.
    pub name: String,
    pub branch: String,
}

/// The repositories the connection reaches, up to a hundred, by name. An app lists what it
/// is installed on; a token, what its owner gave it.
pub async fn repositories(connection: &Connection) -> laravel::Result<Vec<Repository>> {
    let by_app = connection.as_app;
    let response = connection
        .api()
        .get(if by_app {
            "/installation/repositories"
        } else {
            "/user/repos"
        })
        .query([("per_page", "100")])
        .await?;
    let body: Value = expect_success(response, Provider::Github, "list the repositories")?.json()?;
    let listed = if by_app { &body["repositories"] } else { &body };
    let mut found: Vec<Repository> = listed
        .as_array()
        .into_iter()
        .flatten()
        .filter(|repository| repository["archived"] != true)
        .filter_map(|repository| {
            Some(Repository {
                name: repository["full_name"].as_str()?.to_string(),
                branch: repository["default_branch"].as_str()?.to_string(),
            })
        })
        .collect();
    found.sort_by_key(|repository| repository.name.to_lowercase());
    Ok(found)
}

/// What a repository holds, for whoever adds it as a project.
pub struct Contents {
    /// Its path as GitHub spells it.
    pub repo: String,
    pub branch: String,
    /// The files on that branch.
    pub files: Vec<String>,
    /// Whether that is all of them: GitHub lists only part of a very large repository.
    pub complete: bool,
}

/// Reads what the default branch of `repo` holds. `Err` says why it can't be read, for
/// whoever named it.
pub async fn contents(connection: &Connection, repo: &str) -> laravel::Result<Result<Contents, String>> {
    let Some((owner, name)) = repo.split_once('/') else {
        return Ok(Err("That isn't a repository's path. Use owner/name.".to_string()));
    };
    let get = |path: &str| {
        connection
            .api()
            .get(path)
            .url_parameters([("owner", owner), ("repo", name)])
    };
    let response = get("/repos/{owner}/{repo}").await?;
    if matches!(response.status().as_u16(), 403 | 404) {
        return Ok(Err(format!(
            "GitHub shows Tollgate no repository named {repo}. Check its name, or allow Tollgate to use it on GitHub."
        )));
    }
    let about: Value = expect_success(response, Provider::Github, "show the repository")?.json()?;
    let response = get("/repos/{owner}/{repo}/git/trees/HEAD")
        .query([("recursive", "1")])
        .await?;
    if response.status().as_u16() == 409 {
        return Ok(Err(
            "The repository has no commits yet. Tollgate works from what is committed.".to_string(),
        ));
    }
    let tree: Value = expect_success(response, Provider::Github, "list the repository's files")?.json()?;
    Ok(Ok(Contents {
        repo: about["full_name"].as_str().unwrap_or(repo).to_string(),
        branch: about["default_branch"].as_str().unwrap_or("main").to_string(),
        files: tree["tree"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|entry| entry["type"] == "blob")
            .filter_map(|entry| Some(entry["path"].as_str()?.to_string()))
            .collect(),
        complete: tree["truncated"] == false,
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
