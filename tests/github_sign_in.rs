//! Acceptance: a company's people come in with their account at GitHub, beside or instead of the
//! company's Microsoft (`tests/microsoft.rs`, whose rules hold here too). GitHub makes the app for
//! it, so nobody copies anything. Only an active member of the company's own organization counts,
//! asked of GitHub at every sign-in, and nothing GitHub gave for that is kept.

mod common;

use std::sync::{Arc, Mutex};

use app::models::{
    Arrival, Door, Integration, Membership, Organization, OrganizationEvent, Provider, Role, SignInApp, User,
};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use tollgate_core::hash::sha256;

use common::{member, unique_dir};

const COMPANY: u64 = 4_710_001;
const CLIENT: &str = "Iv23liSignIn";
const SECRET: &str = "a-secret-of-the-app";
const BACK: &str = "http://localhost/auth/github/callback";

/// An account at GitHub.
#[derive(Clone, Copy)]
struct Person {
    id: u64,
    login: &'static str,
    name: Option<&'static str>,
    address: &'static str,
}

const ADA: Person = Person {
    id: 101,
    login: "ada",
    name: Some("Ada Lovelace"),
    address: "ada@acme.test",
};
const GRACE: Person = Person {
    id: 102,
    login: "grace-h",
    name: Some("Grace Hopper"),
    address: "grace@acme.test",
};

impl Person {
    async fn account(&self) -> laravel::Result<Option<User>> {
        let identity = format!("github.com/{COMPANY}/{}", self.id);
        User::first_where(User::provider.eq("github") & User::provider_id.eq(identity)).await
    }
}

