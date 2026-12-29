//! Acceptance: a person connects Slack the way they add any app to it. They press Connect,
//! choose a channel there and come back. There is no address to copy, for themselves or for a
//! channel that their organization shares.
//!
//! Slack lets only an app with a secret do that, so on their own computer they go by way of
//! Tollgate's sign-in server, as for Bitbucket (`tests/sign_in_server.rs`).

mod common;

use std::sync::Mutex;

use app::models::{
    ChannelKind, Choices, Membership, NotificationChannel, NotificationEvent, NotificationSetting, Organization, Role,
    Scope, User,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::db;
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::model::update;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use common::member;
use common::sign_in::{Before, HOST, SECRET, alone, encoded, form_of, ok, query, there};

const SERVER: &str = "https://sign-in.tollgate.test";
const ADDRESS: &str = "https://hooks.slack.com/services/T0001/B0001/TheChannelsOwnSecret01";
const ANOTHER: &str = "https://hooks.slack.com/services/T0001/B0002/AnotherChannelsSecret02";

fn with_the_server() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_SIGN_IN_SERVER", SERVER)
        .with_env("SESSION_DRIVER", "database")
        .create()
}

/// What Slack says of the channel a person chose.
fn chosen(channel: &str, address: &str) -> Value {
    json!({ "incoming_webhook": { "url": address, "channel": channel }, "team": { "name": "Acme" } })
}

/// Slack behind Tollgate's sign-in server, which takes each code once.
fn slack(said: Value) -> HttpFake {
    let used = Mutex::new(false);
    client::fake()
        .with("sign-in.tollgate.test/slack/token", move |request: &Request| {
            assert!(request.header("authorization").is_none(), "Tollgate has no secret");
            let form = form_of(request);
            for field in [
                "grant_type=authorization_code",
                "code=the-code",
                "client_id=tollgate",
                "code_verifier=",
                "redirect_uri=http%3A%2F%2Flocalhost%3A8000%2Fnotifications%2Fslack",
            ] {
                assert!(form.contains(field), "{field} in {form}");
            }
            if std::mem::replace(&mut *used.lock().unwrap(), true) {
                return client::response().status(400).json(json!({ "error": "invalid_grant" }));
            }
            ok(said.clone())
        })
        .prevent_stray_requests()
}

/// Slack, or the server before it, answering every code with this.
fn slack_says(status: u16, said: Value) -> HttpFake {
    client::fake()
        .with(
            "sign-in.tollgate.test/slack/token",
            move |_: &Request| -> FakeResponse { client::response().status(status).json(said.clone()) },
        )
        .prevent_stray_requests()
}

async fn press(app: &Application, person: &User, form: Value) -> TestResponse {
    press_at(HOST, app, person, form).await
}

async fn press_at(host: &str, app: &Application, person: &User, form: Value) -> TestResponse {
    app.post("/notifications/slack")
        .header("host", host)
        .acting_as(person)
        .json(form)
        .await
}

async fn come_back(app: &Application, started: &TestResponse, person: &User, answer: &str) -> TestResponse {
    let back = app
        .get(format!("/notifications/slack?{answer}"))
        .header("host", HOST)
        .with_cookies_from(started)
        .acting_as(person)
        .await;
    back.assert_redirect_to("/notifications");
    back
}

/// Presses Connect, chooses a channel there and comes back.
async fn choose_a_channel(app: &Application, person: &User, form: Value) -> TestResponse {
    let started = press(app, person, form).await;
    let state = query(&there(&started), "state");
    come_back(app, &started, person, &format!("code=the-code&state={state}")).await
}

async fn page_at(app: &Application, host: &str, person: &User) -> TestResponse {
    let page = app.get("/notifications").header("host", host).acting_as(person).await;
    page.assert_ok()
        .assert_dont_see("TheChannelsOwnSecret01")
        .assert_dont_see("AnotherChannelsSecret02");
    page
}

async fn setting(person: &User) -> laravel::Result<Option<NotificationSetting>> {
    NotificationSetting::first_where(NotificationSetting::user_id.eq(person.id)).await
}

async fn channels(organization: &Organization) -> laravel::Result<Vec<NotificationChannel>> {
    NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(organization.id))
        .order_by(NotificationChannel::id.asc())
        .get()
        .await
}

fn address(setting: &NotificationSetting) -> Option<&str> {
    setting.slack_webhook.as_ref().map(|address| address.as_str())
}

