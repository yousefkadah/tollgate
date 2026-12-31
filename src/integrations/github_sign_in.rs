//! Signing in with an account at GitHub, through an app the company's organization has there
//! (<https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/generating-a-user-access-token-for-a-github-app>,
//! December 2026).
//!
//! GitHub makes that app itself, from a manifest, and hands over its secret, so nobody copies
//! anything. It may read who is in the organization and which address someone has, and nothing
//! else. The word that says who someone is, a token of theirs, is given back once it was read;
//! whether it counts is the trust core's decision (`tollgate_core::github::accept`).

use laravel::http::client::{self, PendingRequest, Response};
use laravel::prelude::*;
use laravel::str;
use serde_json::{Value, json};
use tollgate_core::github::{Place, Said};
use tollgate_core::ticket;

use crate::integrations::github_app::{self, GITHUB};
use crate::integrations::{is_address, no_redirects, sign_in};
use crate::models::SignInApp;

/// Where GitHub sends people back to.
pub const CALLBACK_PATH: &str = "/auth/github/callback";

/// Where GitHub sends whoever put the app on the organization.
pub const INSTALLED_PATH: &str = "/people/github/installed";

/// What Tollgate asks GitHub for. `made` is the page GitHub sends the person back to with it,
/// `installed` the one after they put it on the organization, and `back` where it sends whoever
/// signs in.
///
/// The app is private, so only members of the organization that owns it can sign in with it.
pub fn manifest(made: &str, installed: &str, back: &str) -> Value {
    json!({
        // Names are unique across GitHub, and at most 34 characters.
        "name": format!("Tollgate sign-in {}", str::random(6).to_lowercase()),
        "url": "https://github.com/yousefkadah/tollgate",
        "description": "Lets the members of this organization sign in to Tollgate. It reads no repository.",
        "public": false,
        "redirect_url": made,
        "setup_url": installed,
        "callback_urls": [back],
        // GitHub wants an address even for a webhook that is off. This one belongs to nobody.
        "hook_attributes": { "url": "https://example.com/", "active": false },
        "default_events": [],
        "default_permissions": { "members": "read", "emails": "read" },
    })
}

/// What GitHub knows about a name.
pub enum Named {
    /// An organization, with its number.
    Organization(u64),
    /// Somebody's own account.
    Person,
    Nobody,
    /// GitHub didn't say.
    Unclear,
}

pub async fn named(login: &str) -> Named {
    let Ok(answer) = github(None)
        .get("/users/{login}")
        .url_parameters([("login", login)])
        .await
    else {
        return Named::Unclear;
    };
    if answer.status().as_u16() == 404 {
        return Named::Nobody;
    }
    let said: Value = read(&answer);
    match (said["type"].as_str(), said["id"].as_u64()) {
        (Some("Organization"), Some(number)) => Named::Organization(number),
        (Some("User"), _) => Named::Person,
        _ => Named::Unclear,
    }
}

/// An app GitHub made for an organization, with the secret it knows Tollgate by.
pub struct MadeApp {
    /// The organization's number, and its name.
    pub organization: u64,
    pub login: String,
    pub client_id: String,
    pub client_secret: String,
    pub page_url: String,
}

/// Exchanges the code GitHub gave for the app it made, or says why there is none. The app's
/// private key is not kept: nothing here needs it.
pub async fn collect(code: &str) -> Result<MadeApp, String> {
    let made = github_app::converted(GITHUB, code).await?;
    let text = |key: &str| made[key].as_str().unwrap_or_default().to_string();
    let owner = &made["owner"];
    if owner["type"] == "User" {
        return Err("GitHub made the app for a person. Give the name of your company's organization.".to_string());
    }
    let (slug, client_id, client_secret) = (text("slug"), text("client_id"), text("client_secret"));
    match (owner["id"].as_u64(), owner["login"].as_str()) {
        (Some(organization), Some(login))
            if organization > 0
                && github_app::is_login(login)
                && github_app::is_slug(&slug)
                && is_plain(&client_id)
                && is_plain(&client_secret) =>
        {
            Ok(MadeApp {
                organization,
                login: login.to_string(),
                page_url: github_app::page_url(GITHUB, &slug, made["html_url"].as_str()),
                client_id,
                client_secret,
            })
        }
        _ => Err("GitHub did not hand over the app. Start again.".to_string()),
    }
}

