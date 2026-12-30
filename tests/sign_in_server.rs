//! Acceptance: Bitbucket lets only an app with a secret sign people in, and a secret in a
//! program that everyone can read would be none. Tollgate's sign-in server keeps it instead
//! (`sign-in-server/`), so on their own computer people connect Bitbucket with one press too.
//! Whoever runs Tollgate as a server can register an app of their own.
//!
//! A sign-in there reaches every workspace its person is in. Tollgate uses the one they chose
//! and carries no other's code with it.

mod common;

use std::future::Future;
use std::sync::{Arc, Mutex};

use app::integrations::Connection;
use app::integrations::secret_app::{App, Service};
use app::models::{CodeHost, Integration, Organization, Project, Provider, User};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::db;
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tollgate_core::connect::Mismatch;

use common::IMAGE;
use common::sign_in::{
    HOST, SECRET, allow, alone, bearer, choose, come_back, encoded, form_of, ok, page_of, press, press_at, query,
    question, refuse, stored, there, tokens,
};

const SERVER: &str = "https://sign-in.tollgate.test";
const RENEWED_BY_THE_SERVER: &str = "https://sign-in.tollgate.test/bitbucket/token";
const RENEWED_BY_BITBUCKET: &str = "https://bitbucket.org/site/oauth2/access_token";

fn with_the_server() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_SIGN_IN_SERVER", SERVER)
        .create()
}

/// The sign-in server's answers to a Tollgate, which has no secret to send.
fn server(name: &'static str) -> impl Fn(&Request) -> FakeResponse + Send + Sync {
    let tokens = tokens(name, &["client_id=tollgate"]);
    move |request: &Request| {
        assert!(request.header("authorization").is_none(), "Tollgate has no secret");
        // Where it runs, programs that don't say who they are can be turned away.
        assert!(request.has_header("user-agent", "Tollgate"));
        tokens(request)
    }
}

/// Bitbucket's own server for the person who signed in, with a repository in each workspace.
fn workspaces(names: &'static [&'static str]) -> impl Fn(&Request) -> FakeResponse + Send + Sync {
    move |request: &Request| {
        if !bearer(request, "bitbucket") {
            return refuse(401);
        }
        let path = request.url().split_once("/2.0/").unwrap().1;
        let path = path.split('?').next().unwrap();
        if path == "user/workspaces" {
            let listed = names.iter().map(|name| json!({ "workspace": { "slug": name } }));
            return ok(json!({ "pagelen": 100, "values": listed.collect::<Vec<_>>() }));
        }
        let name = path.strip_prefix("repositories/").unwrap_or_default();
        if !names.contains(&name) {
            return refuse(404);
        }
        ok(json!({ "values": [{ "full_name": format!("{name}/site"), "mainbranch": { "name": "main" } }] }))
    }
}

/// Bitbucket for someone who is in the workspaces `names`, behind Tollgate's sign-in server.
fn bitbucket(names: &'static [&'static str]) -> HttpFake {
    client::fake()
        .with("sign-in.tollgate.test/bitbucket/token", server("bitbucket"))
        .with("api.bitbucket.org/2.0/*", workspaces(names))
        .prevent_stray_requests()
}

async fn workspace(organization: &Organization, name: &str) -> laravel::Result<Option<Integration>> {
    let connected = app::integrations::accounts::of_organization(organization.id).await?;
    Ok(connected.into_iter().find(|one| one.account() == Some(name)))
}

/// Connects the workspace `name` of a person who is in several.
async fn connected(
    app: &Application,
    organization: &Organization,
    person: &User,
    names: &'static [&'static str],
    name: &str,
) -> laravel::Result<Integration> {
    let _http = bitbucket(names);
    let (started, _) = allow(app, organization, person, json!({ "provider": "bitbucket" })).await;
    if names.len() > 1 {
        choose(app, &started, person, name).await;
    }
    Ok(workspace(organization, name).await?.expect("it is connected"))
}

async fn on_bitbucket(organization: &Organization, repo: &str, through: &Integration) -> laravel::Result<Project> {
    create!(Project {
        organization_id: organization.id,
        name: repo,
        code_host: CodeHost::Bitbucket,
        integration_id: Some(through.id),
        repo: repo,
        default_branch: "main",
        data_class: "internal",
        image: IMAGE,
        agent_command: vec!["true".to_string()],
    })
    .await
}