#[laravel::test(app = with_the_server)]
async fn a_person_chooses_a_channel_and_hears_there(app: Application) -> laravel::Result<()> {
    let (_, person) = alone().await?;
    let http = slack(chosen("#deploys", ADDRESS));
    let page = page_at(&app, HOST, &person).await;
    page.assert_inertia()
        .equals("one_press.slack", "relayed")
        .equals("settings.slack", Value::Null);

    let started = press(&app, &person, json!({})).await;
    let url = there(&started);
    assert!(
        url.starts_with("https://sign-in.tollgate.test/slack/authorize?"),
        "{url}"
    );
    assert_eq!(query(&url, "client_id"), "tollgate");
    assert_eq!(query(&url, "response_type"), "code");
    assert_eq!(query(&url, "code_challenge_method"), "S256");
    assert_eq!(query(&url, "code_challenge").len(), 43);
    assert_eq!(
        query(&url, "redirect_uri"),
        encoded("http://localhost:8000/notifications/slack")
    );
    let answer = format!("code=the-code&state={}", query(&url, "state"));
    come_back(&app, &started, &person, &answer).await.assert_session_has(
        "status",
        "Slack is connected. Tollgate writes to #deploys in Acme from now on.",
    );

    // Someone who never chose hears about everything there, and by email as before. Others may
    // read that channel, and how much of a person's own plan is used isn't for them.
    let kept = setting(&person).await?.unwrap();
    assert_eq!(address(&kept), Some(ADDRESS));
    assert_eq!(kept.choices.slack, NotificationEvent::shared(&NotificationEvent::ALL));
    assert_eq!(kept.choices.slack.len(), 6);
    assert_eq!(kept.choices.email, NotificationEvent::ALL.to_vec());
    let page = page_at(&app, HOST, &person).await;
    page.assert_inertia().equals("settings.slack", "#deploys in Acme");
    http.assert_sent_count(1);

    // The address is a secret, which neither the session nor the table holds as it is.
    let mut rows: Vec<String> = db::table("sessions").pluck("payload").await?;
    rows.extend(
        db::table("notification_settings")
            .pluck::<String>("slack_webhook")
            .await?,
    );
    assert!(rows.iter().all(|row| !row.contains("TheChannelsOwnSecret01")));
    Ok(())
}

#[laravel::test(app = with_the_server)]
async fn another_channel_takes_the_place_of_the_first_and_leaves_what_was_chosen(
    app: Application,
) -> laravel::Result<()> {
    let (_, person) = alone().await?;
    let _http = slack(chosen("#deploys", ADDRESS));
    choose_a_channel(&app, &person, json!({})).await;
    let mut kept = setting(&person).await?.unwrap();
    let fewer = Choices {
        email: vec![],
        slack: vec![NotificationEvent::RunFailed],
        teams: vec![],
    };
    update!(kept { choices: fewer.clone() }).await?;

    let _http = slack(chosen("@pat", ANOTHER));
    choose_a_channel(&app, &person, json!({})).await;
    let kept = setting(&person).await?.unwrap();
    assert_eq!(address(&kept), Some(ANOTHER));
    assert_eq!(kept.choices.0, fewer);
    let page = page_at(&app, HOST, &person).await;
    page.assert_inertia().equals("settings.slack", "@pat in Acme");

    // Who wants to hear nothing at Slack still hears nothing there.
    let mut kept = setting(&person).await?.unwrap();
    let nothing = Choices { slack: vec![], ..fewer };
    update!(kept {
        choices: nothing.clone()
    })
    .await?;
    let _http = slack(chosen("#deploys", ADDRESS));
    choose_a_channel(&app, &person, json!({})).await.assert_session_has(
        "status",
        "Slack is connected. Choose what Tollgate writes to #deploys in Acme.",
    );
    assert_eq!(setting(&person).await?.unwrap().choices.0, nothing);

    // An address they paste is known only by its end, and one they forget by nothing.
    let save = async |form: Value| {
        app.put("/notification-settings")
            .acting_as(&person)
            .from("/notifications")
            .json(form)
            .await
            .assert_redirect_back_without_errors();
    };
    save(json!({ "slack": ["run.failed"], "slack_webhook": ADDRESS })).await;
    let page = page_at(&app, HOST, &person).await;
    page.assert_inertia().equals("settings.slack", "hooks.slack.com …et01");
    choose_a_channel(&app, &person, json!({})).await;
    let _http = slack(chosen("#deploys", ADDRESS));
    choose_a_channel(&app, &person, json!({})).await;
    save(json!({ "slack": ["run.failed"] })).await;
    let page = page_at(&app, HOST, &person).await;
    page.assert_inertia().equals("settings.slack", "#deploys in Acme");
    save(json!({ "forget_slack": true })).await;
    let page = page_at(&app, HOST, &person).await;
    page.assert_inertia().equals("settings.slack", Value::Null);
    assert_eq!(setting(&person).await?.unwrap().slack_channel, None);
    Ok(())
}

