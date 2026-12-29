//! Acceptance: whoever sets Tollgate up connects GitHub by allowing it there, without
//! ever seeing a token. GitHub makes a private app for them that has only the
//! permissions Tollgate uses, and hands its key straight to Tollgate. What comes back in
//! the browser's address decides nothing: it must belong to the sign-in this person
//! started, and which repositories the app is on is asked of GitHub itself.

mod common;

use std::sync::{Arc, Mutex};

use app::integrations::Connection;
use app::models::{CodeHost, GithubAppSetup, Integration, Organization, Project, Provider, Role, User};
use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der};
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::RsaKeyPair;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use common::member;
use common::sign_in::{Before, page_of};
use common::spans::Spans;

const HOST: &str = "localhost:8000";

/// A key as GitHub hands it out, made here so no scanner takes a test for a leak.
fn private_key() -> String {
    let key = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
    let der: Pkcs8V1Der = key.as_der().unwrap();
    let kind = "PRIVATE KEY";
    format!(
        "-----BEGIN {kind}-----\n{}\n-----END {kind}-----\n",
        STANDARD.encode(der.as_ref())
    )
}

/// GitHub, with an app that is installed once `installed` says so.
struct Github {
    key: String,
    installations: Arc<Mutex<Value>>,
    http: HttpFake,
}

impl Github {
    fn new() -> Github {
        let key = private_key();
        let installations = Arc::new(Mutex::new(json!([])));
        let (pem, listed) = (key.clone(), installations.clone());
        let http = client::fake()
            .with(
                "api.github.com/app-manifests/the-code/conversions",
                move |_: &Request| {
                    client::response().status(201).json(json!({
                        "id": 12345,
                        "slug": "tollgate-ab12cd",
                        "pem": pem,
                        "client_id": "Iv23.client",
                        "client_secret": "client-secret-never-kept",
                        "webhook_secret": "webhook-secret-never-kept",
                        "html_url": "https://github.com/settings/apps/tollgate-ab12cd",
                        "owner": { "login": "dev" },
                    }))
                },
            )
            .with("api.github.com/app-manifests/*", |_: &Request| {
                client::response()
                    .status(404)
                    .json(json!({ "message": "secret-in-a-body" }))
            })
            .with("api.github.com/app/installations", move |_: &Request| {
                client::response().status(200).json(listed.lock().unwrap().clone())
            })
            .with(
                "api.github.com/app/installations/99/access_tokens",
                json!({ "token": "ghs_installation" }),
            )
            .with(
                "api.github.com/installation/repositories*",
                json!({ "total_count": 2, "repositories": [
                    { "full_name": "dev/parking-fees", "default_branch": "trunk", "archived": false },
                    { "full_name": "dev/old", "default_branch": "main", "archived": true },
                ] }),
            )
            .with("api.github.com/user", json!({ "login": "dev" }))
            .with("api.github.com/user/repos*", json!([]))
            .with("api.github.com/repos/dev/*", |request: &Request| {
                let path = request.url().split_once("/repos/dev/").unwrap().1;
                let file = |path: &str| json!({ "path": path, "type": "blob" });
                let folder = |path: &str| json!({ "path": path, "type": "tree" });
                let ok = |body: Value| client::response().status(200).json(body);
                match path {
                    "parking-fees" => ok(json!({ "full_name": "dev/Parking-Fees", "default_branch": "trunk" })),
                    "parking-fees/git/trees/HEAD?recursive=1" => ok(json!({ "truncated": false, "tree": [
                        file("package.json"),
                        folder("src"),
                        file("src/fees.js"),
                        folder("test"),
                        file("test/fees.test.js"),
                    ] })),
                    "huge" => ok(json!({ "full_name": "dev/huge", "default_branch": "main" })),
                    "huge/git/trees/HEAD?recursive=1" => ok(json!({ "truncated": true, "tree": [
                        file("Cargo.toml"),
                        file("spec/a.rs"),
                    ] })),
                    "empty" => ok(json!({ "full_name": "dev/empty", "default_branch": "main" })),
                    "empty/git/trees/HEAD?recursive=1" => client::response()
                        .status(409)
                        .json(json!({ "message": "secret-in-a-body" })),
                    "down" => client::response().status(502).body("secret-in-a-body"),
                    _ => client::response()
                        .status(404)
                        .json(json!({ "message": "secret-in-a-body" })),
                }
            })
            .prevent_stray_requests();
        Github {
            key,
            installations,
            http,
        }
    }