/// A sign-in to acme that the app `client_id` was given at `token_url`, and that is over unless
/// it is renewed.
async fn signed_in(organization: &Organization, client_id: &str, token_url: &str) -> laravel::Result<Integration> {
    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Bitbucket,
        settings: json!({
            "organization": "acme",
            "who": "acme",
            "signed_in": true,
            "client_id": client_id,
            "token_url": token_url,
            "connected_at": laravel::now().timestamp(),
        }),
        token: json!({ "access": "bitbucket-0", "refresh": "refresh-0", "expires_at": 0 }).to_string(),
    })
    .await
}

fn renewed() -> FakeResponse {
    ok(json!({ "access_token": "bitbucket-1", "refresh_token": "refresh-1", "expires_in": 3600 }))
}

fn git_with(token: &str) -> Option<String> {
    Some(format!("Basic {}", STANDARD.encode(format!("x-token-auth:{token}"))))
}

async fn page_at(app: &Application, host: &str, person: &User) -> TestResponse {
    app.get("/integrations").header("host", host).acting_as(person).await
}

#[laravel::test(app = with_the_server)]
async fn bitbucket_is_connected_with_one_press(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let http = bitbucket(&["acme"]);
    let page = page_at(&app, HOST, &person).await;
    page.assert_ok()
        .assert_inertia()
        .equals("one_press.bitbucket", "relayed");

    let started = press(&app, &organization, &person, json!({ "provider": "bitbucket" })).await;
    let url = there(&started);
    assert!(
        url.starts_with("https://sign-in.tollgate.test/bitbucket/authorize?"),
        "{url}"
    );
    assert_eq!(query(&url, "client_id"), "tollgate");
    assert_eq!(query(&url, "response_type"), "code");
    assert_eq!(query(&url, "code_challenge_method"), "S256");
    assert_eq!(query(&url, "code_challenge").len(), 43);
    // Only its own answers go there, so no other server can pass itself off as Bitbucket.
    assert_eq!(
        query(&url, "redirect_uri"),
        encoded("http://localhost:8000/integrations/callback/bitbucket.org")
    );

    let answer = format!("code=the-code&state={}", query(&url, "state"));
    come_back(&app, &started, &person, &answer)
        .await
        .assert_redirect_to(page_of(&organization))
        .assert_session_has("status", "Bitbucket is connected.");
    let kept = stored(&organization, Provider::Bitbucket).await?.unwrap();
    assert_eq!(kept.account(), Some("acme"));
    assert_eq!(kept.settings["reaches"], json!("1 repository"));

    // It goes on by itself, and Git signs in with it as with a token.
    app.travel(2.hours());
    let connection = Connection::for_organization(organization.id, Provider::Bitbucket).await?;
    assert_eq!(connection.git_authorization(), git_with("bitbucket-2"));
    http.assert_not_sent(|request| request.url().contains("bitbucket.org/site/"));
    Ok(())
}

/// Every release keeps the address it came with, so Tollgate's server has to stay there.
#[laravel::test]
async fn tollgate_comes_with_the_address_of_its_server(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let started = press(&app, &organization, &person, json!({ "provider": "bitbucket" })).await;
    let url = there(&started);
    assert!(
        url.starts_with("https://connect.tollgate-app.workers.dev/bitbucket/authorize?client_id=tollgate&"),
        "{url}"
    );
    let started = app
        .post("/notifications/slack")
        .header("host", HOST)
        .json(json!({}))
        .acting_as(&person)
        .await;
    let url = there(&started);
    assert!(
        url.starts_with("https://connect.tollgate-app.workers.dev/slack/authorize?client_id=tollgate&"),
        "{url}"
    );
    Ok(())
}

/// Bitbucket for a company's own server has no such sign-in, and an app is no use without its
/// secret, which this page doesn't ask for.
#[laravel::test(app = with_the_server)]
async fn no_other_server_and_no_other_app_signs_people_in(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _http = bitbucket(&["acme"]);
    for elsewhere in ["https://bitbucket.example.com", "https://bitbucket.org.example.com"] {
        let given = json!({ "provider": "bitbucket", "url": elsewhere });
        press(&app, &organization, &person, given)
            .await
            .assert_unprocessable()
            .assert_invalid_messages(&[(
                "url",
                "Tollgate supports Bitbucket Cloud only: leave the address empty.",
            )]);
    }
    let given = json!({ "provider": "bitbucket", "url": "https://bitbucket.org/", "client_id": "an-app-of-theirs" });
    let started = press(&app, &organization, &person, given).await;
    assert_eq!(query(&there(&started), "client_id"), "tollgate");
    Ok(())
}