#[laravel::test(app = with_the_server)]
async fn a_page_that_asks_meanwhile_loses_no_connection(app: Application) -> laravel::Result<()> {
    let (_, person) = alone().await?;
    let _http = slack(chosen("#deploys", ADDRESS));
    let page = page_at(&app, HOST, &person).await;
    let before = Before::now().await?;
    let started = app
        .post("/notifications/slack")
        .header("host", HOST)
        .with_cookies_from(&page)
        .acting_as(&person)
        .json(json!({}))
        .await;
    before.is_written_back().await?;
    let answer = format!("code=the-code&state={}", query(&there(&started), "state"));
    come_back(&app, &started, &person, &answer)
        .await
        .assert_session_missing("problem");
    assert!(setting(&person).await?.is_some());
    Ok(())
}

#[laravel::test(app = with_the_server)]
async fn a_chief_engineer_shares_a_channel(app: Application) -> laravel::Result<()> {
    let (organization, chief) = alone().await?;
    let _http = slack(chosen("#deploys", ADDRESS));
    let asked = json!({
        "organization_id": organization.id,
        "team": "payments",
        "events": ["run.failed", "run.awaiting_approval", "plan.limit_reached"],
    });
    choose_a_channel(&app, &chief, asked.clone()).await.assert_session_has(
        "status",
        "Slack is connected. Tollgate writes to #deploys in Acme from now on.",
    );
    let [channel] = &channels(&organization).await?[..] else {
        panic!("one channel");
    };
    assert_eq!(channel.kind, ChannelKind::Slack);
    assert_eq!(
        (channel.name.as_str(), channel.hint.as_str()),
        ("#deploys", "#deploys in Acme")
    );
    assert_eq!(channel.team.as_deref(), Some("payments"));
    assert_eq!(channel.url.as_str(), ADDRESS);
    assert_eq!(
        channel.events.0,
        vec![NotificationEvent::RunAwaitingApproval, NotificationEvent::RunFailed],
        "nobody else hears about a person's own plan"
    );
    assert_eq!(channel.created_by_id, Some(chief.id));
    assert!(
        setting(&chief).await?.is_none(),
        "what reaches them is theirs to choose"
    );

    // Their own name for it goes before Slack's.
    let _http = slack(chosen("#payments", ANOTHER));
    let mut named = asked.clone();
    named["name"] = json!(" Payments, on call ");
    named["team"] = json!(" ");
    choose_a_channel(&app, &chief, named).await;
    let second = channels(&organization).await?.pop().unwrap();
    assert_eq!((second.name.as_str(), second.team), ("Payments, on call", None));

    for (field, value) in [
        ("events", json!([])),
        ("events", json!(["plan.limit_reached"])),
        ("name", json!("a".repeat(101))),
    ] {
        let mut invalid = asked.clone();
        invalid[field] = value;
        press(&app, &chief, invalid)
            .await
            .assert_unprocessable()
            .assert_invalid(&[field]);
    }
    assert_eq!(channels(&organization).await?.len(), 2);
    Ok(())
}

#[laravel::test(app = with_the_server)]
async fn only_who_manages_integrations_shares_a_channel(app: Application) -> laravel::Result<()> {
    let (organization, chief) = alone().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let (_, stranger) = alone().await?;
    let asked = json!({ "organization_id": organization.id, "events": ["run.failed"] });
    let _http = slack(chosen("#deploys", ADDRESS));
    press(&app, &engineer, asked.clone()).await.assert_forbidden();
    press(&app, &stranger, asked.clone()).await.assert_not_found();
    let (_, token) = app::actions::tokens::issue(&chief, "ci", vec![Scope::ReadRuns], 30).await?;
    for form in [json!({}), asked.clone()] {
        app.post("/notifications/slack")
            .header("host", HOST)
            .token(&token)
            .json(form)
            .await
            .assert_forbidden();
    }

    // What counts is what they may do when they are back.
    let started = press(&app, &chief, asked).await;
    let state = query(&there(&started), "state");
    let mut membership = Membership::first_where(Membership::user_id.eq(chief.id))
        .await?
        .unwrap();
    update!(membership { role: Role::Engineer }).await?;
    app.get(format!("/notifications/slack?code=the-code&state={state}"))
        .header("host", HOST)
        .with_cookies_from(&started)
        .acting_as(&chief)
        .await
        .assert_forbidden();
    assert!(channels(&organization).await?.is_empty());
    Ok(())
}