    /// On the person's own account, and after they opened the app up, on a stranger's.
    fn install(&self) {
        *self.installations.lock().unwrap() = json!([{
            "id": 666,
            "app_id": 12345,
            "account": { "login": "stranger" },
            "repository_selection": "all",
            "html_url": "https://github.com/settings/installations/666",
            "suspended_at": null,
        }, {
            "id": 99,
            "app_id": 12345,
            "account": { "login": "dev" },
            "repository_selection": "selected",
            "html_url": "https://github.com/settings/installations/99",
            "suspended_at": null,
        }]);
    }
}

/// GitHub connected through the app, as one click leaves it.
async fn connected(organization: &Organization, github: &Github) -> laravel::Result<()> {
    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({ "app_id": "12345", "installation_id": "99", "account": "dev" }),
        token: github.key.clone(),
    })
    .await?;
    Ok(())
}

async fn alone() -> laravel::Result<(Organization, User)> {
    let organization = Organization::factory().create().await?;
    let person = member(&organization, Role::ChiefEngineer).await?;
    Ok((organization, person))
}

fn app_path(organization: &Organization) -> String {
    format!("/organizations/{}/github-app", organization.id)
}

fn installation_path(organization: &Organization) -> String {
    format!("/organizations/{}/github-installation", organization.id)
}

/// Presses Connect, and returns what the browser takes to GitHub and the state it holds.
async fn start(app: &Application, organization: &Organization, user: &User) -> (TestResponse, Value, String) {
    let started = app
        .post(app_path(organization))
        .header("host", HOST)
        .acting_as(user)
        .json(json!({}))
        .await;
    started.assert_ok();
    let answer = started.json();
    let state = answer["url"]
        .as_str()
        .unwrap()
        .split_once("?state=")
        .unwrap()
        .1
        .to_string();
    (started, answer, state)
}

async fn come_back(
    app: &Application,
    from: &TestResponse,
    organization: &Organization,
    user: &User,
    query: &str,
) -> TestResponse {
    app.get(format!("{}?{query}", app_path(organization)))
        .header("host", HOST)
        .with_cookies_from(from)
        .acting_as(user)
        .await
}

async fn integration(organization: &Organization) -> laravel::Result<Option<Integration>> {
    Integration::query()
        .filter(Integration::organization_id.eq(organization.id))
        .filter(Integration::provider.eq(Provider::Github))
        .first()
        .await
}

async fn setups() -> laravel::Result<u64> {
    GithubAppSetup::query().count().await
}