/// What GitHub knows.
struct World {
    /// The organization's number and what it is called now.
    organization: (u64, &'static str),
    /// What GitHub answers about an organization that took the name it had before.
    taken: Option<u16>,
    /// Who is in it, and whether they said yes to that.
    members: Vec<(u64, &'static str)>,
    /// What everyone in it is.
    role: &'static str,
    /// Whether the app is on the organization.
    installed: bool,
    /// Which app of the company's this is, counted up.
    made: u32,
    /// Whoever is about to sign in, with what their browser was sent there with.
    person: Person,
    challenge: String,
    confirmed: bool,
    /// The tokens that work.
    tokens: Vec<String>,
}

struct Github {
    world: Arc<Mutex<World>>,
    http: HttpFake,
}

impl Github {
    fn new() -> Github {
        let world = Arc::new(Mutex::new(World {
            organization: (COMPANY, "acme"),
            taken: None,
            role: "member",
            members: vec![(ADA.id, "active"), (GRACE.id, "active")],
            installed: true,
            made: 0,
            person: ADA,
            challenge: String::new(),
            confirmed: true,
            tokens: Vec::new(),
        }));
        let answers = |work: fn(&Request, &mut World) -> (u16, Value)| {
            let world = world.clone();
            move |request: &Request| {
                let (status, body) = work(request, &mut world.lock().unwrap());
                client::response().status(status).json(body)
            }
        };
        let http = client::fake()
            .with("api.github.com/users/*", answers(names))
            .with("api.github.com/app-manifests/*", answers(makes))
            .with("github.com/login/oauth/access_token", answers(exchanges))
            .with("api.github.com/applications/*", answers(takes_back))
            .with("api.github.com/user*", answers(tells))
            .prevent_stray_requests();
        Github { world, http }
    }

    fn set(&self, change: impl FnOnce(&mut World)) {
        change(&mut self.world.lock().unwrap());
    }

    /// `person` allows it at GitHub, and their browser comes back.
    async fn signs_in(&self, app: &Application, begun: &TestResponse, person: &Person) -> TestResponse {
        let sent = asked(begun);
        self.set(|world| {
            world.person = *person;
            world.challenge = sent["code_challenge"].clone();
        });
        self.comes_back(app, begun, &format!("code=the-code&state={}", sent["state"]))
            .await
    }

    async fn comes_back(&self, app: &Application, begun: &TestResponse, query: &str) -> TestResponse {
        app.get(format!("/auth/github/callback?{query}"))
            .with_cookies_from(begun)
            .await
    }

    /// The whole way of someone who presses the button on the login page.
    async fn guest(&self, app: &Application, person: &Person) -> TestResponse {
        let begun = app.get("/auth/github/redirect").await;
        self.signs_in(app, &begun, person).await
    }

    /// Someone in charge has GitHub make the app, puts it on the organization and tries it.
    async fn set_up(&self, app: &Application, organization: &Organization, by: &User, person: &Person) -> TestResponse {
        let there = logs_in(app, by).await;
        let started = start(app, organization, &there, "acme").await;
        started.assert_ok();
        app.get(made_at(organization, &started, "the-code"))
            .with_cookies_from(&there)
            .await
            .assert_redirect();
        self.tries(app, &there, person).await
    }

    /// GitHub sends whoever put the app on the organization back, and they allow it once.
    async fn tries(&self, app: &Application, there: &TestResponse, person: &Person) -> TestResponse {
        let next = app
            .get("/people/github/installed?installation_id=666&setup_action=install")
            .with_cookies_from(there)
            .await;
        let begun = app.get(location(&next)).with_cookies_from(there).await;
        self.signs_in(app, &begun, person).await
    }

    /// Someone who is signed in shows which account at GitHub is theirs.
    async fn shows(&self, app: &Application, user: &User, person: &Person) -> TestResponse {
        let begun = app
            .get("/you/github")
            .with_cookies_from(&logs_in(app, user).await)
            .await;
        self.signs_in(app, &begun, person).await
    }
}

fn names(request: &Request, world: &mut World) -> (u16, Value) {
    match request.url().rsplit('/').next().unwrap() {
        "somebody" => (200, json!({ "id": 7, "login": "somebody", "type": "User" })),
        "other" => (200, json!({ "id": 8, "login": "other", "type": "Organization" })),
        name if name.eq_ignore_ascii_case(world.organization.1) => (
            200,
            json!({ "id": world.organization.0, "login": world.organization.1, "type": "Organization" }),
        ),
        _ => (404, json!({ "message": "Not Found" })),
    }
}

fn makes(request: &Request, world: &mut World) -> (u16, Value) {
    let owner = match request.url() {
        url if url.contains("/the-code/") => json!({ "id": COMPANY, "login": "acme", "type": "Organization" }),
        url if url.contains("/for-another/") => json!({ "id": 8, "login": "other", "type": "Organization" }),
        url if url.contains("/for-somebody/") => json!({ "id": 7, "login": "acme", "type": "User" }),
        _ => return (404, json!({ "message": "secret-in-a-body" })),
    };
    world.made += 1;
    (
        201,
        json!({
            "id": 12345,
            "slug": format!("tollgate-sign-in-{}", world.made),
            "pem": "a-key-never-kept",
            "client_id": format!("{CLIENT}{}", world.made),
            "client_secret": SECRET,
            "webhook_secret": "a-webhook-secret-never-kept",
            "html_url": format!("https://github.com/apps/tollgate-sign-in-{}", world.made),
            "owner": owner,
        }),
    )
}

/// Whoever has the code, but not what the person's browser was sent there with, gets nothing.
fn exchanges(request: &Request, world: &mut World) -> (u16, Value) {
    let given = app::integrations::chatgpt::query(&format!("?{}", String::from_utf8_lossy(request.body())));
    let challenge = URL_SAFE_NO_PAD.encode(sha256(given["code_verifier"].as_bytes()).0);
    if !given["client_id"].starts_with(CLIENT) || given["client_secret"] != SECRET {
        return (200, json!({ "error": "incorrect_client_credentials" }));
    }
    if given["code"] != "the-code" || challenge != world.challenge || given["redirect_uri"] != BACK {
        return (
            200,
            json!({ "error": "bad_verification_code", "error_description": "secret-in-a-body" }),
        );
    }
    let token = format!("ghu_{}", world.tokens.len());
    world.tokens.push(token.clone());
    (200, json!({ "access_token": token, "token_type": "bearer" }))
}

fn takes_back(request: &Request, world: &mut World) -> (u16, Value) {
    let given: Value = serde_json::from_slice(request.body()).unwrap();
    assert_eq!(request.method().as_str(), "DELETE");
    assert!(request.headers().contains_key("authorization"));
    world.tokens.retain(|token| given["access_token"] != *token);
    (204, Value::Null)
}

fn tells(request: &Request, world: &mut World) -> (u16, Value) {
    let known = world
        .tokens
        .iter()
        .any(|token| request.has_header("authorization", &format!("Bearer {token}")));
    if !known {
        return (401, json!({ "message": "Bad credentials" }));
    }
    let person = world.person;
    let (number, name) = world.organization;
    match request.url().split_once("api.github.com").unwrap().1 {
        "/user" => (
            200,
            json!({ "id": person.id, "login": person.login, "name": person.name, "email": "public@elsewhere.test" }),
        ),
        "/user/emails" => (
            200,
            json!([
                { "email": "old@elsewhere.test", "primary": false, "verified": true },
                { "email": person.address, "primary": true, "verified": world.confirmed },
            ]),
        ),
        path if path == format!("/user/{number}") => {
            (200, json!({ "id": number, "login": name, "type": "Organization" }))
        }
        path if path == format!("/user/memberships/orgs/{name}") => {
            if !world.installed {
                return (403, json!({ "message": "Resource not accessible by integration" }));
            }
            match world.members.iter().find(|(id, _)| *id == person.id) {
                Some((id, state)) => (
                    200,
                    json!({
                        "state": state,
                        "role": world.role,
                        "organization": { "id": number, "login": name },
                        "user": { "id": id, "login": person.login },
                    }),
                ),
                None => (404, json!({ "message": "Not Found" })),
            }
        }
        "/user/memberships/orgs/acme" => match world.taken {
            Some(200) => (
                200,
                json!({
                    "state": "active",
                    "role": "member",
                    "organization": { "id": 8, "login": "acme" },
                    "user": { "id": person.id, "login": person.login },
                }),
            ),
            status => (status.unwrap_or(404), json!({ "message": "No" })),
        },
        _ => (404, json!({ "message": "Not Found" })),
    }
}

async fn logs_in(app: &Application, user: &User) -> TestResponse {
    let there = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    there.assert_authenticated_as(user);
    there
}

fn location(response: &TestResponse) -> String {
    match response.header("location") {
        Some(address) => address.to_string(),
        None => panic!(
            "it leads nowhere: {}",
            response.text().chars().take(600).collect::<String>()
        ),
    }
}

/// What the browser takes to GitHub.
fn asked(begun: &TestResponse) -> std::collections::HashMap<String, String> {
    app::integrations::chatgpt::query(&location(begun))
}

fn problem(response: &TestResponse) -> String {
    let said = std::cell::RefCell::new(String::new());
    response.assert_session_where("problem", |problem: String| {
        *said.borrow_mut() = problem;
        true
    });
    said.into_inner()
}

async fn acme() -> laravel::Result<(Organization, User)> {
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    Ok((organization, chief))
}

fn path(organization: &Organization) -> String {
    format!("/organizations/{}/github-sign-in", organization.id)
}

/// Presses the button that has GitHub make the app.
async fn start(app: &Application, organization: &Organization, there: &TestResponse, login: &str) -> TestResponse {
    app.post(path(organization))
        .with_cookies_from(there)
        .json(json!({ "login": login }))
        .await
}

/// Where GitHub sends the browser once it made the app.
fn made_at(organization: &Organization, started: &TestResponse, code: &str) -> String {
    let answer = started.json();
    let state = answer["url"].as_str().unwrap().split_once("?state=").unwrap().1;
    format!("{}?code={code}&state={state}", path(organization))
}

/// An organization whose chief engineer set it up and tried it with an account of their own.
async fn works(app: &Application, github: &Github) -> laravel::Result<(Organization, User)> {
    let (organization, chief) = acme().await?;
    github
        .set_up(app, &organization, &chief, &ADA)
        .await
        .assert_redirect_to("/people/github");
    Ok((organization, chief))
}

async fn kept(in_force: bool) -> laravel::Result<Option<SignInApp>> {
    SignInApp::first_where(SignInApp::door.eq(Door::Github) & SignInApp::in_force.eq(in_force)).await
}

/// Tollgate works with the repositories of `account`.
async fn connected(organization: &Organization, account: &str) -> laravel::Result<()> {
    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({ "app_id": "1", "installation_id": "9", "account": account }),
        token: "a-key",
    })
    .await?;
    Ok(())
}