#[laravel::test(app = with_the_server)]
async fn a_person_in_several_workspaces_says_which_and_can_add_another(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _http = bitbucket(&["acme", "globex"]);
    let (started, back) = allow(&app, &organization, &person, json!({ "provider": "bitbucket" })).await;
    back.assert_session_missing("problem").assert_session_missing("status");
    assert!(stored(&organization, Provider::Bitbucket).await?.is_none());
    assert_eq!(
        question(&app, &started, &person).await,
        json!({
            "organization_id": organization.id,
            "provider": "bitbucket",
            "missing": null,
            "in_use": [],
            "choices": [{ "id": "acme", "name": "acme" }, { "id": "globex", "name": "globex" }],
        })
    );
    choose(&app, &started, &person, "globex")
        .await
        .assert_session_has("status", "Bitbucket is connected.");
    let globex = workspace(&organization, "globex").await?.unwrap();

    // A second workspace joins the first, and takes nothing from it.
    let _http = bitbucket(&["acme", "globex"]);
    let (started, _) = allow(&app, &organization, &person, json!({ "provider": "bitbucket" })).await;
    assert_eq!(question(&app, &started, &person).await["in_use"], json!(["globex"]));
    choose(&app, &started, &person, "acme")
        .await
        .assert_session_has("status", "Bitbucket is connected as acme, beside globex.");
    assert!(workspace(&organization, "acme").await?.is_some());
    let mut still = workspace(&organization, "globex").await?.unwrap();
    assert_eq!((still.id, &still.token), (globex.id, &globex.token));

    // One that stopped isn't in use. Choosing it connects it again.
    let mut settings = still.settings.clone();
    settings["problem"] = json!("Bitbucket ended Tollgate's sign-in.");
    update!(still { settings }).await?;
    let _http = bitbucket(&["acme", "globex"]);
    let (started, _) = allow(&app, &organization, &person, json!({ "provider": "bitbucket" })).await;
    assert_eq!(question(&app, &started, &person).await["in_use"], json!(["acme"]));
    choose(&app, &started, &person, "globex")
        .await
        .assert_session_has("status", "Bitbucket is connected as globex, beside acme.");
    let again = workspace(&organization, "globex").await?.unwrap();
    assert_eq!((again.id, &again.settings["problem"]), (globex.id, &Value::Null));

    // The setup helper can name one.
    let _http = bitbucket(&["acme", "globex", "initech"]);
    let named = json!({ "provider": "bitbucket", "organization": "initech" });
    let (_, back) = allow(&app, &organization, &person, named).await;
    back.assert_session_has("status", "Bitbucket is connected as initech, beside globex and acme.");
    let named = json!({ "provider": "bitbucket", "organization": "../../user" });
    press(&app, &organization, &person, named)
        .await
        .assert_unprocessable()
        .assert_invalid(&["organization"]);
    Ok(())
}

#[laravel::test(app = with_the_server)]
async fn a_person_in_no_workspace_is_told(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _http = bitbucket(&[]);
    let (_, back) = allow(&app, &organization, &person, json!({ "provider": "bitbucket" })).await;
    back.assert_session_has(
        "problem",
        "Bitbucket shows Tollgate no workspace for this account. Sign in there with the one that is in yours.",
    );
    assert!(stored(&organization, Provider::Bitbucket).await?.is_none());
    Ok(())
}

/// Its person can be in their own workspace and in those of several clients.
#[laravel::test(app = with_the_server)]
async fn a_sign_in_carries_only_the_workspace_it_is_for(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let acme = connected(&app, &organization, &person, &["acme", "globex"], "acme").await?;
    let carries = |repo: &str| acme.carries(organization.id, CodeHost::Bitbucket, repo);
    assert_eq!(carries("acme/site"), Ok(()));
    assert_eq!(carries("globex/site"), Err(Mismatch::Account));
    assert_eq!(carries("acme-2/site"), Err(Mismatch::Account));

    let own = on_bitbucket(&organization, "acme/site", &acme).await?;
    assert!(Connection::for_project(&own).await.is_ok());
    let other = on_bitbucket(&organization, "globex/site", &acme).await?;
    let refused = Connection::for_project(&other).await.err().unwrap().to_string();
    assert!(
        refused.contains("globex/site isn't one of acme's repositories"),
        "{refused}"
    );
    Ok(())
}

