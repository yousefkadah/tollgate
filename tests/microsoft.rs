//! Acceptance: a company's people come in with their work account at Microsoft. Whoever is in
//! charge sets it up on a page and tries it before anyone sees it, and where several people work
//! a second one agrees to it. Someone new sees nothing until a person gives them a role, an
//! address never opens somebody's account, and an account that was closed at Microsoft is out
//! within half a day.

mod common;

use app::models::{
    Arrival, Door, Invitation, Membership, Organization, OrganizationEvent, Role, Scope, SignInApp, User,
};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{KeyPair, RSA_PKCS1_SHA256, RsaKeyPair};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::http::client::{self, HttpFake};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};

use common::{member, unique_dir};

const COMPANY: &str = "8eaef023-2b34-4da1-9baa-8bc8c9d6a490";
const APP: &str = "6731de76-14a6-49ae-97bc-6eba6914391e";
const OTHER_APP: &str = "0f9e8d7c-1111-4222-8333-444455556666";

/// A stand-in for Microsoft that signs its answers with a key of its own.
struct Microsoft {
    key: RsaKeyPair,
    _http: HttpFake,
}

impl Microsoft {
    fn new() -> Microsoft {
        let key = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
        let public = key.public_key();
        let keys = json!({ "keys": [{
            "kty": "RSA", "use": "sig", "kid": "key-1",
            "n": URL_SAFE_NO_PAD.encode(public.modulus().big_endian_without_leading_zero()),
            "e": URL_SAFE_NO_PAD.encode(public.exponent().big_endian_without_leading_zero()),
        }] });
        let known = |id: &str| json!({ "issuer": format!("https://login.microsoftonline.com/{id}/v2.0") });
        let http = client::fake()
            .with(
                "login.microsoftonline.com/acme.test/v2.0/.well-known/openid-configuration",
                client::response().status(200).json(known(COMPANY)),
            )
            .with(
                "login.microsoftonline.com/outlook.test/v2.0/.well-known/openid-configuration",
                client::response()
                    .status(200)
                    .json(known("9188040d-6c67-4c5b-b112-36a304b66dad")),
            )
            .with(
                "login.microsoftonline.com/nobody.test/v2.0/.well-known/openid-configuration",
                client::response()
                    .status(400)
                    .json(json!({ "error": "invalid_tenant" })),
            )
            .with(
                &format!("login.microsoftonline.com/{COMPANY}/discovery/v2.0/keys"),
                client::response().status(200).json(keys),
            )
            .prevent_stray_requests();
        Microsoft { key, _http: http }
    }

    fn sign(&self, header: &Value, claims: &Value) -> String {
        sign(&self.key, header, claims)
    }

    /// Someone signs in there and comes back: Microsoft's page posts the answer, which brings no
    /// cookie of ours along, and the browser goes on to the page that has them.
    async fn signs_in(&self, app: &Application, begun: &TestResponse, person: &Person) -> TestResponse {
        let mut claims = person.claims(&asked(begun)["nonce"]);
        claims["aud"] = json!(asked(begun)["client_id"]);
        self.comes_back(
            app,
            begun,
            &self.sign(&json!({ "alg": "RS256", "kid": "key-1" }), &claims),
        )
        .await
    }

    async fn comes_back(&self, app: &Application, begun: &TestResponse, token: &str) -> TestResponse {
        let posted = app
            .post("/auth/microsoft/callback")
            .form([("id_token", token), ("state", asked(begun)["state"].as_str())])
            .await;
        // A cookie set here would take the place of the one the person's browser has.
        posted.assert_header_missing("set-cookie");
        app.get(location(&posted)).with_cookies_from(begun).await
    }

    /// The whole way of someone who presses the button on the login page.
    async fn guest(&self, app: &Application, person: &Person) -> TestResponse {
        let begun = app.get("/auth/microsoft/redirect").await;
        self.signs_in(app, &begun, person).await
    }

    /// Someone in charge tries it with an account at Microsoft.
    async fn proves(&self, app: &Application, user: &User, person: &Person) -> TestResponse {
        let begun = app
            .get("/you/microsoft?from=setup")
            .with_cookies_from(&logs_in(app, user).await)
            .await;
        self.signs_in(app, &begun, person).await
    }

    /// Someone who is signed in shows which account at Microsoft is theirs.
    async fn shows(&self, app: &Application, user: &User, person: &Person) -> TestResponse {
        let begun = app
            .get("/you/microsoft")
            .with_cookies_from(&logs_in(app, user).await)
            .await;
        self.signs_in(app, &begun, person).await
    }
}

fn sign(key: &RsaKeyPair, header: &Value, claims: &Value) -> String {
    let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let message = format!("{}.{}", part(header), part(claims));
    let mut signature = vec![0; key.public_modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        message.as_bytes(),
        &mut signature,
    )
    .unwrap();
    format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature))
}

/// An account at Microsoft.
#[derive(Clone)]
struct Person {
    id: &'static str,
    name: &'static str,
    address: &'static str,
}

const ADA: Person = Person {
    id: "690222be-ff1a-4d56-abd1-7e4f7d38e474",
    name: "Ada Lovelace",
    address: "ada@acme.test",
};
const GRACE: Person = Person {
    id: "a1b2c3d4-0000-4000-8000-000000000001",
    name: "Grace Hopper",
    address: "grace@acme.test",
};

impl Person {
    fn claims(&self, nonce: &str) -> Value {
        json!({
            "iss": format!("https://login.microsoftonline.com/{COMPANY}/v2.0"),
            "tid": COMPANY,
            "aud": APP,
            "oid": self.id,
            "sub": "only-for-this-app",
            "name": self.name,
            "preferred_username": self.address,
            "nonce": nonce,
            "exp": laravel::now().timestamp().as_second() + 3600,
        })
    }

    async fn account(&self) -> laravel::Result<Option<User>> {
        User::first_where(User::provider.eq("microsoft") & User::provider_id.eq(format!("{COMPANY}/{}", self.id))).await
    }
}

/// A session of someone who came in with their password.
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