#[laravel::test(app = with_the_server)]
async fn an_answer_nobody_asked_for_connects_nothing(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let other = member(&organization, Role::Engineer).await?;
    let http = slack(chosen("#deploys", ADDRESS));
    let not_theirs = "That answer is not from a connection you started. Start again.";

    let started = press(&app, &person, json!({})).await;
    let right = format!("code=the-code&state={}", query(&there(&started), "state"));
    for answer in ["code=the-code", "code=the-code&state=", "code=the-code&state=made-up"] {
        come_back(&app, &started, &person, answer)
            .await
            .assert_session_has("problem", not_theirs);
    }
    come_back(&app, &started, &other, &right)
        .await
        .assert_session_has("problem", not_theirs);
    http.assert_sent_count(0);

    // Nor one that comes too late, or a second time.
    let started = press(&app, &person, json!({})).await;
    let right = format!("code=the-code&state={}", query(&there(&started), "state"));
    app.travel(61.minutes());
    come_back(&app, &started, &person, &right)
        .await
        .assert_session_has("problem", not_theirs);
    let started = press(&app, &person, json!({})).await;
    let refused = format!("error=access_denied&state={}", query(&there(&started), "state"));
    come_back(&app, &started, &person, &refused)
        .await
        .assert_session_has("problem", "Nothing was connected, because it wasn't allowed at Slack.");
    let again = refused.replace("error=access_denied", "code=the-code");
    come_back(&app, &started, &person, &again)
        .await
        .assert_session_has("problem", not_theirs);
    http.assert_sent_count(0);
    assert!(setting(&person).await?.is_none());
    Ok(())
}

#[laravel::test(app = with_the_server)]
async fn what_is_no_channel_of_slacks_connects_nothing(app: Application) -> laravel::Result<()> {
    let (_, person) = alone().await?;
    let refused = "Slack didn't accept the sign-in. Connect it again.";
    let silent = "Slack didn't answer. Try again in a moment.";
    for (status, said, problem) in [
        (
            200,
            chosen("#deploys", "https://hooks.slack.com.evil.example/services/x"),
            refused,
        ),
        (
            200,
            chosen("#deploys", "http://hooks.slack.com/services/T/B/x"),
            refused,
        ),
        (200, json!({ "team": { "name": "Acme" } }), refused),
        (
            400,
            json!({ "error": "invalid_grant", "error_description": SECRET }),
            refused,
        ),
        (400, chosen("#deploys", ADDRESS), refused),
        (502, json!({ "error": "temporarily_unavailable" }), silent),
        (500, json!(SECRET), refused),
    ] {
        let _http = slack_says(status, said.clone());
        choose_a_channel(&app, &person, json!({}))
            .await
            .assert_session_has("problem", problem);
        assert!(setting(&person).await?.is_none(), "{said}");
    }

    // What a channel is called is only shown, and may be missing or long.
    let _http = slack_says(200, json!({ "incoming_webhook": { "url": ADDRESS } }));
    choose_a_channel(&app, &person, json!({}))
        .await
        .assert_session_has("status", "Slack is connected. Tollgate writes there from now on.");
    let page = page_at(&app, HOST, &person).await;
    page.assert_inertia().equals("settings.slack", "hooks.slack.com …et01");
    let (organization, chief) = alone().await?;
    let _http = slack_says(200, chosen(&"é".repeat(400), ADDRESS));
    let asked = json!({ "organization_id": organization.id, "events": ["run.failed"] });
    choose_a_channel(&app, &chief, asked)
        .await
        .assert_session_missing("problem");
    let channel = channels(&organization).await?.pop().unwrap();
    assert_eq!(channel.name.chars().count(), 100);
    Ok(())
}

const THEIR_SECRET: &str = "the-secret-of-their-own-app";
const THEIR_HOST: &str = "tollgate.example.com";

fn with_an_app_of_their_own() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_SIGN_IN_SERVER", SERVER)
        .with_env("TOLLGATE_SLACK_APP_ID", "1234.5678")
        .with_env("TOLLGATE_SLACK_APP_SECRET", THEIR_SECRET)
        .with_env("TOLLGATE_TRUSTED_PROXIES", "10.0.0.0/8")
        .with_env("SESSION_DRIVER", "database")
        .create()
}