#[laravel::test(app = common::app)]
async fn allowing_tollgate_on_github_connects_it_without_a_token(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let github = Github::new();

    let (started, answer, state) = start(&app, &organization, &person).await;
    assert!(
        answer["url"]
            .as_str()
            .unwrap()
            .starts_with("https://github.com/settings/apps/new?state="),
        "{answer}"
    );
    assert!(state.len() >= 32);
    let manifest: Value = serde_json::from_str(answer["manifest"].as_str().unwrap()).unwrap();
    assert_eq!(manifest["public"], json!(false), "nobody else can install it");
    assert_eq!(
        manifest["default_permissions"],
        json!({ "contents": "write", "pull_requests": "write", "statuses": "write", "checks": "read", "actions": "read", "issues": "write" }),
        "only what Tollgate uses: no workflows, no administration"
    );
    assert_eq!(
        manifest["hook_attributes"]["active"],
        json!(false),
        "GitHub sends nothing here"
    );
    assert_eq!(manifest["default_events"], json!([]));
    assert!(manifest["name"].as_str().unwrap().len() <= 34);
    let here = format!("http://{HOST}");
    assert_eq!(
        manifest["redirect_url"],
        json!(format!("{here}{}", app_path(&organization)))
    );
    assert_eq!(
        manifest["setup_url"],
        json!(format!("{here}{}", installation_path(&organization)))
    );
    github.http.assert_nothing_sent();

    // GitHub made the app and hands over its key, once, for the code.
    let made = come_back(
        &app,
        &started,
        &organization,
        &person,
        &format!("code=the-code&state={state}"),
    )
    .await;
    made.assert_redirect_to("https://github.com/apps/tollgate-ab12cd/installations/new");
    github
        .http
        .assert_sent(|request| request.url().ends_with("/app-manifests/the-code/conversions"));
    assert!(
        integration(&organization).await?.is_none(),
        "the app is on no repository yet"
    );
    let stored: Option<String> = laravel::db::table("github_app_setups").value("private_key").await?;
    assert!(!stored.unwrap().contains("PRIVATE KEY"), "encrypted at rest");
    let waiting = app.get("/integrations").acting_as(&person).await;
    waiting
        .assert_ok()
        .assert_dont_see("PRIVATE KEY")
        .assert_dont_see("never-kept");
    waiting
        .assert_inertia()
        .equals("github_setups.0.slug", "tollgate-ab12cd")
        .equals("github_setups.0.organization_id", organization.id);

    // The address names an installation of someone else's. Only GitHub's own answer counts.
    github.install();
    let done = app
        .get(format!(
            "{}?installation_id=666&setup_action=install",
            installation_path(&organization)
        ))
        .acting_as(&person)
        .await;
    done.assert_redirect_to(page_of(&organization))
        .assert_session_has("status", "GitHub is connected.");
    let connected = integration(&organization).await?.expect("GitHub is connected");
    assert_eq!(connected.settings["app_id"], json!("12345"));
    assert_eq!(connected.settings["installation_id"], json!("99"));
    assert_eq!(connected.settings["account"], json!("dev"));
    assert_eq!(connected.token.as_ref().unwrap().to_string(), github.key);
    assert_eq!(setups().await?, 0, "the key is kept in one place");

    let connection = Connection::for_organization(organization.id, Provider::Github).await?;
    assert!(connection.git_authorization().is_some());
    github
        .http
        .assert_sent(|request| request.url().ends_with("/app/installations/99/access_tokens"));
    github.http.assert_not_sent(|request| {
        request.url().contains("666") || String::from_utf8_lossy(request.body()).contains("PRIVATE KEY")
    });

    let page = app.get("/integrations").acting_as(&person).await;
    page.assert_ok()
        .assert_dont_see("PRIVATE KEY")
        .assert_dont_see("never-kept");
    page.assert_inertia()
        .equals("integrations.0.settings.account", "dev")
        .equals("integrations.0.has_token", true)
        .has_count("github_setups", 0);
    // Coming back after choosing other repositories changes nothing.
    app.get(format!("{}?setup_action=update", installation_path(&organization)))
        .acting_as(&person)
        .await
        .assert_redirect_to(page_of(&organization))
        .assert_session_has("status", "GitHub is connected.");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_answer_from_github_counts_once_and_only_for_who_asked(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let other = Organization::factory().create().await?;
    create!(app::models::Membership {
        organization_id: other.id,
        user_id: person.id,
        role: Role::ChiefEngineer,
    })
    .await?;
    let colleague = member(&organization, Role::ChiefEngineer).await?;
    let github = Github::new();
    let refused = "That answer from GitHub is not from a connection you started. Start again.";

    // Someone else's app, slipped into this person's browser.
    let (started, _, state) = start(&app, &organization, &person).await;
    for query in [
        "code=the-code",
        "code=the-code&state=",
        "code=the-code&state=made-up",
        "state=made-up",
    ] {
        come_back(&app, &started, &organization, &person, query)
            .await
            .assert_redirect_to(page_of(&organization))
            .assert_session_has("problem", refused);
    }
    // For another organization, or answered by another person.
    let answer = format!("code=the-code&state={state}");
    come_back(&app, &started, &other, &person, &answer)
        .await
        .assert_session_has("problem", refused);
    come_back(&app, &started, &organization, &colleague, &answer)
        .await
        .assert_session_has("problem", refused);
    github.http.assert_nothing_sent();
    assert_eq!(setups().await?, 0);

    // Too late: GitHub's code lasts an hour.
    app.travel(61.minutes());
    come_back(&app, &started, &organization, &person, &answer)
        .await
        .assert_session_has("problem", refused);
    app.travel_back();
    github.http.assert_nothing_sent();

    // Once it is used, it is used up.
    let (started, _, state) = start(&app, &organization, &person).await;
    let answer = format!("code=the-code&state={state}");
    let made = come_back(&app, &started, &organization, &person, &answer).await;
    made.assert_redirect_to("https://github.com/apps/tollgate-ab12cd/installations/new");
    come_back(&app, &made, &organization, &person, &answer)
        .await
        .assert_session_has("problem", refused);
    assert_eq!(setups().await?, 1);
    Ok(())
}

fn with_sessions_in_the_database() -> Application {
    app::testing::configure()
        .with_env("SESSION_DRIVER", "database")
        .create()
}

#[laravel::test(app = with_sessions_in_the_database)]
async fn a_page_that_asks_meanwhile_loses_no_connection(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _github = Github::new();
    let page = app.get("/integrations").header("host", HOST).acting_as(&person).await;
    let before = Before::now().await?;
    let started = app
        .post(app_path(&organization))
        .header("host", HOST)
        .with_cookies_from(&page)
        .acting_as(&person)
        .json(json!({}))
        .await;
    before.is_written_back().await?;
    let url = started.json()["url"].as_str().unwrap().to_string();
    let state = url.split_once("?state=").unwrap().1;
    come_back(
        &app,
        &started,
        &organization,
        &person,
        &format!("code=the-code&state={state}"),
    )
    .await
    .assert_session_missing("problem");
    assert_eq!(setups().await?, 1);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn what_worked_before_keeps_working_until_the_new_connection_does(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({}),
        token: "the-old-token".to_string(),
    })
    .await?;
    let github = Github::new();
    let token = async || -> laravel::Result<String> {
        Ok(integration(&organization).await?.unwrap().token.unwrap().to_string())
    };

    // GitHub no longer knows the code.
    let (started, _, state) = start(&app, &organization, &person).await;
    let lost = come_back(
        &app,
        &started,
        &organization,
        &person,
        &format!("code=stale&state={state}"),
    )
    .await;
    lost.assert_redirect_to(page_of(&organization))
        .assert_session_has("problem", "GitHub did not hand over the app. Start again.");
    assert_eq!((token().await?, setups().await?), ("the-old-token".to_string(), 0));

    // The app exists, but no repository was chosen, or an owner still has to allow it.
    let (started, _, state) = start(&app, &organization, &person).await;
    come_back(
        &app,
        &started,
        &organization,
        &person,
        &format!("code=the-code&state={state}"),
    )
    .await;
    app.get(installation_path(&organization))
        .acting_as(&person)
        .await
        .assert_redirect_to(page_of(&organization))
        .assert_session_has(
            "status",
            "Almost there: choose on GitHub which repositories Tollgate may use.",
        );
    assert_eq!((token().await?, setups().await?), ("the-old-token".to_string(), 1));

    github.install();
    app.get(installation_path(&organization)).acting_as(&person).await;
    assert_eq!((token().await?, setups().await?), (github.key.clone(), 0));

    // A token pasted on its card takes the app's place. Saving without one keeps the app.
    let organization_id = organization.id.to_string();
    let id = integration(&organization).await?.unwrap().id.to_string();
    let save = |token: &'static str| {
        app.post("/integrations").acting_as(&person).form([
            ("organization_id", organization_id.as_str()),
            ("integration_id", id.as_str()),
            ("provider", "github"),
            ("token", token),
        ])
    };
    save("").await.assert_redirect();
    let kept = integration(&organization).await?.unwrap();
    assert_eq!(kept.settings["installation_id"], json!("99"));
    assert_eq!(kept.token.unwrap().to_string(), github.key);
    save("a-new-token").await.assert_redirect();
    let replaced = integration(&organization).await?.unwrap();
    assert_eq!(replaced.settings["app_id"], Value::Null);
    assert_eq!(replaced.settings["account"], Value::Null);
    assert_eq!(replaced.token.unwrap().to_string(), "a-new-token");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_app_takes_no_tokens_place_that_carries_more(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    // Someone's token reaches their employer's repositories too. Their app won't.
    let token = create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({ "who": "dev" }),
        token: "the-old-token".to_string(),
    })
    .await?;
    let on = async |name: &str, repo: &str| {
        create!(Project {
            organization_id: organization.id,
            name,
            code_host: CodeHost::Github,
            integration_id: Some(token.id),
            repo,
            default_branch: "main",
            data_class: "internal",
            image: common::IMAGE,
            agent_command: vec!["true".to_string()],
        })
        .await
    };
    let own = on("site", "dev/site").await?;
    let mut works = on("shop", "acme/shop").await?;
    let github = Github::new();
    let (started, _, state) = start(&app, &organization, &person).await;
    let answer = format!("code=the-code&state={state}");
    come_back(&app, &started, &organization, &person, &answer).await;
    github.install();

    app.get(installation_path(&organization))
        .acting_as(&person)
        .await
        .assert_redirect_to(page_of(&organization))
        .assert_session_has(
            "problem",
            "Nothing changed. The new connection reaches only dev's own repositories, so shop would stop. Connect the \
             account that owns its repository and choose it for shop first.",
        );
    let kept = integration(&organization).await?.unwrap();
    assert_eq!(kept.token.unwrap().to_string(), "the-old-token");
    assert_eq!(setups().await?, 1, "it can still be finished");

    // Once nothing would stop, it takes the token's place.
    update!(works {
        integration_id: None::<u64>
    })
    .await?;
    app.get(installation_path(&organization))
        .acting_as(&person)
        .await
        .assert_session_missing("problem");
    let kept = integration(&organization).await?.unwrap();
    assert_eq!(
        (kept.id, kept.token.unwrap().to_string()),
        (token.id, github.key.clone())
    );
    assert_eq!(Project::find_or_fail(own.id).await?.integration_id, Some(token.id));
    assert_eq!(setups().await?, 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_app_that_is_given_up_leaves_no_key_behind(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _github = Github::new();
    let organization_id = organization.id.to_string();
    let save = |token: &'static str| {
        app.post("/integrations").acting_as(&person).form([
            ("organization_id", organization_id.as_str()),
            ("provider", "github"),
            ("token", token),
        ])
    };
    let make = async || {
        let (started, _, state) = start(&app, &organization, &person).await;
        let answer = format!("code=the-code&state={state}");
        come_back(&app, &started, &organization, &person, &answer).await;
    };

    // They pasted a token instead of choosing repositories.
    make().await;
    assert_eq!(setups().await?, 1);
    save("a-token").await.assert_redirect();
    assert_eq!(setups().await?, 0);

    // They disconnected GitHub.
    make().await;
    let connected = integration(&organization).await?.unwrap();
    app.delete(format!("/integrations/{}", connected.id))
        .acting_as(&person)
        .await;
    assert_eq!(setups().await?, 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_app_for_a_github_organization_is_made_there(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let begin = |owner: &'static str| {
        app.post(app_path(&organization))
            .header("host", HOST)
            .acting_as(&person)
            .json(json!({ "owner": owner }))
    };
    let url = begin("acme-corp").await.json()["url"].as_str().unwrap().to_string();
    assert!(
        url.starts_with("https://github.com/organizations/acme-corp/settings/apps/new?state="),
        "{url}"
    );
    for owner in ["acme/../../evil", "acme corp", "-acme", "acme?x=1", "a.b"] {
        begin(owner).await.assert_status(422);
    }
    Ok(())
}

/// A company's own GitHub, which has its API elsewhere. `page` is the app's there, as it
/// says itself.
fn companys_own(api: &'static str, page: &'static str) -> HttpFake {
    let key = private_key();
    client::fake()
        .with(
            &format!("{api}/app-manifests/the-code/conversions"),
            move |_: &Request| {
                client::response().status(201).json(json!({
                    "id": 12345,
                    "slug": "tollgate-ab12cd",
                    "pem": key,
                    "html_url": page,
                    "owner": { "login": "dev" },
                }))
            },
        )
        .with(
            &format!("{api}/app/installations"),
            json!([{
                "id": 99,
                "app_id": 12345,
                "account": { "login": "dev" },
                "repository_selection": "selected",
                "html_url": format!("{}/settings/installations/99", origin(page)),
                "suspended_at": null,
            }]),
        )
        .with(
            &format!("{api}/app/installations/99/access_tokens"),
            json!({ "token": "ghs_installation" }),
        )
        // It shows nobody anything who isn't signed in.
        .with(&format!("{api}/meta"), 401)
        .prevent_stray_requests()
}

fn origin(page: &str) -> String {
    page.split('/').take(3).collect::<Vec<_>>().join("/")
}

/// Presses Connect for the GitHub at `server`.
async fn start_at(app: &Application, organization: &Organization, user: &User, server: &str) -> TestResponse {
    app.post(app_path(organization))
        .header("host", HOST)
        .acting_as(user)
        .json(json!({ "server": server }))
        .await
}

fn code_for(started: &TestResponse) -> String {
    started.assert_ok();
    let answer = started.json();
    let state = answer["url"].as_str().unwrap().split_once("?state=").unwrap().1;
    format!("code=the-code&state={state}")
}

#[laravel::test(app = common::app)]
async fn a_company_with_its_own_github_connects_it_the_same_way(app: Application) -> laravel::Result<()> {
    for (typed, server, api, page) in [
        (
            "https://github.example.com/",
            "https://github.example.com",
            "github.example.com/api/v3",
            "https://github.example.com/github-apps/tollgate-ab12cd",
        ),
        (
            "https://acme.ghe.com",
            "https://acme.ghe.com",
            "api.acme.ghe.com",
            "https://acme.ghe.com/apps/tollgate-ab12cd",
        ),
    ] {
        let (organization, person) = alone().await?;
        let http = companys_own(api, page);
        let started = start_at(&app, &organization, &person, typed).await;
        let query = code_for(&started);
        let address = started.json()["url"].as_str().unwrap().to_string();
        assert!(
            address.starts_with(&format!("{server}/settings/apps/new?state=")),
            "{address}"
        );

        // The key comes from that server, and nobody else is asked for it.
        let choose = format!("{page}/installations/new");
        come_back(&app, &started, &organization, &person, &query)
            .await
            .assert_redirect_to(&choose);
        let waiting = app.get("/integrations").acting_as(&person).await;
        waiting.assert_ok().assert_dont_see("PRIVATE KEY");
        waiting.assert_inertia().equals("github_setups.0.install_url", choose);

        app.get(installation_path(&organization))
            .acting_as(&person)
            .await
            .assert_redirect_to(page_of(&organization))
            .assert_session_has("status", "GitHub is connected.");
        let kept = integration(&organization).await?.expect("their GitHub is connected");
        assert_eq!(kept.settings["url"], json!(server));
        assert_eq!(
            kept.settings["manage_url"],
            json!(format!("{server}/settings/installations/99"))
        );
        assert_eq!(
            kept.named(),
            format!("dev on {}", server.trim_start_matches("https://"))
        );
        let connection = Connection::for_organization(organization.id, Provider::Github).await?;
        assert_eq!(connection.api_url, format!("https://{api}"));
        assert_eq!(setups().await?, 0);
        http.assert_not_sent(|request| !request.url().starts_with(&format!("https://{api}/")));
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_app_is_only_made_at_a_servers_plain_address(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let github = Github::new();
    for server in [
        "http://github.example.com",
        "github.example.com",
        "https://",
        "https://dev@github.example.com",
        "https://github.example.com/acme",
        "https://github.example.com?x=1",
        "https://github.example.com#x",
        "https://github.example.com\\@example.org",
        "https://github example.com",
        "https://github.example.com:port",
        "https://github..example.com",
        "javascript:alert(1)",
    ] {
        start_at(&app, &organization, &person, server)
            .await
            .assert_unprocessable()
            .assert_invalid(&["server"]);
    }
    // Everyone's GitHub by its name is no server of their own.
    for server in ["https://github.com", "https://GitHub.com/", " "] {
        let started = start_at(&app, &organization, &person, server).await;
        started.assert_ok();
        let url = started.json()["url"].as_str().unwrap().to_string();
        assert!(url.starts_with("https://github.com/settings/apps/new?state="), "{url}");
    }
    github.http.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn no_app_is_made_at_a_github_tollgate_cant_reach(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    // The person's browser may reach it all the same.
    let _http = client::fake()
        .with("github.example.com/*", client::failed_connection())
        .prevent_stray_requests();
    start_at(&app, &organization, &person, "https://github.example.com")
        .await
        .assert_unprocessable()
        .assert_invalid(&["server"])
        .assert_see(OUT_OF_REACH);
    Ok(())
}

const OUT_OF_REACH: &str = "Tollgate can't reach github.example.com from the computer it runs on. Check that computer's \
                            connection, its VPN, and that it trusts the server's certificate.";

#[laravel::test(app = common::app)]
async fn a_github_that_falls_silent_meanwhile_leads_to_no_error_page(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let spans = Spans::default();
    let _capture = spans.capture();
    for (conversion, says) in [
        (client::failed_connection(), OUT_OF_REACH),
        // Something in front of it answers for it.
        (
            client::response()
                .status(200)
                .body("<h1>Sign in to the VPN</h1>")
                .into(),
            "GitHub did not hand over the app. Start again.",
        ),
    ] {
        let _http = client::fake()
            .with("github.example.com/api/v3/meta", 200)
            .with("github.example.com/api/v3/app-manifests/*", conversion)
            .prevent_stray_requests();
        let started = start_at(&app, &organization, &person, "https://github.example.com").await;
        come_back(&app, &started, &organization, &person, &code_for(&started))
            .await
            .assert_redirect_to(page_of(&organization))
            .assert_session_has("problem", says);
        assert_eq!(setups().await?, 0);
    }
    let logged = spans.text();
    assert!(logged.contains("github.example.com"), "the calls are traced");
    assert!(!logged.contains("the-code"), "whoever has the code gets the app's key");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_app_waits_while_its_github_doesnt_answer(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let http = companys_own(
        "github.example.com/api/v3",
        "https://github.example.com/github-apps/tollgate-ab12cd",
    );
    let started = start_at(&app, &organization, &person, "https://github.example.com").await;
    come_back(&app, &started, &organization, &person, &code_for(&started)).await;
    drop(http);

    for answer in [client::failed_connection(), 503.into()] {
        let _http = client::fake()
            .with("github.example.com/*", answer)
            .prevent_stray_requests();
        app.get(installation_path(&organization))
            .acting_as(&person)
            .await
            .assert_redirect_to(page_of(&organization))
            .assert_session_has(
                "problem",
                "github.example.com didn't say where the app is installed. Press \"I already chose them\" in a moment.",
            );
        assert_eq!(setups().await?, 1, "nothing has to be done again");
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn repositories_are_chosen_at_the_server_that_made_the_app(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    // It names a page of somebody else's.
    let _http = companys_own(
        "github.example.com/api/v3",
        "https://example.org/github-apps/tollgate-ab12cd",
    );
    let started = start_at(&app, &organization, &person, "https://github.example.com").await;
    come_back(&app, &started, &organization, &person, &code_for(&started))
        .await
        .assert_redirect_to("https://github.example.com/github-apps/tollgate-ab12cd/installations/new");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_same_name_on_two_githubs_is_two_accounts(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let http = companys_own(
        "github.example.com/api/v3",
        "https://github.example.com/github-apps/tollgate-ab12cd",
    );
    let started = start_at(&app, &organization, &person, "https://github.example.com").await;
    come_back(&app, &started, &organization, &person, &code_for(&started)).await;
    assert_eq!(setups().await?, 1);
    drop(http);

    // Connecting dev on github.com doesn't settle the app made for dev on the company's.
    let _github = Github::new();
    let organization_id = organization.id.to_string();
    app.post("/integrations")
        .acting_as(&person)
        .form([
            ("organization_id", organization_id.as_str()),
            ("provider", "github"),
            ("token", "a-token"),
        ])
        .await
        .assert_redirect();
    assert!(integration(&organization).await?.is_some());
    assert_eq!(setups().await?, 1);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_who_manages_integrations_connects_or_disconnects(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let stranger = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    let connected = create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({}),
        token: "the-token".to_string(),
    })
    .await?;
    let github = Github::new();

    let path = format!("/integrations/{}", connected.id);
    // A stranger isn't told that the organization exists.
    for (user, status) in [(&engineer, 403), (&stranger, 404)] {
        app.post(app_path(&organization))
            .acting_as(user)
            .json(json!({}))
            .await
            .assert_status(status);
        for page in [app_path(&organization), installation_path(&organization)] {
            app.get(page).acting_as(user).await.assert_status(status);
        }
        app.delete(&path).acting_as(user).await.assert_status(status);
    }
    app.post(app_path(&organization))
        .token("tg_anything")
        .json(json!({}))
        .await
        .assert_forbidden();
    app.delete(&path).token("tg_anything").await.assert_forbidden();
    github.http.assert_nothing_sent();
    assert!(integration(&organization).await?.is_some());

    app.delete(&path)
        .acting_as(&person)
        .await
        .assert_session_has("status", "GitHub is disconnected and its token is deleted.");
    assert!(integration(&organization).await?.is_none());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_new_project_picks_from_the_repositories_tollgate_may_use(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let github = Github::new();
    connected(&organization, &github).await?;
    let account = integration(&organization).await?.unwrap();

    let page = app
        .get(format!("/organizations/{}/projects/create", organization.id))
        .acting_as(&person)
        .await;
    page.assert_ok().assert_inertia().missing("offered");
    github.http.assert_nothing_sent();
    page.assert_inertia().reload_only(&["offered"]).await.equals(
        "offered",
        json!({
            "host": "github",
            "integration_id": account.id,
            "repositories": [{ "name": "dev/parking-fees", "branch": "trunk" }],
        }),
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_repository_on_github_says_what_to_check_and_protect(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let github = Github::new();
    let look = |repository: &str| {
        app.get(format!(
            "/organizations/{}/projects/create?host=github&repository={repository}",
            organization.id
        ))
        .acting_as(&person)
    };

    // Before GitHub is connected there is nobody to ask.
    look("dev/parking-fees")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("found", Value::Null);
    github.http.assert_nothing_sent();

    connected(&organization, &github).await?;
    look("dev/parking-fees")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("found.repo", "dev/Parking-Fees")
        .equals("found.name", "Parking-Fees")
        .equals("found.branch", "trunk")
        .equals("found.stack", "node")
        .equals("found.check", "npm test")
        .equals("found.build", Value::Null)
        // The folder it really has, and folders don't count as files.
        .equals("found.protected", json!(["test/**", "**/*.test.*"]))
        .equals("found.files", 3)
        .equals("unread", Value::Null);

    // GitHub lists only part of a large one, so the usual places are added to what it named.
    look("dev/huge")
        .await
        .assert_inertia()
        .equals("found.stack", "rust")
        .equals(
            "found.protected",
            json!(["spec/**", ".github/**", "tests/**", "test/**", "**/*.test.*"]),
        );

    for (repository, problem) in [
        (
            "dev/unknown",
            "GitHub shows Tollgate no repository named dev/unknown. Check its name, or allow Tollgate to use it on GitHub.",
        ),
        (
            "dev/empty",
            "The repository has no commits yet. Tollgate works from what is committed.",
        ),
        ("dev/down", "GitHub didn't answer. Try again in a moment."),
        ("dev/../../user", "That isn't a repository's path. Use owner/name."),
    ] {
        look(repository)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("found", Value::Null)
            .equals("unread", problem);
    }
    github
        .http
        .assert_not_sent(|request| request.url().contains("..") || request.url().ends_with("/user"));
    Ok(())
}