/// Whether `text` can be one of the app's own names, which GitHub makes of letters and digits.
fn is_plain(text: &str) -> bool {
    (1..=100).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// The page that puts an app on the organization that owns it, given the app's own page.
pub fn install_page(app: &str) -> String {
    format!("{app}/installations/new")
}

/// Where someone signs in to `app`. `choose` lets them pick one of several accounts, rather
/// than taking the one their browser is signed in with.
pub fn authorize_url(app: &SignInApp, back: &str, state: &str, verifier: &str, choose: bool) -> String {
    let challenge = sign_in::challenge(verifier);
    let mut query = vec![
        ("client_id", app.client_id.as_str()),
        ("redirect_uri", back),
        ("state", state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        // Whoever has no account yet isn't in the organization either.
        ("allow_signup", "false"),
    ];
    if choose {
        query.push(("prompt", "select_account"));
    }
    sign_in::address(&format!("{GITHUB}/login/oauth/authorize"), query)
}

/// Whoever signed in there, as GitHub tells it.
pub struct Profile {
    pub said: Said,
    pub login: String,
    pub name: String,
    /// Their main address, which GitHub has made sure is theirs.
    pub address: Option<String>,
    /// What the organization is called there now, if that changed.
    pub renamed: Option<String>,
}

/// Who `code` stands for, or what to tell them. `verifier` shows that the same browser asked.
pub async fn who(app: &SignInApp, code: &str, verifier: &str) -> Result<Profile, String> {
    let token = exchange(app, code, verifier).await?;
    let profile = profile(app, &token).await;
    if let Err(error) = give_back(app, &token).await {
        // It ends by itself within hours.
        tracing::warn!(%error, "a token from a sign-in at GitHub could not be given back");
    }
    profile
}

/// The token GitHub gives for `code`.
async fn exchange(app: &SignInApp, code: &str, verifier: &str) -> Result<String, String> {
    let secret = app.client_secret.as_ref().ok_or(NO_SECRET)?.to_string();
    let answer = sign_in::request(&format!("{GITHUB}/login/oauth/access_token"))
        .form([
            ("client_id", app.client_id.as_str()),
            ("client_secret", secret.as_str()),
            ("code", code),
            ("redirect_uri", app.address.as_deref().unwrap_or_default()),
            ("code_verifier", verifier),
        ])
        .await
        .map_err(|_| SILENT.to_string())?;
    let said: Value = read(&answer);
    if let Some(token) = said["access_token"].as_str().filter(|token| !token.is_empty()) {
        return Ok(token.to_string());
    }
    // GitHub answers a refusal like a success, with the reason inside.
    Err(match said["error"].as_str() {
        Some("incorrect_client_credentials") => NO_SECRET.to_string(),
        Some("redirect_uri_mismatch") => ELSEWHERE.to_string(),
        Some(_) => "GitHub didn't sign you in. Start again.".to_string(),
        None => SILENT.to_string(),
    })
}

async fn profile(app: &SignInApp, token: &str) -> Result<Profile, String> {
    let person = ask(token, "/user", None).await?;
    let (Some(number), Some(login)) = (
        person["id"].as_u64(),
        person["login"].as_str().filter(|login| is_person(login)),
    ) else {
        return Err("GitHub didn't say who signed in.".to_string());
    };
    // An organization keeps its number when it is renamed, and somebody else can take the old
    // name. So what it is called now comes first.
    let named = name_of(app.company_number(), token).await;
    let place = place(named.as_deref().unwrap_or(&app.named), token).await?;
    let addresses = ask(token, "/user/emails", None).await?;
    let address = addresses
        .as_array()
        .into_iter()
        .flatten()
        .filter(|one| one["primary"] == true && one["verified"] == true)
        .find_map(|one| one["email"].as_str())
        .map(|address| address.trim().to_lowercase())
        .filter(|address| is_address(address));
    Ok(Profile {
        said: Said { person: number, place },
        name: ticket::headline(person["name"].as_str().unwrap_or_default(), 120).unwrap_or_else(|| login.to_string()),
        login: login.to_string(),
        address,
        renamed: named.filter(|name| *name != app.named),
    })
}

/// Whether `login` can be what a person is called. Accounts a company manages itself end in an
/// underscore and its short name, and some old ones in a hyphen.
fn is_person(login: &str) -> bool {
    (1..=100).contains(&login.len())
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// What the organization with this number is called now.
async fn name_of(number: u64, token: &str) -> Option<String> {
    let said = read(&get(token, &format!("/user/{number}"), None).await.ok()?);
    let name = said["login"].as_str().filter(|name| github_app::is_login(name))?;
    (said["type"] == "Organization" && said["id"] == number).then(|| name.to_string())
}

/// The person's place in the organization `named` so, as GitHub sees it now.
async fn place(named: &str, token: &str) -> Result<Option<Place>, String> {
    let answer = get(token, "/user/memberships/orgs/{org}", Some(named)).await?;
    if answer.status().as_u16() == 404 {
        return Ok(None);
    }
    if answer.header("x-github-sso").is_some() {
        return Err(format!(
            "{named} asks its people to sign in at your company first. Open github.com/{named} once, then try again."
        ));
    }
    if answer.status().as_u16() == 403 {
        return Err(format!(
            "GitHub doesn't let Tollgate see who is in {named}. Whoever looks after it there has to install the app on it."
        ));
    }
    if !answer.successful() {
        return Err(SILENT.to_string());
    }
    let said: Value = read(&answer);
    Ok(said["organization"]["id"].as_u64().map(|organization| Place {
        person: said["user"]["id"].as_u64(),
        organization,
        member: matches!(said["role"].as_str(), Some("admin" | "member")),
        active: said["state"] == "active",
    }))
}

/// Ends the token, which was only for finding out who someone is.
async fn give_back(app: &SignInApp, token: &str) -> laravel::Result<()> {
    let secret = app.client_secret.as_ref().map(|secret| secret.to_string());
    let secret = secret.unwrap_or_default();
    let answer = github(None)
        .basic_auth(&app.client_id, &secret)
        .json(json!({ "access_token": token }))
        .delete("/applications/{app}/token")
        .url_parameters([("app", app.client_id.as_str())])
        .await?;
    if answer.successful() {
        return Ok(());
    }
    Err(laravel::Error::msg(format!("GitHub answered {}", answer.status())))
}

const SILENT: &str = "GitHub didn't answer. Try again in a moment.";
const NO_SECRET: &str =
    "GitHub doesn't know this Tollgate's app anymore. Someone in charge makes a new one on the People page.";
const ELSEWHERE: &str = "The app at GitHub was made for another address than this Tollgate has now. Someone in charge \
                         makes a new one on the People page. If nobody gets in anymore, whoever runs Tollgate gives one \
                         of them a password: tollgate:reset-password <email> --without-github.";

async fn ask(token: &str, page: &str, org: Option<&str>) -> Result<Value, String> {
    let answer = get(token, page, org).await?;
    if !answer.successful() {
        return Err(format!(
            "GitHub answered {} when asked who you are.",
            answer.status().as_u16()
        ));
    }
    Ok(read(&answer))
}

async fn get(token: &str, page: &str, org: Option<&str>) -> Result<Response, String> {
    github(Some(token))
        .get(page)
        .url_parameters([("org", org.unwrap_or_default())])
        .await
        .map_err(|_| SILENT.to_string())
}

fn read(answer: &Response) -> Value {
    answer.json().unwrap_or_default()
}

/// What went wrong at GitHub, in words of our own. What it says comes through the person's
/// browser, so none of its text is repeated.
pub fn problem(error: &str) -> String {
    match error {
        "access_denied" => "You didn't allow it at GitHub, so nothing changed.",
        "redirect_uri_mismatch" => ELSEWHERE,
        "application_suspended" => "The app is suspended at GitHub. Whoever looks after it there can allow it again.",
        _ => "GitHub didn't sign you in. Try again.",
    }
    .to_string()
}

fn github(token: Option<&str>) -> PendingRequest {
    let request = client::base_url(github_app::api_of(GITHUB))
        .configure_transport(no_redirects)
        .timeout(15.seconds())
        .user_agent("Tollgate")
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28");
    match token {
        Some(token) => request.token(token),
        None => request,
    }
}