async fn arrival(person: &Person) -> laravel::Result<Arrival> {
    Ok(Arrival::first_where(Arrival::email.eq(person.address))
        .await?
        .expect("they wait"))
}

async fn give(app: &Application, by: &User, arrival: u64, role: &str) -> TestResponse {
    app.post(format!("/arrivals/{arrival}/membership"))
        .acting_as(by)
        .form([("role", role)])
        .await
}

async fn connect(app: &Application, shown: &TestResponse) -> TestResponse {
    app.post("/you/github")
        .with_cookies_from(shown)
        .form([("current_password", "password")])
        .await
}

fn offered(login: &TestResponse, github: bool) {
    let doors = if github { json!(["github"]) } else { json!([]) };
    login.assert_ok().assert_inertia().equals("doors", doors);
}

#[laravel::test(app = common::app)]
async fn github_makes_the_app_and_nobody_copies_anything(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let (organization, chief) = acme().await?;
    connected(&organization, "acme").await?;
    let there = logs_in(&app, &chief).await;
    app.get("/people/github")
        .with_cookies_from(&there)
        .await
        .assert_ok()
        .assert_inertia()
        .component("People/GitHub")
        .equals("way.on", Value::Null)
        .equals("way.asked", Value::Null)
        .equals("suggested", "acme");
    app.get("/auth/github/redirect").await.assert_not_found();

    let started = start(&app, &organization, &there, " Acme ").await;
    started.assert_ok();
    let answer = started.json();
    let url = answer["url"].as_str().unwrap();
    assert!(
        url.starts_with("https://github.com/organizations/Acme/settings/apps/new?state="),
        "{url}"
    );
    let manifest: Value = serde_json::from_str(answer["manifest"].as_str().unwrap())?;
    assert_eq!(manifest["public"], json!(false), "only for their own members");
    assert_eq!(
        manifest["default_permissions"],
        json!({ "members": "read", "emails": "read" }),
        "who is in the organization and their address, and no code"
    );
    assert_eq!(manifest["hook_attributes"]["active"], json!(false));
    assert_eq!(manifest["callback_urls"], json!([BACK]));
    assert_eq!(
        manifest["redirect_url"],
        json!(format!("http://localhost{}", path(&organization)))
    );
    assert_eq!(manifest["setup_url"], json!("http://localhost/people/github/installed"));
    assert!(manifest["name"].as_str().unwrap().len() <= 34);

    let made = app
        .get(made_at(&organization, &started, "the-code"))
        .with_cookies_from(&there)
        .await;
    made.assert_redirect_to("https://github.com/apps/tollgate-sign-in-1/installations/new");
    let asked_for = kept(false).await?.expect("it is kept");
    assert_eq!(
        (asked_for.company.as_str(), asked_for.named.as_str()),
        ("4710001", "acme")
    );
    let stored: Option<String> = laravel::db::table("sign_in_apps").value("client_secret").await?;
    assert!(!stored.unwrap().contains(SECRET), "encrypted at rest");
    // Nobody is offered a button that may not work.
    offered(&app.get("/login").await, false);
    app.get("/auth/github/redirect").await.assert_not_found();
    app.get("/people/github")
        .with_cookies_from(&there)
        .await
        .assert_dont_see(SECRET)
        .assert_dont_see("never-kept")
        .assert_inertia()
        .equals("way.asked.app_id", "Iv23liSignIn1")
        .equals("way.asked.tried", false)
        .equals("moved", false)
        .equals(
            "install",
            "https://github.com/apps/tollgate-sign-in-1/installations/new",
        );

    // Back from there the try begins by itself. The address says nothing that counts.
    let next = app
        .get("/people/github/installed?installation_id=666&setup_action=install")
        .with_cookies_from(&there)
        .await;
    next.assert_redirect_to("/you/github?from=setup");
    let begun = app.get(location(&next)).with_cookies_from(&there).await;
    assert!(location(&begun).starts_with("https://github.com/login/oauth/authorize?"));
    let sent = asked(&begun);
    assert_eq!(sent["client_id"], "Iv23liSignIn1");
    assert_eq!(sent["redirect_uri"], BACK);
    assert_eq!(sent["code_challenge_method"], "S256");
    assert!(sent["state"].len() >= 32);
    assert!(!sent.contains_key("prompt"), "they are signed in there already");
    let back = github.signs_in(&app, &begun, &ADA).await;
    back.assert_redirect_to("/people/github")
        .assert_authenticated_as(&chief)
        .assert_session_has("status", "It works. GitHub says you are @ada.");
    app.get("/people/github")
        .with_cookies_from(&back)
        .await
        .assert_inertia()
        .equals("way.on.named", "acme")
        .equals("way.asked", Value::Null)
        .equals("way.account.proven.login", "ada")
        .equals("way.account.proven.email", ADA.address);
    offered(&app.get("/login").await, true);
    assert!(
        github.world.lock().unwrap().tokens.is_empty(),
        "what GitHub gave is given back"
    );
    github
        .http
        .assert_not_sent(|request| request.url().contains("666") || request.url().contains("/repos"));

    let events = OrganizationEvent::query()
        .filter(OrganizationEvent::organization_id.eq(organization.id))
        .order_by(OrganizationEvent::seq.asc())
        .get()
        .await?;
    let kinds: Vec<&str> = events.iter().map(|event| event.kind.as_str()).collect();
    assert_eq!(kinds, ["sign_in.set_up", "sign_in.works"]);
    assert!(events.iter().all(|event| !event.payload.contains(SECRET)));
    app::actions::journal::verify_organization(organization.id).await?;
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_an_organization_github_knows_can_be_asked_for(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let (organization, chief) = acme().await?;
    let there = logs_in(&app, &chief).await;
    for login in ["", "nobody", "somebody", "acme/../x", "https://github.com/acme"] {
        start(&app, &organization, &there, login)
            .await
            .assert_invalid(&["login"]);
    }
    let engineer = member(&organization, Role::Engineer).await?;
    let theirs = logs_in(&app, &engineer).await;
    start(&app, &organization, &theirs, "acme").await.assert_forbidden();
    app.get("/people/github")
        .with_cookies_from(&theirs)
        .await
        .assert_forbidden();

    // GitHub's answer counts only for whoever asked, once, and for the organization they named.
    let started = start(&app, &organization, &there, "acme").await;
    app.get(made_at(&organization, &started, "the-code"))
        .with_cookies_from(&theirs)
        .await
        .assert_forbidden();
    app.get(format!("{}?code=the-code&state=another", path(&organization)))
        .with_cookies_from(&there)
        .await
        .assert_redirect_to("/people/github")
        .assert_session_present("problem");
    for code in ["for-another", "for-somebody", "unknown"] {
        let started = start(&app, &organization, &there, "acme").await;
        let made = app
            .get(made_at(&organization, &started, code))
            .with_cookies_from(&there)
            .await;
        made.assert_redirect_to("/people/github");
        let said = problem(&made);
        assert!(!said.contains("secret-in-a-body"), "{said}");
        app.get(made_at(&organization, &started, "the-code"))
            .with_cookies_from(&there)
            .await
            .assert_redirect_to("/people/github");
    }
    assert!(SignInApp::query().first().await?.is_none());

    // Another company's takes the place of this one only once this one is off.
    github.set_up(&app, &organization, &chief, &ADA).await;
    update!(SignInApp::query() { in_force: true }).await?;
    start(&app, &organization, &there, "other")
        .await
        .assert_invalid(&["login"]);
    // And no other organization here gets the same button.
    let second = Organization::factory().create().await?;
    let other_chief = member(&second, Role::ChiefEngineer).await?;
    let elsewhere = logs_in(&app, &other_chief).await;
    start(&app, &second, &elsewhere, "other")
        .await
        .assert_invalid(&["login"]);
    app.get("/people/github")
        .with_cookies_from(&elsewhere)
        .await
        .assert_dont_see("acme")
        .assert_inertia()
        .equals("way.elsewhere", true)
        .equals("way.on", Value::Null);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn someone_new_waits_for_a_role_and_then_the_button_is_enough(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let (organization, chief) = works(&app, &github).await?;
    let arrived = github.guest(&app, &GRACE).await;
    arrived.assert_redirect_to("/welcome").assert_guest();
    app.get("/welcome")
        .with_cookies_from(&arrived)
        .await
        .assert_inertia()
        .equals("state", "waits")
        .equals("door", "github")
        .equals("person.login", GRACE.login)
        .equals("person.email", GRACE.address);
    app.get("/dashboard")
        .with_cookies_from(&arrived)
        .await
        .assert_redirect_to("/login");
    let waiting = arrival(&GRACE).await?;
    app.get("/people")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("organizations.0.doors.github", "on")
        .equals("organizations.0.arrivals.0.door", "github")
        .equals("organizations.0.arrivals.0.login", GRACE.login)
        .equals("organizations.0.arrivals.0.name", "Grace Hopper");

    give(&app, &chief, waiting.id, "engineer").await.assert_redirect();
    app.post("/welcome")
        .with_cookies_from(&arrived)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated();
    let grace = GRACE.account().await?.expect("they have an account");
    assert_eq!(
        Membership::role_of(organization.id, grace.id).await?,
        Some(Role::Engineer)
    );
    assert!(grace.password.is_none());
    // Another name there is the same person.
    let renamed = Person {
        login: "ghopper",
        ..GRACE
    };
    github
        .guest(&app, &renamed)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&grace);
    // And whoever takes the name that became free is somebody else.
    github.set(|world| world.members.push((900, "active")));
    let taker = Person {
        id: 900,
        address: "taker@acme.test",
        ..GRACE
    };
    github
        .guest(&app, &taker)
        .await
        .assert_redirect_to("/welcome")
        .assert_guest();
    Ok(())
}

/// An app somebody allowed once stays allowed at GitHub. So it is asked every time whether they
/// are still in.
#[laravel::test(app = common::app)]
async fn only_an_active_member_of_the_companys_own_organization_comes_in(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let (_, chief) = works(&app, &github).await?;
    let arrived = github.guest(&app, &GRACE).await;
    give(&app, &chief, arrival(&GRACE).await?.id, "engineer").await;
    app.post("/welcome").with_cookies_from(&arrived).await;
    let grace = GRACE.account().await?.expect("they have an account");

    let refused = async |person: &Person, words: &str| {
        let back = github.guest(&app, person).await;
        back.assert_redirect_to("/login").assert_guest();
        let said = problem(&back);
        assert!(said.contains(words), "{said}");
    };
    github.set(|world| world.members = vec![(ADA.id, "active"), (GRACE.id, "pending")]);
    refused(&GRACE, "invited you").await;
    github.set(|world| world.members = vec![(ADA.id, "active")]);
    refused(&GRACE, "isn't a member").await;
    let stranger = Person {
        id: 666,
        login: "stranger",
        name: None,
        address: "stranger@elsewhere.test",
    };
    refused(&stranger, "isn't a member").await;
    // Somebody outside who only sees the bills.
    github.set(|world| {
        world.members = vec![(ADA.id, "active"), (GRACE.id, "active")];
        world.role = "billing_manager";
    });
    refused(&GRACE, "isn't a member").await;
    // Their address isn't sure to be theirs.
    github.set(|world| {
        world.role = "admin";
        world.confirmed = false;
    });
    refused(&GRACE, "email address").await;
    github.set(|world| {
        world.confirmed = true;
        world.installed = false;
    });
    refused(&GRACE, "install the app").await;
    // Somebody else took the organization's old name.
    github.set(|world| {
        world.installed = true;
        world.organization.0 = 8;
    });
    refused(&GRACE, "isn't a member").await;
    assert_eq!(Arrival::query().count().await?, 0);
    assert!(github.world.lock().unwrap().tokens.is_empty());

    // The same organization under a new name is still the company's, also when somebody else took
    // the old one, whether or not that one has the app.
    for (taken, named) in [(None, "acme-labs"), (Some(403), "acme-works"), (Some(200), "acme-inc")] {
        update!(SignInApp::query().filter(SignInApp::in_force.eq(true)) { named: "acme" }).await?;
        github.set(|world| {
            world.taken = taken;
            world.organization = (COMPANY, named);
        });
        github.guest(&app, &GRACE).await.assert_authenticated_as(&grace);
        assert_eq!(kept(true).await?.unwrap().named, named);
    }

    // Accounts a company manages itself have an underscore in their name.
    let managed = Person {
        login: "grace-h_acme",
        ..GRACE
    };
    github.guest(&app, &managed).await.assert_authenticated_as(&grace);

    // Whoever left is out within half a day, although they are signed in.
    github.set(|world| world.members = vec![(ADA.id, "active")]);
    let last = app.get("/people").with_cookies_from(&arrived).await;
    drop(last);
    app.travel(12.hours());
    app.get("/people")
        .header("Accept", "text/html")
        .with_cookies_from(&arrived)
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_answer_counts_only_in_the_browser_that_asked(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let (_, chief) = works(&app, &github).await?;
    let begun = app.get("/auth/github/redirect").await;
    let answer = format!("code=the-code&state={}", asked(&begun)["state"]);
    github.set(|world| {
        world.person = GRACE;
        world.challenge = asked(&begun)["code_challenge"].clone();
    });
    // Somebody is sent to an answer they never asked for, whether they are signed in or not.
    app.get(format!("/auth/github/callback?{answer}"))
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    let other = app.get("/auth/github/redirect").await;
    github
        .comes_back(&app, &other, &answer)
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    app.get(format!("/auth/github/callback?{answer}"))
        .with_cookies_from(&logs_in(&app, &chief).await)
        .await
        .assert_session_missing("door_proven");
    // A code that was meant for another browser is worth nothing in this one.
    let other = app.get("/auth/github/redirect").await;
    let taken = format!("code=the-code&state={}", asked(&other)["state"]);
    github
        .comes_back(&app, &other, &taken)
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    assert_eq!(Arrival::query().count().await?, 0);

    let arrived = github.comes_back(&app, &begun, &answer).await;
    arrived.assert_redirect_to("/welcome");
    // It works once.
    github
        .comes_back(&app, &arrived, &answer)
        .await
        .assert_redirect_to("/login");
    let begun = app.get("/auth/github/redirect").await;
    app.travel(61.minutes());
    github.signs_in(&app, &begun, &GRACE).await.assert_redirect_to("/login");

    // GitHub's own words come through the browser, so they are never repeated.
    for (error, words) in [
        ("access_denied", "didn't allow it"),
        ("redirect_uri_mismatch", "another address"),
        ("application_suspended", "suspended"),
        ("%3Cb%3Eanything%3C/b%3E", "Try again"),
    ] {
        let begun = app.get("/auth/github/redirect").await;
        let back = github
            .comes_back(
                &app,
                &begun,
                &format!(
                    "error={error}&error_description=secret-words&state={}",
                    asked(&begun)["state"]
                ),
            )
            .await;
        let said = problem(&back);
        assert!(
            said.contains(words) && !said.contains("secret-words") && !said.contains("<b>"),
            "{said}"
        );
    }
    Ok(())
}

/// Whoever looks after the company's organization at GitHub can change the app there, and come in
/// through it as anyone.
#[laravel::test(app = common::app)]
async fn where_several_work_a_second_person_agrees(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let (organization, chief) = acme().await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let back = github.set_up(&app, &organization, &chief, &ADA).await;
    back.assert_redirect_to("/people/github")
        .assert_session_present("status");
    offered(&app.get("/login").await, false);
    connect(&app, &back).await.assert_session_present("problem");

    app.get("/dashboard")
        .acting_as(&approver)
        .await
        .assert_inertia()
        .equals("waiting.for_you.0.kind", "sign_in")
        .equals("waiting.for_you.0.title", "Sign in with GitHub");
    let asked = async |by: &User| {
        let page = app.get("/people").acting_as(by).await;
        page.assert_ok().assert_dont_see(SECRET);
        let asked = page.assert_inertia().prop("organizations.0.asked_apps.0").cloned();
        asked.unwrap_or_default()
    };
    let shown = asked(&approver).await;
    assert_eq!(shown["door"], "github");
    assert_eq!(shown["named"], "acme");
    assert_eq!(shown["page"], "https://github.com/apps/tollgate-sign-in-1");
    let approval = format!("/sign-in-apps/{}/approval", shown["id"]);
    let agree = async |by: &User, stamp: &Value| {
        app.post(&approval)
            .acting_as(by)
            .form([("stamp", stamp.as_str().unwrap())])
            .await
    };
    agree(&chief, &shown["stamp"]).await.assert_forbidden();
    // Another app was made meanwhile.
    github.set_up(&app, &organization, &chief, &ADA).await;
    agree(&approver, &shown["stamp"])
        .await
        .assert_session_present("problem");
    offered(&app.get("/login").await, false);
    let shown = asked(&approver).await;
    agree(&approver, &shown["stamp"])
        .await
        .assert_session_has("status", "Agreed. People sign in with GitHub through this app now.");
    offered(&app.get("/login").await, true);
    github.guest(&app, &GRACE).await.assert_redirect_to("/welcome");

    // One made later leaves this one in use until it is agreed to as well.
    github.set_up(&app, &organization, &chief, &ADA).await;
    let begun = app.get("/auth/github/redirect").await;
    assert_eq!(asked_client(&begun), "Iv23liSignIn2");
    assert_eq!(asked(&approver).await["instead_of"], "Iv23liSignIn2");
    Ok(())
}

fn asked_client(begun: &TestResponse) -> String {
    asked(begun)["client_id"].clone()
}

#[laravel::test(app = common::app)]
async fn someone_connects_their_own_account_and_can_go_back(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let (organization, chief) = works(&app, &github).await?;
    // The address GitHub knows is somebody's here: it alone opens nothing.
    update!(User::query().filter(User::id.eq(chief.id)) { email: ADA.address }).await?;
    let chief = User::find_or_fail(chief.id).await?;
    let back = github.guest(&app, &ADA).await;
    back.assert_redirect_to("/login").assert_guest();
    assert!(problem(&back).contains("Log in with its password"));

    let shown = github.shows(&app, &chief, &ADA).await;
    shown.assert_redirect_to("/you");
    app.get("/you")
        .with_cookies_from(&shown)
        .await
        .assert_inertia()
        .equals("doors.0.door", "github")
        .equals("doors.0.yours", false)
        .equals("doors.0.proven.login", "ada");
    connect(&app, &shown)
        .await
        .assert_session_has("status", "From now on you sign in with GitHub, as @ada.");
    github.guest(&app, &ADA).await.assert_authenticated_as(&chief);
    app.post("/login")
        .form([("email", chief.email.as_str()), ("password", "password")])
        .await
        .assert_guest();

    // Whoever runs Tollgate gives them a password when GitHub is no help.
    let command = format!("tollgate:reset-password {}", chief.email);
    app.command(&command)
        .await
        .assert_failed()
        .assert_error_output_contains("--without-github");
    app.command(&format!("{command} --without-microsoft"))
        .await
        .assert_failed();

    // Turning it off gives them their password back.
    let on = kept(true).await?.unwrap();
    app.delete(format!("/sign-in-apps/{}", on.id))
        .acting_as(&member(&organization, Role::Engineer).await?)
        .await
        .assert_forbidden();
    app.delete(format!("/sign-in-apps/{}", on.id))
        .with_cookies_from(&github.guest(&app, &ADA).await)
        .await
        .assert_redirect_to("/people/github")
        .assert_session_present("status");
    assert!(SignInApp::query().first().await?.is_none());
    offered(&app.get("/login").await, false);
    logs_in(&app, &User::find_or_fail(chief.id).await?).await;
    Ok(())
}

#[laravel::test(app = common::app)]
async fn turning_it_off_makes_no_session_last_for_good(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let (_, chief) = works(&app, &github).await?;
    connect(&app, &github.shows(&app, &chief, &ADA).await).await;
    let through = github.guest(&app, &ADA).await;
    let on = kept(true).await?.unwrap();
    app.delete(format!("/sign-in-apps/{}", on.id))
        .with_cookies_from(&through)
        .await
        .assert_session_present("status");
    let chief = User::find_or_fail(chief.id).await?;
    assert!(!chief.vouched_for());
    let goes_on = async |there: &TestResponse| {
        app.travel(1.hours());
        app.get("/people")
            .header("Accept", "text/html")
            .with_cookies_from(there)
            .await
    };

    let mut last = through;
    for _ in 0..11 {
        last = goes_on(&last).await;
        last.assert_ok();
    }
    goes_on(&last)
        .await
        .assert_redirect_to("/login")
        .assert_session_has("status", "Log in again.")
        .assert_guest();
    // Nobody vouched for one that a password opened.
    let mut last = logs_in(&app, &chief).await;
    for _ in 0..13 {
        last = goes_on(&last).await;
        last.assert_ok();
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_app_goes_with_whoever_asked_for_it(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let (organization, chief) = acme().await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    github.set_up(&app, &organization, &chief, &ADA).await;
    let theirs = Membership::first_where(Membership::user_id.eq(chief.id))
        .await?
        .unwrap();
    let asked = async || {
        let page = app.get("/people").acting_as(&approver).await;
        let asked = page.assert_inertia().prop("organizations.0.asked_apps.0").cloned();
        asked.expect("it waits")
    };
    let shown = asked().await;
    assert_eq!(shown["stale"], false);
    let approval = format!("/sign-in-apps/{}/approval", shown["id"]);

    // Whoever asked has another role by now, or is gone.
    let agree = async || {
        app.post(&approval)
            .acting_as(&approver)
            .form([("stamp", shown["stamp"].as_str().unwrap())])
            .await
    };
    update!(Membership::query().filter(Membership::id.eq(theirs.id)) { role: Role::Engineer }).await?;
    agree().await.assert_forbidden();
    let demoted = asked().await;
    assert_eq!(demoted["stale"], true);
    assert_eq!(demoted["may_approve"], false);
    member(&organization, Role::ChiefEngineer).await?;
    theirs.delete().await?;
    agree().await.assert_forbidden();
    assert_eq!(asked().await["stale"], true);
    offered(&app.get("/login").await, false);

    app.delete(&approval)
        .acting_as(&approver)
        .await
        .assert_session_present("status");
    assert!(kept(false).await?.is_none());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn another_organization_that_only_asked_makes_room(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let other = Organization::factory().create().await?;
    let other_chief = member(&other, Role::ChiefEngineer).await?;
    member(&other, Role::RuleApprover).await?;
    github.set_up(&app, &other, &other_chief, &ADA).await;
    assert_eq!(kept(false).await?.unwrap().organization_id, other.id);

    let (organization, chief) = acme().await?;
    let elsewhere = async |elsewhere: bool| {
        let page = app.get("/people/github").acting_as(&chief).await;
        page.assert_inertia().equals("way.elsewhere", elsewhere);
        assert!(!page.text().contains(CLIENT), "it is theirs");
    };
    elsewhere(true).await;
    let there = logs_in(&app, &chief).await;
    start(&app, &organization, &there, "acme")
        .await
        .assert_invalid(&["login"]);

    app.travel(24.hours());
    elsewhere(false).await;
    github.set_up(&app, &organization, &chief, &ADA).await;
    assert_eq!(kept(true).await?.unwrap().organization_id, organization.id);
    assert!(kept(false).await?.is_none());
    offered(&app.get("/login").await, true);
    let gone = OrganizationEvent::first_where(
        OrganizationEvent::organization_id.eq(other.id) & OrganizationEvent::kind.eq("sign_in.declined"),
    )
    .await?
    .expect("it is written down there");
    assert!(!gone.payload.contains(&chief.name), "{}", gone.payload);

    // Once people come in through it, it stays however long ago that was.
    app.travel(30.days());
    app.get("/people/github")
        .acting_as(&other_chief)
        .await
        .assert_inertia()
        .equals("way.elsewhere", true);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_organization_nobody_works_with_is_pointed_out(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let (organization, chief) = acme().await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    github.set_up(&app, &organization, &chief, &ADA).await;
    let works_with = async || {
        let page = app.get("/people").acting_as(&approver).await;
        let shown = page
            .assert_inertia()
            .prop("organizations.0.asked_apps.0.works_with")
            .cloned();
        shown.expect("it is said")
    };
    assert_eq!(works_with().await, json!([]), "nothing is connected to compare with");
    connected(&organization, "initech").await?;
    assert_eq!(works_with().await, json!(["initech"]));
    connected(&organization, "Acme").await?;
    assert_eq!(works_with().await, json!([]), "it is one of them");
    Ok(())
}

/// Microsoft beside GitHub, as someone in charge set it up before.
async fn microsoft(organization: &Organization) -> laravel::Result<SignInApp> {
    create!(SignInApp {
        organization_id: organization.id,
        door: Door::Microsoft,
        company: MICROSOFT,
        named: "acme.test",
        client_id: "6731de76-14a6-49ae-97bc-6eba6914391e",
        in_force: true,
    })
    .await
}

const MICROSOFT: &str = "8eaef023-2b34-4da1-9baa-8bc8c9d6a490";

#[laravel::test(app = common::app)]
async fn both_stand_beside_each_other(app: Application) -> laravel::Result<()> {
    let github = Github::new();
    let (organization, chief) = works(&app, &github).await?;
    let beside = microsoft(&organization).await?;
    app.get("/login")
        .await
        .assert_inertia()
        .equals("doors", json!(["microsoft", "github"]));

    // Someone who comes in with Microsoft has that one way, whatever GitHub says of them.
    let grace = create!(User {
        name: "Grace Hopper",
        email: GRACE.address,
        provider: "microsoft",
        provider_id: format!("{MICROSOFT}/a1b2c3d4-0000-4000-8000-000000000001"),
    })
    .await?;
    create!(Membership {
        organization_id: organization.id,
        user_id: grace.id,
        role: Role::ChiefEngineer,
    })
    .await?;
    let back = github.guest(&app, &GRACE).await;
    back.assert_redirect_to("/login").assert_guest();
    assert!(problem(&back).contains("signs in with Microsoft"));
    assert_eq!(Arrival::query().count().await?, 0);

    // Nobody in charge has a password. Either may go as long as somebody comes in by the other.
    let shown = github.shows(&app, &chief, &ADA).await;
    connect(&app, &shown).await;
    update!(User::query().filter(User::id.eq(chief.id)) {
        password: None::<laravel::hash::PasswordHash>,
    })
    .await?;
    let chief = User::find_or_fail(chief.id).await?;
    let through_github = github.guest(&app, &ADA).await;
    // What another organization has at Microsoft brings nobody in here.
    let other = Organization::factory().create().await?;
    update!(SignInApp::query().filter(SignInApp::id.eq(beside.id)) { organization_id: other.id }).await?;
    let on = kept(true).await?.unwrap();
    app.delete(format!("/sign-in-apps/{}", on.id))
        .with_cookies_from(&through_github)
        .await
        .assert_session_present("problem");
    update!(SignInApp::query().filter(SignInApp::id.eq(beside.id)) { organization_id: organization.id }).await?;
    app.delete(format!("/sign-in-apps/{}", beside.id))
        .with_cookies_from(&through_github)
        .await
        .assert_session_present("status");
    let on = kept(true).await?.unwrap();
    app.delete(format!("/sign-in-apps/{}", on.id))
        .with_cookies_from(&through_github)
        .await
        .assert_session_present("problem");
    assert!(kept(true).await?.is_some());
    // They can't come in anymore, and nobody else gets in with what they had.
    assert!(User::find_or_fail(grace.id).await?.vouched_for());
    assert!(chief.vouched_for());
    Ok(())
}

fn app_that_moved() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("APP_URL", "https://tollgate.acme.test")
        .create()
}

#[laravel::test(app = app_that_moved)]
async fn an_app_made_for_another_address_is_said(app: Application) -> laravel::Result<()> {
    let (organization, chief) = acme().await?;
    create!(SignInApp {
        organization_id: organization.id,
        door: Door::Github,
        company: COMPANY.to_string(),
        named: "acme",
        client_id: CLIENT,
        client_secret: SECRET.to_string(),
        page_url: "https://github.com/apps/tollgate-sign-in-1",
        address: BACK,
        in_force: true,
    })
    .await?;
    app.get("/people/github")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("moved", true)
        .equals("origin", "https://tollgate.acme.test");
    Ok(())
}