#[laravel::test(app = with_the_server)]
async fn a_sign_in_never_stops_what_a_token_carried(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let pasted = create!(Integration {
        organization_id: organization.id,
        provider: Provider::Bitbucket,
        settings: json!({ "organization": "acme", "who": "acme" }),
        token: "a-pasted-token",
    })
    .await?;
    let shared = on_bitbucket(&organization, "globex/site", &pasted).await?;
    let _http = bitbucket(&["acme"]);
    let (_, back) = allow(&app, &organization, &person, json!({ "provider": "bitbucket" })).await;
    back.assert_session_has(
        "problem",
        "Nothing changed. The new connection reaches only acme's own repositories, so globex/site would stop. \
         Connect the account that owns its repository and choose it for globex/site first.",
    );
    let kept = Integration::find_or_fail(pasted.id).await?;
    assert_eq!(kept.token.unwrap().to_string(), "a-pasted-token");

    shared.delete().await?;
    let _http = bitbucket(&["acme"]);
    let (_, back) = allow(&app, &organization, &person, json!({ "provider": "bitbucket" })).await;
    back.assert_session_missing("problem");
    let kept = Integration::find_or_fail(pasted.id).await?;
    assert_eq!(kept.settings["signed_in"], json!(true), "it takes the token's place");
    Ok(())
}

#[laravel::test(app = with_the_server)]
async fn a_workspace_is_renewed_only_by_someone_who_is_in_it(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let acme = connected(&app, &organization, &person, &["acme", "globex"], "acme").await?;
    connected(&app, &organization, &person, &["acme", "globex"], "globex").await?;
    let again = json!({ "provider": "bitbucket", "integration_id": acme.id });

    let _http = bitbucket(&["globex", "initech"]);
    let (started, back) = allow(&app, &organization, &person, again.clone()).await;
    back.assert_session_has(
        "problem",
        "Nothing changed. This account isn't in acme. Log in to Bitbucket with the one that is, then connect it again.",
    );
    assert_eq!(question(&app, &started, &person).await, Value::Null);
    let kept = Integration::find_or_fail(acme.id).await?;
    assert_eq!(kept.token, acme.token);

    // Of the several it reaches, there is only one this can be for.
    app.travel(5.minutes());
    let _http = bitbucket(&["globex", "acme"]);
    let (_, back) = allow(&app, &organization, &person, again).await;
    back.assert_session_has("status", "Bitbucket is connected as acme, beside globex.");
    let kept = Integration::find_or_fail(acme.id).await?;
    assert_ne!(kept.token, acme.token);
    Ok(())
}

/// The sign-in server sends people back only to their own computer.
#[laravel::test(app = with_the_server)]
async fn elsewhere_bitbucket_takes_a_token(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let http = bitbucket(&["acme"]);
    for host in ["tollgate.example.com", "192.168.1.5:8000", "localhost.evil.test"] {
        let page = page_at(&app, host, &person).await;
        page.assert_ok().assert_inertia().missing("one_press.bitbucket");
        // An ID alone is no help there.
        let given = json!({ "provider": "bitbucket", "client_id": "made-by-themselves" });
        press_at(host, &app, &organization, &person, given)
            .await
            .assert_unprocessable()
            .assert_invalid_messages(&[("provider", "Bitbucket takes only a token.")]);
    }
    http.assert_sent_count(0);
    Ok(())
}

fn with_a_server_anyone_can_listen_to() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_SIGN_IN_SERVER", "http://sign-in.example.com")
        .create()
}

#[laravel::test(app = with_a_server_anyone_can_listen_to)]
async fn a_sign_in_server_is_asked_only_where_nobody_listens(app: Application) -> laravel::Result<()> {
    let (_, person) = alone().await?;
    let page = page_at(&app, HOST, &person).await;
    page.assert_ok().assert_inertia().missing("one_press.bitbucket");
    Ok(())
}