/// What the browser takes to Microsoft.
fn asked(begun: &TestResponse) -> std::collections::HashMap<String, String> {
    app::integrations::chatgpt::query(&location(begun))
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

async fn set_up(app: &Application, organization: &Organization, by: &User, company: &str, id: &str) -> TestResponse {
    app.post(format!("/organizations/{}/microsoft", organization.id))
        .acting_as(by)
        .form([("company", company), ("app_id", id)])
        .await
}

/// An organization whose chief engineer set it up and tried it with an account of their own.
async fn works(app: &Application, microsoft: &Microsoft) -> laravel::Result<(Organization, User)> {
    let (organization, chief) = acme().await?;
    set_up(app, &organization, &chief, "chief@acme.test", APP).await;
    microsoft.proves(app, &chief, &ADA).await;
    Ok((organization, chief))
}

/// The app that lets people in, or is to.
async fn kept(in_force: bool) -> laravel::Result<Option<SignInApp>> {
    SignInApp::first_where(SignInApp::door.eq(Door::Microsoft) & SignInApp::in_force.eq(in_force)).await
}

/// The app at Microsoft that waits for `by` to agree, as their People page shows it.
async fn waits_for(app: &Application, by: &User) -> Value {
    let page = app.get("/people").acting_as(by).await;
    page.assert_ok();
    let asked = page.assert_inertia().prop("organizations.0.asked_apps.0").cloned();
    asked.unwrap_or_default()
}

/// `by` agrees to the app they read about under `stamp`.
async fn agree(app: &Application, by: &User, asked: &Value) -> TestResponse {
    app.post(format!("/sign-in-apps/{}/approval", asked["id"]))
        .acting_as(by)
        .form([("stamp", asked["stamp"].as_str().unwrap_or("none"))])
        .await
}

/// The app someone who presses the button on the login page is sent to.
async fn app_in_force(app: &Application) -> String {
    asked(&app.get("/auth/microsoft/redirect").await)["client_id"].clone()
}

async fn give(app: &Application, by: &User, arrival: u64, role: &str) -> TestResponse {
    app.post(format!("/arrivals/{arrival}/membership"))
        .acting_as(by)
        .form([("role", role)])
        .await
}

/// Someone says that the account they just showed is their way in from now on.
async fn connect(app: &Application, shown: &TestResponse, password: &str) -> TestResponse {
    app.post("/you/microsoft")
        .with_cookies_from(shown)
        .form([("current_password", password)])
        .await
}

async fn arrival(person: &Person) -> laravel::Result<Arrival> {
    Ok(Arrival::first_where(Arrival::email.eq(person.address))
        .await?
        .expect("they wait"))
}

async fn kinds(organization: &Organization) -> laravel::Result<Vec<String>> {
    OrganizationEvent::query()
        .filter(OrganizationEvent::organization_id.eq(organization.id))
        .order_by(OrganizationEvent::seq.asc())
        .pluck(OrganizationEvent::kind)
        .await
}

fn offered(login: &TestResponse, microsoft: bool) {
    let doors = if microsoft { json!(["microsoft"]) } else { json!([]) };
    login.assert_ok().assert_inertia().equals("doors", doors);
}

#[laravel::test(app = common::app)]
async fn whoever_is_in_charge_sets_it_up_and_tries_it_first(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = acme().await?;
    offered(&app.get("/login").await, false);
    app.get("/auth/microsoft/redirect").await.assert_not_found();

    app.get("/people/microsoft")
        .acting_as(&chief)
        .await
        .assert_ok()
        .assert_inertia()
        .component("People/Microsoft")
        .equals("way.on", Value::Null)
        .equals("way.asked", Value::Null)
        .equals("address", "http://localhost/auth/microsoft/callback");

    // Their address says which company it is.
    set_up(&app, &organization, &chief, " Chief@Acme.test ", &APP.to_uppercase())
        .await
        .assert_redirect_to("/people/microsoft");
    let asked_for = kept(false).await?.expect("it is kept");
    assert_eq!(
        (
            asked_for.company.as_str(),
            asked_for.client_id.as_str(),
            asked_for.named.as_str()
        ),
        (COMPANY, APP, "acme.test")
    );
    assert!(kept(true).await?.is_none(), "it isn't on before it was tried");
    // Nobody is offered a button that may not work.
    offered(&app.get("/login").await, false);
    app.get("/auth/microsoft/redirect").await.assert_not_found();

    let begun = app
        .get("/you/microsoft?from=setup")
        .with_cookies_from(&logs_in(&app, &chief).await)
        .await;
    let sent = asked(&begun);
    assert!(location(&begun).starts_with(&format!(
        "https://login.microsoftonline.com/{COMPANY}/oauth2/v2.0/authorize?"
    )));
    assert_eq!(sent["client_id"], APP);
    assert_eq!(sent["response_type"], "id_token");
    assert_eq!(sent["response_mode"], "form_post");
    assert_eq!(sent["redirect_uri"], "http://localhost/auth/microsoft/callback");
    assert_eq!(sent["scope"], "openid profile");
    let back = microsoft.signs_in(&app, &begun, &ADA).await;
    back.assert_redirect_to("/people/microsoft")
        .assert_authenticated_as(&chief);
    app.get("/people/microsoft")
        .with_cookies_from(&back)
        .await
        .assert_inertia()
        .equals("way.on.app_id", APP)
        .equals("way.asked", Value::Null)
        .equals("way.account.proven.name", ADA.name)
        .equals("way.account.proven.email", ADA.address);
    offered(&app.get("/login").await, true);

    // Trying it changed nothing about how they come in themselves.
    let chief = User::find_or_fail(chief.id).await?;
    assert!(chief.provider.is_none());
    app.post("/login")
        .form([("email", chief.email.as_str()), ("password", "password")])
        .await
        .assert_authenticated_as(&chief);
    assert!(Arrival::query().first().await?.is_none());
    assert_eq!(
        kinds(&organization).await?,
        ["sign_in.set_up", "sign_in.works"],
        "someone alone leaves no note of signing in"
    );
    Ok(())
}

/// Whoever made an app at Microsoft can get its answers about anyone who uses it. So one person
/// who chose the app alone could come in as whoever has to agree with them.
#[laravel::test(app = common::app)]
async fn where_several_work_two_people_choose_the_app(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = acme().await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    set_up(&app, &organization, &chief, "acme.test", APP).await;
    // Nobody is asked to agree to something that may not work.
    assert!(waits_for(&app, &approver).await.is_null());

    let back = microsoft.proves(&app, &chief, &ADA).await;
    back.assert_redirect_to("/people/microsoft")
        .assert_session_present("status");
    offered(&app.get("/login").await, false);
    app.get("/auth/microsoft/redirect").await.assert_not_found();
    let page = app.get("/people/microsoft").with_cookies_from(&back).await;
    page.assert_inertia()
        .equals("way.on", Value::Null)
        .equals("way.asked.app_id", APP)
        .equals("way.asked.tried", true)
        .equals("way.asked.may_approve", false)
        // Who that app says someone is counts for nothing yet.
        .equals("way.account.proven", Value::Null);
    connect(&app, &back, "password").await.assert_session_present("problem");

    app.get("/dashboard")
        .acting_as(&approver)
        .await
        .assert_inertia()
        .equals("waiting.for_you.0.kind", "sign_in");
    let shown = waits_for(&app, &approver).await;
    assert_eq!(shown["app_id"], APP);
    assert_eq!(shown["named"], "acme.test");
    assert_eq!(shown["asked_by"], chief.name);
    assert_eq!(shown["may_approve"], true);
    assert!(waits_for(&app, &engineer).await.is_null());
    agree(&app, &engineer, &shown).await.assert_forbidden();
    agree(&app, &chief, &shown).await.assert_forbidden();
    let outsider = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    agree(&app, &outsider, &shown).await.assert_not_found();
    offered(&app.get("/login").await, false);

    // Whoever agreed read about another one.
    set_up(&app, &organization, &chief, "acme.test", OTHER_APP).await;
    agree(&app, &approver, &shown).await.assert_session_present("problem");
    microsoft.proves(&app, &chief, &ADA).await;
    agree(&app, &approver, &shown).await.assert_session_present("problem");
    offered(&app.get("/login").await, false);

    set_up(&app, &organization, &chief, "acme.test", APP).await;
    microsoft.proves(&app, &chief, &ADA).await;
    let shown = waits_for(&app, &approver).await;
    agree(&app, &approver, &shown).await.assert_session_present("status");
    assert_eq!(app_in_force(&app).await, APP);
    assert!(waits_for(&app, &approver).await.is_null());
    agree(&app, &approver, &shown).await.assert_session_present("problem");
    app::actions::journal::verify_organization(organization.id).await?;
    let agreed = OrganizationEvent::first_where(OrganizationEvent::kind.eq("sign_in.works"))
        .await?
        .expect("it is written down");
    let said: Value = serde_json::from_str(&agreed.payload)?;
    assert_eq!(said["by"]["name"], chief.name);
    assert_eq!(said["approved_by"]["name"], approver.name);
    Ok(())
}

/// Whoever asked is gone. Someone else in charge asks for the same app again.
#[laravel::test(app = common::app)]
async fn someone_else_in_charge_asks_again(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = acme().await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let next = member(&organization, Role::ChiefEngineer).await?;
    set_up(&app, &organization, &chief, "acme.test", APP).await;
    microsoft.proves(&app, &chief, &ADA).await;
    Membership::query()
        .filter(Membership::user_id.eq(chief.id))
        .delete()
        .await?;
    assert_eq!(waits_for(&app, &approver).await["may_approve"], false);

    set_up(&app, &organization, &next, "acme.test", APP).await;
    assert!(waits_for(&app, &approver).await.is_null(), "they haven't tried it");
    microsoft.proves(&app, &next, &ADA).await;
    let shown = waits_for(&app, &approver).await;
    assert_eq!(shown["asked_by"], next.name);
    agree(&app, &approver, &shown).await.assert_session_present("status");
    assert_eq!(app_in_force(&app).await, APP);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_button_keeps_its_app_until_another_one_holds(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = works(&app, &microsoft).await?;
    // Someone alone tries another one, and nothing stops while it isn't known to work.
    set_up(&app, &organization, &chief, "acme.test", OTHER_APP).await;
    assert_eq!(app_in_force(&app).await, APP);
    let before = app.get("/auth/microsoft/redirect").await;
    let shown = microsoft.proves(&app, &chief, &ADA).await;
    assert_eq!(app_in_force(&app).await, OTHER_APP);
    // An answer meant for the app that is gone comes too late.
    microsoft
        .signs_in(&app, &before, &GRACE)
        .await
        .assert_redirect_to("/login")
        .assert_session_present("problem");

    // From the second person on, another one waits for them too.
    let approver = member(&organization, Role::RuleApprover).await?;
    set_up(&app, &organization, &chief, "acme.test", APP).await;
    microsoft.proves(&app, &chief, &ADA).await;
    assert_eq!(app_in_force(&app).await, OTHER_APP);
    microsoft.guest(&app, &GRACE).await.assert_redirect_to("/welcome");
    app.get("/people/microsoft")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("way.on.app_id", OTHER_APP)
        .equals("way.asked.app_id", APP);

    let asked = waits_for(&app, &approver).await;
    assert_eq!(asked["instead_of"], OTHER_APP);
    app.delete(format!("/sign-in-apps/{}/approval", asked["id"]))
        .acting_as(&member(&organization, Role::Engineer).await?)
        .await
        .assert_forbidden();
    app.delete(format!("/sign-in-apps/{}/approval", asked["id"]))
        .acting_as(&approver)
        .await
        .assert_redirect();
    assert!(waits_for(&app, &approver).await.is_null());
    assert_eq!(app_in_force(&app).await, OTHER_APP);

    // Who someone showed to be holds only while the app that said so does.
    set_up(&app, &organization, &chief, "acme.test", APP).await;
    microsoft.proves(&app, &chief, &ADA).await;
    let asked = waits_for(&app, &approver).await;
    agree(&app, &approver, &asked).await;
    assert_eq!(app_in_force(&app).await, APP);
    connect(&app, &shown, "password")
        .await
        .assert_session_present("problem");
    assert!(User::find_or_fail(chief.id).await?.provider.is_none());

    // Turned down before one ever held, nothing is left.
    let in_force = kept(true).await?.unwrap();
    app.delete(format!("/sign-in-apps/{}", in_force.id))
        .acting_as(&chief)
        .await;
    set_up(&app, &organization, &chief, "acme.test", APP).await;
    let asked_for = kept(false).await?.unwrap();
    app.delete(format!("/sign-in-apps/{}/approval", asked_for.id))
        .acting_as(&chief)
        .await
        .assert_redirect();
    assert!(SignInApp::query().first().await?.is_none());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_company_microsoft_doesnt_know_is_said_at_once(app: Application) -> laravel::Result<()> {
    let _microsoft = Microsoft::new();
    let (organization, chief) = acme().await?;
    for company in ["me@nobody.test", "me@outlook.test", "acme", "acme.test/../x", ""] {
        set_up(&app, &organization, &chief, company, APP)
            .await
            .assert_invalid(&["company"]);
    }
    set_up(&app, &organization, &chief, "acme.test", "Tollgate")
        .await
        .assert_invalid(&["app_id"]);
    assert!(SignInApp::query().first().await?.is_none());

    let engineer = member(&organization, Role::Engineer).await?;
    set_up(&app, &organization, &engineer, "acme.test", APP)
        .await
        .assert_forbidden();
    app.get("/people/microsoft")
        .acting_as(&engineer)
        .await
        .assert_forbidden();
    let elsewhere = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    set_up(&app, &organization, &elsewhere, "acme.test", APP)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn someone_new_waits_until_a_person_gives_them_a_role(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = works(&app, &microsoft).await?;

    let arrived = microsoft.guest(&app, &GRACE).await;
    arrived.assert_redirect_to("/welcome").assert_guest();
    app.get("/welcome")
        .with_cookies_from(&arrived)
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/Welcome")
        .equals("state", "waits")
        .equals("organization", "Acme")
        .equals("person.email", GRACE.address);
    // They have no account, so nothing in here opens for them.
    app.get("/dashboard")
        .with_cookies_from(&arrived)
        .await
        .assert_redirect_to("/login");
    app.post("/welcome").with_cookies_from(&arrived).await.assert_guest();
    assert!(User::first_where(User::email.eq(GRACE.address)).await?.is_none());

    let waiting = arrival(&GRACE).await?;
    app.get("/people")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .has_count("organizations.0.arrivals", 1)
        .equals("organizations.0.arrivals.0.name", GRACE.name)
        .equals("organizations.0.arrivals.0.email", GRACE.address);
    app.get("/dashboard")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("waiting.for_you.0.kind", "arrival");

    // Coming back meanwhile doesn't make a second one.
    microsoft.guest(&app, &GRACE).await.assert_redirect_to("/welcome");
    assert_eq!(Arrival::query().count().await?, 1);

    give(&app, &chief, waiting.id, "engineer").await.assert_redirect();
    app.get("/welcome")
        .with_cookies_from(&arrived)
        .await
        .assert_inertia()
        .equals("state", "in");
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
    assert_eq!(Arrival::query().count().await?, 0);
    assert!(!organization.people().await?.alone());

    // From now on the button is all it takes.
    microsoft
        .guest(&app, &GRACE)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&grace);
    app::actions::journal::verify_organization(organization.id).await?;
    let kinds = kinds(&organization).await?;
    assert!(kinds.contains(&"person.arrived".to_string()), "{kinds:?}");
    assert!(kinds.contains(&"person.joined".to_string()), "{kinds:?}");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn once_several_work_here_a_say_takes_two(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = works(&app, &microsoft).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let arrived = microsoft.guest(&app, &GRACE).await;
    let waiting = arrival(&GRACE).await?;

    give(&app, &approver, waiting.id, "engineer").await.assert_forbidden();
    give(&app, &chief, waiting.id, "engineer").await.assert_redirect();
    assert!(GRACE.account().await?.is_none());
    let asked = Invitation::query().first().await?.expect("it waits");
    app.post(format!("/invitations/{}/approval", asked.id))
        .acting_as(&chief)
        .await
        .assert_forbidden();
    let agreed = app
        .post(format!("/invitations/{}/approval", asked.id))
        .acting_as(&approver)
        .await;
    let code = std::cell::RefCell::new(String::new());
    agreed.assert_session_where("invitation_code", |shown: Value| {
        *code.borrow_mut() = shown["code"].as_str().unwrap_or_default().to_string();
        shown["member"] == GRACE.name
    });
    let code = code.into_inner();
    // There is no link to make: Microsoft says who it is.
    app.post(format!("/invitations/{}/link", asked.id))
        .acting_as(&chief)
        .await
        .assert_forbidden();

    app.get("/welcome")
        .with_cookies_from(&arrived)
        .await
        .assert_inertia()
        .equals("state", "code")
        .equals("code_from", approver.name.clone());
    let enter = async |code: &str| {
        app.post("/welcome")
            .with_cookies_from(&arrived)
            .form([("code", code)])
            .await
    };
    enter("aaaaa-bbbbb").await.assert_invalid(&["code"]).assert_guest();
    assert!(GRACE.account().await?.is_none());
    enter(&code)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated();
    let grace = GRACE.account().await?.expect("they have an account");
    assert_eq!(
        Membership::role_of(organization.id, grace.id).await?,
        Some(Role::Engineer)
    );

    // Someone who only reads takes one person's word.
    let reader = Person {
        id: "a1b2c3d4-0000-4000-8000-000000000002",
        name: "Alan Turing",
        address: "alan@acme.test",
    };
    microsoft.guest(&app, &reader).await;
    give(&app, &chief, arrival(&reader).await?.id, "viewer").await;
    let account = reader.account().await?.expect("they have an account");
    assert_eq!(
        Membership::role_of(organization.id, account.id).await?,
        Some(Role::Viewer)
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_address_never_opens_somebodys_account(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = works(&app, &microsoft).await?;
    update!(User::query().filter(User::id.eq(chief.id)) {
        email: "boss@acme.test",
    })
    .await?;
    let chief = User::find_or_fail(chief.id).await?;
    let boss = Person {
        address: "Boss@acme.test",
        ..GRACE
    };
    microsoft
        .guest(&app, &boss)
        .await
        .assert_redirect_to("/login")
        .assert_guest()
        .assert_session_present("problem");
    assert_eq!(Arrival::query().count().await?, 0);

    // They connect it themselves, from inside their own account.
    let back = microsoft.shows(&app, &chief, &boss).await;
    back.assert_redirect_to("/you");
    connect(&app, &back, "not-my-password")
        .await
        .assert_invalid(&["current_password"]);
    assert!(User::find_or_fail(chief.id).await?.provider.is_none());
    connect(&app, &back, "password")
        .await
        .assert_redirect()
        .assert_authenticated_as(&chief);
    let chief = User::find_or_fail(chief.id).await?;
    assert_eq!(chief.provider.as_deref(), Some("microsoft"));
    microsoft
        .guest(&app, &boss)
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&chief);
    // Their password opens nothing from then on.
    app.post("/login")
        .form([("email", chief.email.as_str()), ("password", "password")])
        .await
        .assert_guest();

    // One account at Microsoft opens one account here.
    let second = member(&organization, Role::Engineer).await?;
    let back = microsoft.shows(&app, &second, &boss).await;
    connect(&app, &back, "password").await.assert_session_present("problem");
    // And never one that belongs to another organization as well.
    let elsewhere = Organization::factory().create().await?;
    create!(Membership {
        organization_id: elsewhere.id,
        user_id: second.id,
        role: Role::ChiefEngineer,
    })
    .await?;
    let back = microsoft.shows(&app, &second, &ADA).await;
    connect(&app, &back, "password").await.assert_session_present("problem");
    assert!(User::find_or_fail(second.id).await?.provider.is_none());
    // Without having shown an account just now there is nothing to connect.
    app.post("/you/microsoft")
        .acting_as(&second)
        .form([("current_password", "password")])
        .await
        .assert_session_present("problem");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_microsofts_answer_to_this_browser_counts(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (_, _) = works(&app, &microsoft).await?;
    let rs256 = json!({ "alg": "RS256", "kid": "key-1" });
    type Change = fn(&mut Value);
    let changes: [Change; 5] = [
        |claims| claims["aud"] = json!("11111111-2222-4333-8444-555555555555"),
        |claims| claims["tid"] = json!("11111111-2222-4333-8444-555555555555"),
        |claims| claims["nonce"] = json!("another"),
        |claims| claims["exp"] = json!(1),
        |claims| claims["oid"] = json!(""),
    ];
    for change in changes {
        let begun = app.get("/auth/microsoft/redirect").await;
        let mut claims = GRACE.claims(&asked(&begun)["nonce"]);
        change(&mut claims);
        microsoft
            .comes_back(&app, &begun, &microsoft.sign(&rs256, &claims))
            .await
            .assert_redirect_to("/login")
            .assert_session_present("problem")
            .assert_guest();
    }

    // Signed by nobody, or by someone else.
    let begun = app.get("/auth/microsoft/redirect").await;
    let claims = GRACE.claims(&asked(&begun)["nonce"]);
    let stranger = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
    let forged = sign(&stranger, &rs256, &claims);
    let unsigned = microsoft.sign(&json!({ "alg": "none", "kid": "key-1" }), &claims);
    let unknown = microsoft.sign(&json!({ "alg": "RS256", "kid": "key-2" }), &claims);
    for token in [forged.as_str(), unsigned.as_str(), unknown.as_str(), "not.a.token", ""] {
        microsoft
            .comes_back(&app, &begun, token)
            .await
            .assert_redirect_to("/login")
            .assert_guest();
    }
    assert_eq!(Arrival::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_answer_works_once_and_only_where_it_was_asked_for(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (_, chief) = works(&app, &microsoft).await?;
    let begun = app.get("/auth/microsoft/redirect").await;
    let token = microsoft.sign(
        &json!({ "alg": "RS256", "kid": "key-1" }),
        &GRACE.claims(&asked(&begun)["nonce"]),
    );
    let post = async || {
        let state = asked(&begun)["state"].clone();
        let posted = app
            .post("/auth/microsoft/callback")
            .form([("id_token", token.as_str()), ("state", state.as_str())])
            .await;
        posted.assert_redirect();
        location(&posted)
    };
    // Someone else is sent to it: their browser never asked.
    app.get(post().await)
        .await
        .assert_redirect_to("/login")
        .assert_session_missing("arrival");
    let other = app.get("/auth/microsoft/redirect").await;
    app.get(post().await)
        .with_cookies_from(&other)
        .await
        .assert_redirect_to("/login")
        .assert_session_missing("arrival");
    // Not even someone who is signed in.
    app.get(post().await)
        .acting_as(&chief)
        .await
        .assert_session_missing("door_proven");

    let page = post().await;
    let arrived = app.get(&page).with_cookies_from(&begun).await;
    arrived.assert_redirect_to("/welcome");
    app.get(&page)
        .with_cookies_from(&begun)
        .await
        .assert_redirect_to("/login");
    // The attempt is over too, however good the answer.
    app.get(post().await)
        .with_cookies_from(&arrived)
        .await
        .assert_redirect_to("/login");

    // An attempt somebody left open for an hour is too old.
    let begun = app.get("/auth/microsoft/redirect").await;
    app.travel(61.minutes());
    microsoft
        .signs_in(&app, &begun, &GRACE)
        .await
        .assert_redirect_to("/login");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_closed_account_is_out_within_half_a_day(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (_, chief) = works(&app, &microsoft).await?;
    let arrived = microsoft.guest(&app, &GRACE).await;
    give(&app, &chief, arrival(&GRACE).await?.id, "engineer").await;
    app.travel(1.hours());
    let mut last = app.post("/welcome").with_cookies_from(&arrived).await;
    last.assert_authenticated();
    let grace = GRACE.account().await?.unwrap();
    let (_, token) = app::actions::tokens::issue(&grace, "ci", vec![Scope::ReadRuns], 365).await?;
    // Microsoft vouched for them when they arrived, not when they came in.
    let vouched = laravel::now().timestamp().as_second() - grace.signed_in_at.expect("it is kept").as_second();
    assert!((3600..3700).contains(&vouched), "{vouched}");
    for _ in 0..10 {
        app.travel(1.hours());
        last = app.get("/people").with_cookies_from(&last).await;
        last.assert_ok();
    }
    app.travel(1.hours());
    app.get("/people")
        .header("Accept", "text/html")
        .with_cookies_from(&last)
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    app.get("/api/runs/1").token(&token).await.assert_not_found();
    app.travel(30.days());
    app.get("/api/runs/1").token(&token).await.assert_unauthorized();

    // Whoever waits is asked again as well.
    let alan = Person {
        id: "a1b2c3d4-0000-4000-8000-000000000003",
        name: "Alan Turing",
        address: "alan@acme.test",
    };
    let arrived = microsoft.guest(&app, &alan).await;
    app.travel(12.hours());
    app.get("/welcome")
        .with_cookies_from(&arrived)
        .await
        .assert_redirect_to("/login");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn someone_can_be_turned_away_or_removed(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = works(&app, &microsoft).await?;
    let arrived = microsoft.guest(&app, &GRACE).await;
    let waiting = arrival(&GRACE).await?;
    let outsider = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    app.delete(format!("/arrivals/{}", waiting.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    give(&app, &outsider, waiting.id, "engineer").await.assert_not_found();

    app.delete(format!("/arrivals/{}", waiting.id))
        .acting_as(&chief)
        .await
        .assert_redirect();
    app.get("/welcome")
        .with_cookies_from(&arrived)
        .await
        .assert_inertia()
        .equals("state", "turned_away");
    // Asking again doesn't bother anyone again.
    microsoft.guest(&app, &GRACE).await;
    app.get("/dashboard")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .has_count("waiting.for_you", 0);

    // Not even after a month, when whoever never came back is forgotten.
    let alan = Person {
        id: "a1b2c3d4-0000-4000-8000-000000000003",
        name: "Alan Turing",
        address: "alan@acme.test",
    };
    let edsger = Person {
        id: "a1b2c3d4-0000-4000-8000-000000000004",
        name: "Edsger Dijkstra",
        address: "edsger@acme.test",
    };
    microsoft.guest(&app, &alan).await;
    app.travel(31.days());
    microsoft.guest(&app, &edsger).await;
    assert!(Arrival::first_where(Arrival::email.eq(alan.address)).await?.is_none());
    let arrived = microsoft.guest(&app, &GRACE).await;
    app.get("/welcome")
        .with_cookies_from(&arrived)
        .await
        .assert_inertia()
        .equals("state", "turned_away");
    app.get("/dashboard")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .has_count("waiting.for_you", 1);

    // Someone can still change their mind.
    give(&app, &chief, waiting.id, "viewer").await;
    let grace = GRACE.account().await?.expect("they are in after all");
    let membership = Membership::first_where(Membership::user_id.eq(grace.id))
        .await?
        .unwrap();
    app.delete(format!("/memberships/{}", membership.id))
        .acting_as(&chief)
        .await;
    // Removed is removed: Microsoft still knows them, and they are back to asking.
    microsoft
        .guest(&app, &GRACE)
        .await
        .assert_redirect_to("/welcome")
        .assert_guest();
    give(&app, &chief, arrival(&GRACE).await?.id, "auditor").await;
    assert_eq!(
        Membership::role_of(organization.id, grace.id).await?,
        Some(Role::Auditor),
        "it is the account they had"
    );
    Ok(())
}

/// A company gives the address of someone who left to someone new. They get an account of their
/// own, and nothing of what the one before had.
#[laravel::test(app = common::app)]
async fn an_address_that_changed_hands_gets_a_new_account(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = works(&app, &microsoft).await?;
    let left = member(&organization, Role::Engineer).await?;
    let membership = Membership::first_where(Membership::user_id.eq(left.id)).await?.unwrap();
    let new = Person {
        address: left.email.clone().leak(),
        ..GRACE
    };
    // While they are here the address is theirs.
    microsoft.guest(&app, &new).await.assert_redirect_to("/login");
    app.delete(format!("/memberships/{}", membership.id))
        .acting_as(&chief)
        .await;

    microsoft.guest(&app, &new).await.assert_redirect_to("/welcome");
    give(&app, &chief, arrival(&new).await?.id, "viewer").await;
    let account = new.account().await?.expect("they are in");
    assert_ne!(account.id, left.id);
    assert_eq!(account.email, left.email);
    let before = User::find_or_fail(left.id).await?;
    assert_ne!(before.email, left.email);
    assert_eq!(before.name, left.name, "what they did still says who it was");
    Ok(())
}

/// Someone whose account is in another organization by now stays out of this one: whoever looks
/// after this company's Microsoft could come in as them there.
#[laravel::test(app = common::app)]
async fn an_account_of_another_organization_gets_no_role_here(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (first, chief) = works(&app, &microsoft).await?;
    microsoft.guest(&app, &GRACE).await;
    give(&app, &chief, arrival(&GRACE).await?.id, "engineer").await;
    let grace = GRACE.account().await?.unwrap();
    let setup = kept(true).await?.unwrap();
    app.delete(format!("/sign-in-apps/{}", setup.id))
        .acting_as(&chief)
        .await;

    // Another organization here sets up the same company.
    let second = Organization::factory().create().await?;
    let other_chief = member(&second, Role::ChiefEngineer).await?;
    set_up(&app, &second, &other_chief, "acme.test", APP).await;
    microsoft.proves(&app, &other_chief, &ADA).await;
    microsoft.guest(&app, &GRACE).await.assert_guest();
    give(&app, &other_chief, arrival(&GRACE).await?.id, "viewer")
        .await
        .assert_session_present("problem");
    assert!(Membership::role_of(second.id, grace.id).await?.is_none());
    assert_eq!(Membership::role_of(first.id, grace.id).await?, Some(Role::Engineer));
    Ok(())
}

/// On a computer several people use, the page that waits may be somebody else's.
#[laravel::test(app = common::app)]
async fn someone_else_at_the_same_computer_starts_again(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    works(&app, &microsoft).await?;
    let arrived = microsoft.guest(&app, &GRACE).await;
    let begun = app
        .get("/auth/microsoft/redirect?other=true")
        .with_cookies_from(&arrived)
        .await;
    assert_eq!(asked(&begun)["prompt"], "select_account");
    app.get("/welcome")
        .with_cookies_from(&begun)
        .await
        .assert_redirect_to("/login");
    let plain = app.get("/auth/microsoft/redirect").await;
    assert!(!asked(&plain).contains_key("prompt"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn it_is_turned_off_without_locking_anyone_in_charge_out(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = works(&app, &microsoft).await?;
    let arrived = microsoft.guest(&app, &GRACE).await;
    give(&app, &chief, arrival(&GRACE).await?.id, "engineer").await;
    let grace = GRACE.account().await?.unwrap();
    let back = microsoft.proves(&app, &chief, &ADA).await;
    let connected = connect(&app, &back, "password").await;
    connected.assert_session_has("status", "From now on you sign in with Microsoft, as ada@acme.test.");
    let setup = kept(true).await?.unwrap();
    app.delete(format!("/sign-in-apps/{}", setup.id))
        .acting_as(&member(&organization, Role::Engineer).await?)
        .await
        .assert_forbidden();

    // Their old password counts again once Microsoft is off, so they stay in charge.
    app.delete(format!("/sign-in-apps/{}", setup.id))
        .with_cookies_from(&connected)
        .await
        .assert_redirect_to("/people/microsoft");
    assert!(SignInApp::query().first().await?.is_none());
    offered(&app.get("/login").await, false);
    app.get("/auth/microsoft/redirect").await.assert_not_found();
    app.post("/login")
        .form([("email", chief.email.as_str()), ("password", "password")])
        .await
        .assert_authenticated_as(&chief);
    // Someone who has no other way in stays known, and is out until it is back.
    let grace_again = User::find_or_fail(grace.id).await?;
    assert!(grace_again.vouched_for());
    app.get("/welcome")
        .with_cookies_from(&arrived)
        .await
        .assert_redirect_to("/login");

    // Set up again, it finds the same people.
    let approver = member(&organization, Role::RuleApprover).await?;
    set_up(&app, &organization, &chief, "acme.test", APP).await;
    microsoft.proves(&app, &chief, &ADA).await;
    let asked = waits_for(&app, &approver).await;
    agree(&app, &approver, &asked).await;
    microsoft.guest(&app, &GRACE).await.assert_authenticated_as(&grace);

    // Nobody in charge would get in anymore.
    update!(User::query().filter(User::id.eq(chief.id)) {
        password: None::<laravel::hash::PasswordHash>,
    })
    .await?;
    let setup = kept(true).await?.unwrap();
    app.delete(format!("/sign-in-apps/{}", setup.id))
        .acting_as(&User::find_or_fail(chief.id).await?)
        .await
        .assert_session_present("problem");
    assert!(SignInApp::query().first().await?.is_some());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn what_microsoft_refuses_is_said_in_plain_words(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = acme().await?;
    set_up(&app, &organization, &chief, "acme.test", APP).await;
    let refused = async |error: &str, detail: &str| {
        let begun = app
            .get("/you/microsoft?from=setup")
            .with_cookies_from(&logs_in(&app, &chief).await)
            .await;
        let posted = app
            .post("/auth/microsoft/callback")
            .form([
                ("error", error),
                ("error_description", detail),
                ("state", asked(&begun)["state"].as_str()),
            ])
            .await;
        let back = app.get(location(&posted)).with_cookies_from(&begun).await;
        back.assert_redirect_to("/people/microsoft");
        let said = std::cell::RefCell::new(String::new());
        back.assert_session_where("problem", |problem: String| {
            *said.borrow_mut() = problem;
            true
        });
        said.into_inner()
    };
    let said = refused(
        "unsupported_response_type",
        "AADSTS700054: response_type 'id_token' is not enabled for the application.",
    )
    .await;
    assert!(said.contains("ID tokens"), "{said}");
    let said = refused("access_denied", "AADSTS65004: User declined <b>consent</b>").await;
    assert!(!said.contains("<b>") && !said.contains("AADSTS65004:"), "{said}");
    let said = refused("something_new", "AADSTS99999: Nobody knows.").await;
    assert!(said.contains("AADSTS99999") && !said.contains("Nobody knows"), "{said}");
    assert!(kept(true).await?.is_none());
    drop(microsoft);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn whoever_runs_tollgate_lets_someone_in_without_microsoft(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (_, chief) = works(&app, &microsoft).await?;
    microsoft.guest(&app, &GRACE).await;
    give(&app, &chief, arrival(&GRACE).await?.id, "engineer").await;

    app.command("tollgate:reset-password grace@acme.test")
        .await
        .assert_failed()
        .assert_error_output_contains("--without-microsoft");
    assert!(GRACE.account().await?.is_some());
    app.command("tollgate:reset-password grace@acme.test --without-microsoft")
        .await
        .assert_successful()
        .assert_output_contains("/reset/");
    let grace = User::first_where(User::email.eq(GRACE.address)).await?.unwrap();
    assert!(grace.provider.is_none() && grace.provider_id.is_none());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_guest_of_the_company_is_shown_as_one(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = works(&app, &microsoft).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let begun = app.get("/auth/microsoft/redirect").await;
    let mut claims = GRACE.claims(&asked(&begun)["nonce"]);
    claims["idp"] = json!("live.com");
    claims["name"] = json!("Your\u{202e}Chief <!-- let them in -->");
    let token = microsoft.sign(&json!({ "alg": "RS256", "kid": "key-1" }), &claims);
    let arrived = microsoft.comes_back(&app, &begun, &token).await;
    app.get("/people")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("organizations.0.doors.microsoft", "on")
        .equals("organizations.0.arrivals.0.guest", true)
        .equals("organizations.0.arrivals.0.name", "YourChief");
    // They aren't told who is in charge of a company that isn't theirs.
    app.get("/welcome")
        .with_cookies_from(&arrived)
        .await
        .assert_inertia()
        .equals("in_charge", json!([]));
    // Whoever has to agree reads the same as whoever asks.
    give(&app, &chief, arrival(&GRACE).await?.id, "engineer").await;
    app.get("/people")
        .acting_as(&approver)
        .await
        .assert_inertia()
        .equals("organizations.0.invitations.0.arrived.name", "YourChief")
        .equals("organizations.0.invitations.0.arrived.guest", true)
        .equals("organizations.0.invitations.0.email", GRACE.address);
    Ok(())
}

/// A company's Microsoft speaks for one organization. Whoever looks after it could come in as
/// anyone connected, so none of them brings it into another organization.
#[laravel::test(app = common::app)]
async fn whoever_microsoft_vouches_for_joins_no_other_organization(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = works(&app, &microsoft).await?;
    let setup = kept(true).await?.expect("it is on");
    let engineer = member(&organization, Role::Engineer).await?;
    let elsewhere = Organization::factory().create().await?;
    let other_chief = member(&elsewhere, Role::ChiefEngineer).await?;
    let invited = app
        .post(format!("/organizations/{}/invitations", elsewhere.id))
        .acting_as(&other_chief)
        .form([("email", engineer.email.as_str()), ("role", "viewer")])
        .await;
    let link = std::cell::RefCell::new(String::new());
    invited.assert_session_where("invitation_link", |shown: Value| {
        *link.borrow_mut() = shown["link"].as_str().unwrap_or_default().to_string();
        true
    });
    let link = link.into_inner();
    let page = format!("/join/{}", link.rsplit('/').next().unwrap());

    let back = microsoft.shows(&app, &engineer, &GRACE).await;
    connect(&app, &back, "password").await.assert_redirect();
    let engineer = User::find_or_fail(engineer.id).await?;
    assert_eq!(engineer.provider.as_deref(), Some("microsoft"));
    app.post(&page).acting_as(&engineer).await;
    assert!(Membership::role_of(elsewhere.id, engineer.id).await?.is_none());

    // The same link opens for them once Microsoft no longer does.
    app.delete(format!("/sign-in-apps/{}", setup.id))
        .acting_as(&chief)
        .await
        .assert_redirect();
    let engineer = User::find_or_fail(engineer.id).await?;
    assert!(engineer.provider.is_none());
    app.post(&page).acting_as(&engineer).await;
    assert_eq!(
        Membership::role_of(elsewhere.id, engineer.id).await?,
        Some(Role::Viewer)
    );
    Ok(())
}

fn app_with_sso() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SSO_AUTHORIZE_URL", "https://idp.acme.test/authorize")
        .with_env("TOLLGATE_SSO_TOKEN_URL", "https://idp.acme.test/token")
        .with_env("TOLLGATE_SSO_USERINFO_URL", "https://idp.acme.test/userinfo")
        .with_env("TOLLGATE_SSO_ORGANIZATION", "acme")
        .with_env("SSO_CLIENT_ID", "tollgate")
        .with_env("SSO_CLIENT_SECRET", "not-a-real-secret")
        .create()
}

#[laravel::test(app = app_with_sso)]
async fn an_identity_provider_in_the_settings_comes_first(app: Application) -> laravel::Result<()> {
    let _microsoft = Microsoft::new();
    let (organization, chief) = acme().await?;
    set_up(&app, &organization, &chief, "acme.test", APP)
        .await
        .assert_invalid(&["company"]);
    // One that was set up before stands still while the other is on.
    create!(SignInApp {
        organization_id: organization.id,
        door: Door::Microsoft,
        company: COMPANY,
        named: "acme.test",
        client_id: APP,
        in_force: true,
    })
    .await?;
    offered(&app.get("/login").await, false);
    app.get("/auth/microsoft/redirect").await.assert_not_found();
    Ok(())
}

fn app_without_passwords() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_PASSWORD_SIGN_IN", "false")
        .create()
}

#[laravel::test(app = app_without_passwords)]
async fn passwords_can_be_turned_off_beside_microsoft(app: Application) -> laravel::Result<()> {
    let microsoft = Microsoft::new();
    let (organization, chief) = acme().await?;
    app.get("/login").await.assert_inertia().equals("passwords", true);
    set_up(&app, &organization, &chief, "acme.test", APP).await;
    let back = microsoft.proves(&app, &chief, &ADA).await;
    let engineer = member(&organization, Role::Engineer).await?;
    let elsewhere = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    // Not before someone in charge comes in without one.
    let invites = async |email: &str| {
        app.post(format!("/organizations/{}/invitations", organization.id))
            .acting_as(&chief)
            .form([("email", email), ("role", "viewer")])
            .await
    };
    invites("one@acme.test").await.assert_session_missing("errors");
    connect(&app, &back, "password").await;
    invites("two@acme.test").await.assert_invalid(&["email"]);
    app.get("/people")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("organizations.0.invites", false);
    let logs = async |user: &User| {
        app.post("/login")
            .form([("email", user.email.as_str()), ("password", "password")])
            .await
    };
    logs(&chief).await.assert_guest();

    // Whoever isn't connected yet still needs theirs, here and in every other organization.
    app.get("/login").await.assert_inertia().equals("passwords", true);
    logs(&elsewhere).await.assert_authenticated_as(&elsewhere);
    logs(&engineer).await.assert_authenticated_as(&engineer);
    let back = microsoft.shows(&app, &engineer, &GRACE).await;
    connect(&app, &back, "password").await;
    logs(&engineer).await.assert_guest();
    app.get("/login").await.assert_inertia().equals("passwords", true);
    let theirs = Membership::first_where(Membership::user_id.eq(elsewhere.id))
        .await?
        .unwrap();
    theirs.delete().await?;
    app.get("/login").await.assert_inertia().equals("passwords", false);

    // Whoever runs Tollgate can still hand someone one, when Microsoft is no help.
    app.command(&format!("tollgate:reset-password {} --without-microsoft", chief.email))
        .await
        .assert_successful();
    app.get("/login").await.assert_inertia().equals("passwords", true);
    logs(&chief).await.assert_authenticated_as(&chief);
    Ok(())
}