/// Slack's own sign-in, for an app that proves itself with its secret.
fn slack_itself(said: Value) -> HttpFake {
    client::fake()
        .with("slack.com/api/oauth.v2.access", move |request: &Request| {
            let proof = format!("Basic {}", STANDARD.encode(format!("1234.5678:{THEIR_SECRET}")));
            assert!(request.has_header("authorization", &proof));
            assert_eq!(
                form_of(request),
                "grant_type=authorization_code&code=the-code\
                 &redirect_uri=https%3A%2F%2Ftollgate.example.com%2Fnotifications%2Fslack"
            );
            ok(said.clone())
        })
        .prevent_stray_requests()
}

/// A server people reach over HTTPS, which ends at the proxy before it.
async fn at_their_server(app: &Application, person: &User, answer: Option<(&TestResponse, String)>) -> TestResponse {
    let request = match &answer {
        Some((started, answer)) => app
            .get(format!("/notifications/slack?{answer}"))
            .with_cookies_from(started),
        None => app.post("/notifications/slack").json(json!({})),
    };
    request
        .with_ip([10, 0, 0, 7])
        .header("host", THEIR_HOST)
        .header("x-forwarded-proto", "https")
        .acting_as(person)
        .await
}

#[laravel::test(app = with_an_app_of_their_own)]
async fn a_server_with_an_app_of_its_own_goes_to_slack_itself(app: Application) -> laravel::Result<()> {
    let (_, person) = alone().await?;
    let mut said = chosen("#deploys", ADDRESS);
    said["ok"] = json!(true);
    said["access_token"] = json!("xoxb-the-apps-own-token");
    let _http = slack_itself(said);
    let started = at_their_server(&app, &person, None).await;
    let url = there(&started);
    assert!(
        url.starts_with("https://slack.com/oauth/v2/authorize?client_id=1234.5678&"),
        "{url}"
    );
    assert_eq!(query(&url, "scope"), "incoming-webhook");
    assert!(!url.contains(THEIR_SECRET) && !url.contains("code_challenge"), "{url}");
    let answer = format!("code=the-code&state={}", query(&url, "state"));
    at_their_server(&app, &person, Some((&started, answer)))
        .await
        .assert_redirect_to("/notifications")
        .assert_session_has(
            "status",
            "Slack is connected. Tollgate writes to #deploys in Acme from now on.",
        );
    assert_eq!(address(&setting(&person).await?.unwrap()), Some(ADDRESS));

    // One channel's address is all that is kept.
    let mut rows: Vec<String> = db::table("sessions").pluck("payload").await?;
    rows.extend(
        db::table("notification_settings")
            .pluck::<String>("slack_webhook")
            .await?,
    );
    rows.extend(
        db::table("notification_settings")
            .pluck::<String>("slack_channel")
            .await?,
    );
    let rows = rows.join(" ");
    assert!(!rows.contains(THEIR_SECRET) && !rows.contains("xoxb-"));

    // Slack says no with a 200.
    for (error, problem) in [
        ("invalid_code", "Slack didn't accept the sign-in. Connect it again."),
        (
            "bad_client_secret",
            "Slack doesn't know this server's app. Whoever runs it checks the app's ID and secret.",
        ),
        ("internal_error", "Slack didn't answer. Try again in a moment."),
        ("ratelimited", "Slack didn't answer. Try again in a moment."),
    ] {
        let _http = slack_itself(json!({ "ok": false, "error": error }));
        let started = at_their_server(&app, &person, None).await;
        let answer = format!("code=the-code&state={}", query(&there(&started), "state"));
        at_their_server(&app, &person, Some((&started, answer)))
            .await
            .assert_session_has("problem", problem);
    }
    Ok(())
}

/// Slack sends people back only over HTTPS, and Tollgate's sign-in server only to their own
/// computer.
#[laravel::test(app = with_an_app_of_their_own)]
async fn a_server_without_https_takes_an_address(app: Application) -> laravel::Result<()> {
    let (_, person) = alone().await?;
    let page = page_at(&app, THEIR_HOST, &person).await;
    page.assert_dont_see(THEIR_SECRET)
        .assert_inertia()
        .equals("one_press.slack", Value::Null);
    press_at(THEIR_HOST, &app, &person, json!({}))
        .await
        .assert_unprocessable()
        .assert_invalid_messages(&[(
            "slack",
            "Paste a channel's address instead. Slack can't send you back here.",
        )]);
    let page = page_at(&app, HOST, &person).await;
    page.assert_inertia().equals("one_press.slack", "relayed");
    Ok(())
}