fn without_a_sign_in_server() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_SIGN_IN_SERVER", "off")
        .create()
}

/// For a company whose sign-ins may not pass through anybody else's server.
#[laravel::test(app = without_a_sign_in_server)]
async fn the_sign_in_server_can_be_switched_off(app: Application) -> laravel::Result<()> {
    let (_, person) = alone().await?;
    let page = page_at(&app, HOST, &person).await;
    page.assert_ok().assert_inertia().missing("one_press.bitbucket");
    let page = app.get("/notifications").header("host", HOST).acting_as(&person).await;
    page.assert_ok().assert_inertia().equals("one_press.slack", Value::Null);
    Ok(())
}

/// As the server answers while Bitbucket, or its own app there, has a problem.
#[laravel::test(app = with_the_server)]
async fn a_sign_in_server_that_is_down_ends_no_sign_in(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    connected(&app, &organization, &person, &["acme"], "acme").await?;
    let says = Arc::new(Mutex::new((502, "temporarily_unavailable")));
    let answer = says.clone();
    let _http = client::fake()
        .with("sign-in.tollgate.test/bitbucket/token", move |_: &Request| {
            let (status, error) = *answer.lock().unwrap();
            if status == 200 {
                return renewed();
            }
            client::response()
                .status(status)
                .json(json!({ "error": error, "error_description": SECRET }))
        })
        .prevent_stray_requests();
    let reach = async || Connection::for_organization(organization.id, Provider::Bitbucket).await;
    let problem = async || -> laravel::Result<Value> {
        Ok(stored(&organization, Provider::Bitbucket).await?.unwrap().settings["problem"].clone())
    };

    // What there is still works for a few minutes.
    app.travel(57.minutes());
    assert_eq!(reach().await?.git_authorization(), git_with("bitbucket-1"));
    app.travel(2.hours());
    assert!(reach().await.is_err());
    assert_eq!(problem().await?, Value::Null);

    *says.lock().unwrap() = (400, "invalid_grant");
    assert!(reach().await.is_err());
    assert_eq!(
        problem().await?,
        json!("Bitbucket ended Tollgate's sign-in. Connect it again on the Integrations page.")
    );
    // Bitbucket was wrong, and takes it again.
    *says.lock().unwrap() = (200, "");
    reach().await?;
    assert_eq!(problem().await?, Value::Null);

    // What a check found is about something else, and a renewal doesn't put it right.
    let found = json!("Bitbucket shows this sign-in nothing by that name.");
    let mut kept = stored(&organization, Provider::Bitbucket).await?.unwrap();
    let mut settings = kept.settings.clone();
    settings["problem"] = found.clone();
    update!(kept { settings }).await?;
    app.travel(2.hours());
    reach().await?;
    assert_eq!(problem().await?, found);
    Ok(())
}

const THEIR_SECRET: &str = "the-secret-of-their-own-app";

#[laravel::test]
async fn an_app_of_their_own_needs_an_id_and_its_secret() {
    for (id, secret, there) in [
        ("their-own-app", THEIR_SECRET, true),
        ("their-own-app", "", false),
        ("", THEIR_SECRET, false),
        ("their own&scope=everything", THEIR_SECRET, false),
        // That is what Tollgate's own is called.
        ("tollgate", THEIR_SECRET, false),
    ] {
        // Nothing here reads a database, and five of them right after each other are slow to close.
        let app = app::testing::on_its_own_database()
            .with_env("TOLLGATE_BITBUCKET_APP_ID", id)
            .with_env("TOLLGATE_BITBUCKET_APP_SECRET", secret)
            .create();
        let found = app
            .scope(async || App::at(Service::Bitbucket, "https://tollgate.example.com").is_some())
            .await;
        assert_eq!(found, there, "{id:?} with {secret:?}");
    }
}

fn with_an_app_of_their_own() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_SIGN_IN_SERVER", SERVER)
        .with_env("TOLLGATE_BITBUCKET_APP_ID", "their-own-app")
        .with_env("TOLLGATE_BITBUCKET_APP_SECRET", THEIR_SECRET)
        .with_env("SESSION_DRIVER", "database")
        .with_env("CACHE_STORE", "database")
        .create()
}

