//! Connecting a service in a test the way a person does: they press Connect, allow Tollgate
//! there, and come back in the same browser.

use std::sync::Mutex;

use app::models::{Integration, Organization, Provider, Role, User};
use laravel::db::{self, col, values};
use laravel::http::client::{self, FakeResponse, Request};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

use super::member;

pub const HOST: &str = "localhost:8000";
/// Never shown or logged: a service's answer can echo what it was sent.
pub const SECRET: &str = "secret-in-a-body";

pub fn ok(body: Value) -> FakeResponse {
    client::response().status(200).json(body)
}

pub fn refuse(status: u16) -> FakeResponse {
    client::response().status(status).json(json!({ "error": SECRET }))
}

pub fn form_of(request: &Request) -> String {
    String::from_utf8_lossy(request.body()).into_owned()
}

pub fn encoded(address: &str) -> String {
    address.replace(':', "%3A").replace('/', "%2F")
}

/// Takes the code once and each refresh token once, as these services do. `beside` is what
/// every form must carry.
pub fn tokens(
    prefix: &'static str,
    beside: &'static [&'static str],
) -> impl Fn(&Request) -> FakeResponse + Send + Sync {
    let used = Mutex::new(0);
    move |request: &Request| {
        let form = form_of(request);
        assert!(!form.contains("client_secret"), "Tollgate has none");
        for field in beside {
            assert!(form.contains(field), "{field} in {form}");
        }
        let mut used = used.lock().unwrap();
        let first = form.contains("grant_type=authorization_code")
            && form.contains("code=the-code")
            && form.contains("code_verifier=")
            && *used == 0;
        let again =
            form.contains("grant_type=refresh_token") && form.contains(&format!("refresh_token=refresh-{used}"));
        if !first && !again {
            return client::response()
                .status(400)
                .json(json!({ "error": "invalid_grant", "error_description": SECRET }));
        }
        *used += 1;
        ok(json!({
            "access_token": format!("{prefix}-{used}"),
            "refresh_token": format!("refresh-{used}"),
            "expires_in": 3600,
        }))
    }
}

pub fn bearer(request: &Request, prefix: &str) -> bool {
    request
        .header("authorization")
        .is_some_and(|value| value.starts_with(&format!("Bearer {prefix}-")))
}

pub async fn alone() -> laravel::Result<(Organization, User)> {
    let organization = Organization::factory().create().await?;
    let person = member(&organization, Role::ChiefEngineer).await?;
    Ok((organization, person))
}

pub async fn stored(organization: &Organization, provider: Provider) -> laravel::Result<Option<Integration>> {
    Integration::first_where(Integration::organization_id.eq(organization.id) & Integration::provider.eq(provider))
        .await
}

/// The one session there is, as it is kept now.
///
/// Pages ask for what is new every few seconds, and each such request writes the session back as
/// it was when it began.
pub struct Before {
    id: String,
    payload: String,
}

impl Before {
    pub async fn now() -> laravel::Result<Before> {
        let rows: Vec<(String, String)> = db::table("sessions").select(["id", "payload"]).get().await?;
        assert_eq!(rows.len(), 1);
        let (id, payload) = rows.into_iter().next().unwrap();
        Ok(Before { id, payload })
    }

    pub async fn is_written_back(&self) -> laravel::Result<()> {
        let session = db::table("sessions").filter(col("id").eq(&self.id));
        assert_eq!(session.update(values! { payload: &self.payload }).await?, 1);
        Ok(())
    }
}

/// Presses Connect with what was asked for, if anything was.
pub async fn press(app: &Application, organization: &Organization, user: &User, given: Value) -> TestResponse {
    press_at(HOST, app, organization, user, given).await
}

pub async fn press_at(
    host: &str,
    app: &Application,
    organization: &Organization,
    user: &User,
    given: Value,
) -> TestResponse {
    let mut form = json!({ "organization_id": organization.id });
    form.as_object_mut().unwrap().extend(given.as_object().unwrap().clone());
    app.post("/integrations/sign-in")
        .header("host", host)
        .acting_as(user)
        .json(form)
        .await
}

/// The page of connected services, at the organization something was connected for.
pub fn page_of(organization: &Organization) -> String {
    format!("/integrations?organization={}", organization.id)
}

/// Presses Connect, allows it there and comes back. Returns what holds the person's session,
/// and what they came back to.
pub async fn allow(
    app: &Application,
    organization: &Organization,
    user: &User,
    given: Value,
) -> (TestResponse, TestResponse) {
    let started = press(app, organization, user, given).await;
    let state = query(&there(&started), "state");
    let back = come_back(app, &started, user, &format!("code=the-code&state={state}")).await;
    back.assert_redirect_to(page_of(organization));
    (started, back)
}

/// What the page asks a person who allowed several places, or nothing.
pub async fn question(app: &Application, started: &TestResponse, user: &User) -> Value {
    let page = app
        .get("/integrations")
        .header("host", HOST)
        .with_cookies_from(started)
        .acting_as(user)
        .await;
    page.assert_ok()
        .assert_dont_see("sentry-1")
        .assert_dont_see("jira-1")
        .assert_dont_see("bitbucket-1")
        .assert_dont_see("refresh-1");
    let mut asked = Value::Null;
    page.assert_inertia().satisfies("question", |question: Value| {
        asked = question;
        true
    });
    asked
}

pub async fn choose(app: &Application, started: &TestResponse, user: &User, choice: &str) -> TestResponse {
    app.post("/integrations/sign-in/choice")
        .header("host", HOST)
        .with_cookies_from(started)
        .acting_as(user)
        .from("/integrations")
        .json(json!({ "choice": choice }))
        .await
}

pub fn there(started: &TestResponse) -> String {
    started.assert_ok();
    started.json()["url"].as_str().unwrap().to_string()
}

pub fn query(url: &str, name: &str) -> String {
    let query = url.split_once('?').unwrap().1;
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
        .unwrap_or_default()
        .to_string()
}

/// The page the service was told to send the person back to, once they are passed on to it.
pub fn page_back(started: &TestResponse) -> String {
    let told = query(&there(started), "redirect_uri")
        .replace("%3A", ":")
        .replace("%2F", "/");
    let page = told.splitn(4, '/').nth(3).unwrap();
    format!("/{}", page.replacen("integrations/back", "integrations/callback", 1))
}

pub async fn come_back(app: &Application, started: &TestResponse, user: &User, answer: &str) -> TestResponse {
    come_back_to(&page_back(started), app, started, user, answer).await
}

pub async fn come_back_to(
    page: &str,
    app: &Application,
    started: &TestResponse,
    user: &User,
    answer: &str,
) -> TestResponse {
    app.get(format!("{page}?{answer}"))
        .header("host", HOST)
        .with_cookies_from(started)
        .acting_as(user)
        .await
}