/// Bitbucket's own sign-in, for an app that proves itself with its secret.
fn bitbucket_itself(names: &'static [&'static str]) -> HttpFake {
    let used = Mutex::new(0);
    client::fake()
        .with("bitbucket.org/site/oauth2/access_token", move |request: &Request| {
            let proof = format!("Basic {}", STANDARD.encode(format!("their-own-app:{THEIR_SECRET}")));
            assert!(request.has_header("authorization", &proof));
            let form = form_of(request);
            let mut used = used.lock().unwrap();
            let first = "grant_type=authorization_code&code=the-code&redirect_uri=http%3A%2F%2Ftollgate.example.com%2Fintegrations%2Fcallback%2Fbitbucket.org";
            let expected = match *used {
                0 => first.to_string(),
                used => format!("grant_type=refresh_token&refresh_token=refresh-{used}"),
            };
            assert_eq!(form, expected, "nothing Bitbucket's own pages don't name");
            *used += 1;
            ok(json!({
                "access_token": format!("bitbucket-{used}"),
                "refresh_token": format!("refresh-{used}"),
                "expires_in": 3600,
            }))
        })
        .with("api.bitbucket.org/2.0/*", workspaces(names))
        .prevent_stray_requests()
}

#[laravel::test(app = with_an_app_of_their_own)]
async fn a_server_with_an_app_of_its_own_goes_to_bitbucket_itself(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let http = bitbucket_itself(&["acme", "globex"]);
    let host = "tollgate.example.com";
    let page = page_at(&app, host, &person).await;
    page.assert_ok()
        .assert_dont_see(THEIR_SECRET)
        .assert_inertia()
        .equals("one_press.bitbucket", "back");

    let started = press_at(host, &app, &organization, &person, json!({ "provider": "bitbucket" })).await;
    let url = there(&started);
    assert!(
        url.starts_with("https://bitbucket.org/site/oauth2/authorize?client_id=their-own-app&"),
        "{url}"
    );
    assert!(!url.contains(THEIR_SECRET) && !url.contains("code_challenge"), "{url}");
    let answer = format!("code=the-code&state={}", query(&url, "state"));
    come_back(&app, &started, &person, &answer).await;
    // Neither what waits for the person's answer nor what is kept of it has the secret.
    let written = async || -> laravel::Result<String> {
        let mut rows: Vec<String> = db::table("sessions").pluck("payload").await?;
        rows.extend(db::table("cache").pluck::<String>("value").await?);
        rows.extend(db::table("integrations").pluck::<String>("settings").await?);
        rows.extend(db::table("organization_events").pluck::<String>("payload").await?);
        Ok(rows.join(" "))
    };
    assert!(!written().await?.contains(THEIR_SECRET));
    choose(&app, &started, &person, "acme")
        .await
        .assert_session_has("status", "Bitbucket is connected.");
    assert!(!written().await?.contains(THEIR_SECRET));

    app.travel(2.hours());
    let connection = Connection::for_organization(organization.id, Provider::Bitbucket).await?;
    assert_eq!(connection.git_authorization(), git_with("bitbucket-2"));
    http.assert_not_sent(|request| request.url().contains("sign-in.tollgate.test"));
    Ok(())
}

#[laravel::test(app = with_an_app_of_their_own)]
async fn whoever_runs_the_server_is_told_that_its_app_is_wrong(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let is_right = Arc::new(Mutex::new(false));
    let known = is_right.clone();
    let _http = client::fake()
        .with("bitbucket.org/site/oauth2/access_token", move |_: &Request| {
            if *known.lock().unwrap() {
                return renewed();
            }
            let said = json!({ "error": "invalid_client", "error_description": SECRET });
            client::response().status(401).json(said)
        })
        .prevent_stray_requests();
    let (_, back) = allow(&app, &organization, &person, json!({ "provider": "bitbucket" })).await;
    back.assert_session_has(
        "problem",
        "Bitbucket doesn't know this server's app. Whoever runs it checks the app's ID and secret.",
    );

    // The sign-ins that were made with it wait until it is right again.
    let kept = signed_in(&organization, "their-own-app", RENEWED_BY_BITBUCKET).await?;
    assert!(Connection::of(&kept).await.is_err());
    let settings = Integration::find_or_fail(kept.id).await?.settings;
    assert_eq!(settings["problem"], Value::Null);
    *is_right.lock().unwrap() = true;
    assert_eq!(
        Connection::of(&kept).await?.git_authorization(),
        git_with("bitbucket-1")
    );
    Ok(())
}

/// What one app was given is no other app's business, and no other server's.
#[laravel::test(app = with_an_app_of_their_own)]
async fn a_sign_in_is_renewed_only_where_it_was_made(_app: Application) -> laravel::Result<()> {
    let (organization, _) = alone().await?;
    let http = client::fake()
        .with("sign-in.tollgate.test/bitbucket/token", |request: &Request| {
            assert!(form_of(request).contains("refresh_token=refresh-0"));
            renewed()
        })
        .prevent_stray_requests();
    for (client_id, token_url) in [
        ("an-app-they-had-before", RENEWED_BY_BITBUCKET),
        ("their-own-app", RENEWED_BY_THE_SERVER),
        ("tollgate", "https://another-server.example.com/bitbucket/token"),
        ("tollgate", RENEWED_BY_BITBUCKET),
    ] {
        let kept = signed_in(&organization, client_id, token_url).await?;
        let refused = Connection::of(&kept).await.err().unwrap().to_string();
        assert_eq!(
            refused,
            "Bitbucket ended Tollgate's sign-in. Connect it again on the Integrations page."
        );
        kept.delete().await?;
    }
    http.assert_sent_count(0);

    // One from before they had an app of their own goes on as it was made.
    let kept = signed_in(&organization, "tollgate", RENEWED_BY_THE_SERVER).await?;
    assert_eq!(
        Connection::of(&kept).await?.git_authorization(),
        git_with("bitbucket-1")
    );
    Ok(())
}

/// Reads one request at `listener`, and answers it once `meanwhile` is done.
async fn answer(
    listener: &TcpListener,
    status: u16,
    said: Value,
    meanwhile: impl Future<Output = laravel::Result<()>>,
) -> laravel::Result<()> {
    let (mut stream, _) = listener.accept().await?;
    let mut asked = Vec::new();
    while !String::from_utf8_lossy(&asked).contains("client_id=tollgate") {
        assert!(stream.read_buf(&mut asked).await? > 0, "the request ended early");
    }
    meanwhile.await?;
    let said = said.to_string();
    let head = format!(
        "HTTP/1.1 {status} Answered\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        said.len()
    );
    stream.write_all(format!("{head}{said}").as_bytes()).await?;
    Ok(stream.shutdown().await?)
}

/// A renewal can take half a minute, and someone may connect the workspace anew meanwhile.
#[laravel::test]
async fn a_renewal_writes_nothing_over_a_new_connection() -> laravel::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let server = format!("http://{}", listener.local_addr()?);
    let app = app::testing::configure()
        .with_env("TOLLGATE_SIGN_IN_SERVER", &server)
        .create();
    app.scope(async || -> laravel::Result<()> {
        let (organization, _) = alone().await?;
        let access = json!({ "access_token": "bitbucket-1", "refresh_token": "refresh-1", "expires_in": 3600 });
        for (status, said, git) in [
            (200, access, git_with("bitbucket-1")),
            (400, json!({ "error": "invalid_grant" }), None),
        ] {
            let before = signed_in(&organization, "tollgate", &format!("{server}/bitbucket/token")).await?;
            let anew = async {
                let mut now = Integration::find_or_fail(before.id).await?;
                let mut settings = now.settings.clone();
                settings["connected_at"] = json!(laravel::now().timestamp() + 1.minute());
                update!(now {
                    settings,
                    token: "a-new-token"
                })
                .await?;
                Ok(())
            };
            let (reached, answered) = tokio::join!(Connection::of(&before), answer(&listener, status, said, anew));
            answered?;
            assert_eq!(reached.ok().and_then(|connection| connection.git_authorization()), git);
            let now = Integration::find_or_fail(before.id).await?;
            assert_eq!(now.token.as_ref().unwrap().to_string(), "a-new-token");
            assert_eq!(now.settings["problem"], Value::Null);

            // The new one may lead elsewhere, so whoever still holds the old one isn't given its token.
            let refused = Connection::of(&before).await.err().unwrap().to_string();
            assert_eq!(
                refused,
                "Bitbucket was connected anew or disconnected just now. Try again."
            );
            now.delete().await?;
        }
        Ok(())
    })
    .await
}
