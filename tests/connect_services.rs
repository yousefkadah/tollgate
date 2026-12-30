//! Acceptance: every other service connects the way GitHub does. Tollgate asks the
//! service before it keeps a token, so "Connected" means the service said yes; it shows
//! whose token it is and what it reaches; and a new project picks its repository from a
//! list and is looked inside, on every code host.
//!
//! GitLab, Linear, Azure DevOps and Sentry are connected by allowing Tollgate there, with
//! no token to copy. What comes back in the browser's address decides nothing unless it
//! answers the sign-in this person started.

mod common;

use std::sync::{Arc, Mutex};

use app::actions::restorations;
use app::integrations::Connection;
use app::models::{
    AgentRun, ByItself, CodeHost, Integration, Organization, PolicyRepository, Project, Provider, Role, RunMode,
    RunStatus, TicketWatch, User,
};
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use common::sign_in::page_of;
use common::{left_once, member};

const GOOD: &str = "a-good-token";
const KEY: &str = "0123456789abcdef0123456789abcdef";

fn ok(body: Value) -> FakeResponse {
    client::response().status(200).json(body)
}

/// Never shown or logged: a service's answer can echo what it was sent.
fn refuse(status: u16) -> FakeResponse {
    client::response()
        .status(status)
        .json(json!({ "message": "secret-in-a-body" }))
}

fn signed(request: &Request) -> bool {
    [
        format!("Bearer {GOOD}"),
        format!("Token token={GOOD}"),
        GOOD.to_string(),
        basic("", GOOD),
        basic("dev@example.com", GOOD),
    ]
    .iter()
    .any(|value| request.has_header("authorization", value))
}

fn basic(user: &str, password: &str) -> String {
    use base64::Engine;
    let pair = base64::engine::general_purpose::STANDARD.encode(format!("{user}:{password}"));
    format!("Basic {pair}")
}

/// All the services, which answer only [`GOOD`]. `status` makes every one of them fail.
struct Services {
    status: Arc<Mutex<Option<u16>>>,
    http: HttpFake,
}

impl Services {
    fn new() -> Services {
        let status = Arc::new(Mutex::new(None));
        let mut http = client::fake();
        for (host, answer) in [
            ("api.github.com/*", github as fn(&Request) -> FakeResponse),
            ("gitlab.com/api/v4/*", gitlab),
            ("dev.azure.com/contoso/*", azure_devops),
            ("api.bitbucket.org/2.0/*", bitbucket),
            ("acme.atlassian.net/rest/api/2/*", jira),
            ("api.linear.app/graphql", linear),
            ("sentry.io/api/0/*", sentry),
            ("api.pagerduty.com/*", pagerduty),
        ] {
            let failing = status.clone();
            http = http.with(host, move |request: &Request| {
                if let Some(status) = *failing.lock().unwrap() {
                    return refuse(status);
                }
                if !signed(request) {
                    return refuse(401);
                }
                answer(request)
            });
        }
        let failing = status.clone();
        http = http.with("api.datadoghq.com/*", move |request: &Request| {
            if let Some(status) = *failing.lock().unwrap() {
                return refuse(status);
            }
            // Datadog says 403 to keys it doesn't know.
            if !request.has_header("dd-api-key", KEY) || !request.has_header("dd-application-key", KEY) {
                return refuse(403);
            }
            ok(json!({ "monitors": [], "metadata": { "total_count": 240 } }))
        });
        Services {
            status,
            http: http.prevent_stray_requests(),
        }
    }

    fn fail(&self, status: Option<u16>) {
        *self.status.lock().unwrap() = status;
    }
}

fn after<'a>(request: &'a Request, base: &str) -> &'a str {
    request.url().split_once(base).map_or("", |(_, rest)| rest)
}

fn github(request: &Request) -> FakeResponse {
    match after(request, "api.github.com").split('?').next().unwrap() {
        "/user" => ok(json!({ "login": "dev" })),
        "/user/repos" => ok(json!([
            { "full_name": "dev/one", "default_branch": "main", "archived": false },
            { "full_name": "dev/two", "default_branch": "main", "archived": false },
        ])),
        _ => refuse(404),
    }
}

fn gitlab(request: &Request) -> FakeResponse {
    let path = after(request, "/api/v4").replace("%2F", "/");
    let file = |path: &str| json!({ "path": path, "type": "blob" });
    match path.as_str() {
        "/user" => ok(json!({ "username": "dev" })),
        path if path.starts_with("/projects?") => ok(json!([
            { "path_with_namespace": "acme/tools/fees", "default_branch": "trunk" },
            { "path_with_namespace": "acme/empty", "default_branch": null },
        ])),
        "/projects/acme/tools/fees" => {
            ok(json!({ "path_with_namespace": "acme/tools/Fees", "default_branch": "trunk" }))
        }
        "/projects/acme/empty" => ok(json!({ "path_with_namespace": "acme/empty", "default_branch": null })),
        path if path.starts_with("/projects/acme/tools/fees/repository/tree?") => ok(
            if path.contains("recursive=true") && !path.contains("&page=1&") && !path.ends_with("&page=1") {
                json!([])
            } else if path.contains("recursive=true") {
                json!([
                    file("package.json"),
                    { "path": "test", "type": "tree" },
                    file("test/fees.test.js"),
                    file(".gitlab-ci.yml"),
                ])
            } else {
                json!([file("package.json"), file(".gitlab-ci.yml")])
            },
        ),
        _ => refuse(404),
    }
}

fn azure_devops(request: &Request) -> FakeResponse {
    let path = after(request, "/contoso").replace("%20", " ");
    match path.split('?').next().unwrap() {
        "/_apis/git/repositories" => ok(json!({ "count": 3, "value": [
            { "name": "fees", "project": { "name": "Parking" }, "defaultBranch": "refs/heads/trunk" },
            { "name": "old", "project": { "name": "Parking" }, "defaultBranch": "refs/heads/main", "isDisabled": true },
            { "name": "empty", "project": { "name": "Parking" } },
        ] })),
        "/Parking/_apis/git/repositories/fees" => ok(json!({
            "name": "fees", "project": { "name": "Parking" }, "defaultBranch": "refs/heads/trunk",
        })),
        "/Parking/_apis/git/repositories/empty" => ok(json!({ "name": "empty", "project": { "name": "Parking" } })),
        "/Parking/_apis/git/repositories/fees/items" => {
            assert!(path.contains("recursionLevel=Full"), "{path}");
            assert!(path.contains("versionDescriptor.version=trunk"), "{path}");
            ok(json!({ "value": [
                { "path": "/", "isFolder": true, "gitObjectType": "tree" },
                { "path": "/package.json", "gitObjectType": "blob" },
                { "path": "/azure-pipelines.yml", "gitObjectType": "blob" },
                { "path": "/test", "isFolder": true, "gitObjectType": "tree" },
                { "path": "/test/fees.test.js", "gitObjectType": "blob" },
            ] }))
        }
        _ => refuse(404),
    }
}

fn bitbucket(request: &Request) -> FakeResponse {
    let path = after(request, "/2.0");
    let file = |path: &str| json!({ "path": path, "type": "commit_file" });
    let folder = |path: &str| json!({ "path": path, "type": "commit_directory" });
    match path.split('?').next().unwrap() {
        "/repositories/acme" => ok(json!({ "values": [
            { "full_name": "acme/fees", "mainbranch": { "name": "trunk" } },
            { "full_name": "acme/empty", "mainbranch": null },
        ] })),
        "/repositories/acme/fees" => ok(json!({ "full_name": "acme/fees", "mainbranch": { "name": "trunk" } })),
        "/repositories/acme/empty" => ok(json!({ "full_name": "acme/empty", "mainbranch": null })),
        "/repositories/acme/fees/refs/branches/trunk" => ok(json!({ "target": { "hash": "c0ffee" } })),
        "/repositories/acme/fees/src/c0ffee/" => ok(if path.contains("page=second") {
            json!({ "values": [file("test/fees.test.js")] })
        } else if path.contains("max_depth=1&") || path.ends_with("max_depth=1") {
            json!({ "values": [folder("test"), file("package.json")] })
        } else {
            json!({
                "values": [folder("test"), file("package.json"), file("bitbucket-pipelines.yml")],
                // Only its page is used: the token goes nowhere but Bitbucket's API.
                "next": "https://elsewhere.example/2.0/repositories/acme/fees/src/c0ffee/?page=second",
            })
        }),
        _ => refuse(404),
    }
}

fn jira(request: &Request) -> FakeResponse {
    match after(request, "/rest/api/2").split('?').next().unwrap() {
        "/myself" => ok(json!({ "displayName": "Dev Example" })),
        "/project" => ok(json!([{ "key": "ABC" }, { "key": "OPS" }, { "key": "WEB" }])),
        _ => refuse(404),
    }
}

fn linear(_: &Request) -> FakeResponse {
    ok(json!({ "data": {
        "viewer": { "name": "Dev Example" },
        "organization": { "name": "Acme" },
        "teams": { "nodes": [{ "key": "ENG" }], "pageInfo": { "hasNextPage": false } },
    } }))
}

fn sentry(request: &Request) -> FakeResponse {
    match after(request, "/api/0").split('?').next().unwrap() {
        "/organizations/acme/issues/" => ok(json!([])),
        // A token that may not list projects still does what Tollgate needs.
        "/organizations/acme/projects/" => refuse(403),
        _ => refuse(404),
    }
}

fn pagerduty(request: &Request) -> FakeResponse {
    match after(request, "api.pagerduty.com").split('?').next().unwrap() {
        "/services" => ok(json!({
            "services": [{ "id": "P1", "html_url": "https://acme.pagerduty.com/service-directory/P1" }],
            "more": false,
        })),
        _ => refuse(404),
    }
}

async fn alone() -> laravel::Result<(Organization, User)> {
    let organization = Organization::factory().create().await?;
    let person = member(&organization, Role::ChiefEngineer).await?;
    Ok((organization, person))
}

async fn save(app: &Application, organization: &Organization, user: &User, fields: &[(&str, &str)]) -> TestResponse {
    let id = organization.id.to_string();
    let mut form = vec![("organization_id", id.as_str())];
    form.extend_from_slice(fields);
    app.post("/integrations")
        .acting_as(user)
        .from("/integrations")
        .form(form)
        .await
}

async fn stored(organization: &Organization, provider: Provider) -> laravel::Result<Option<Integration>> {
    Integration::first_where(Integration::organization_id.eq(organization.id) & Integration::provider.eq(provider))
        .await
}

/// A service, its token and the fields beside it.
type Filled = (Provider, &'static str, Vec<(&'static str, &'static str)>);

/// What a person fills in for each service, apart from the token.
fn filled_in() -> Vec<Filled> {
    vec![
        (Provider::Github, "github", vec![]),
        (Provider::Gitlab, "gitlab", vec![]),
        (
            Provider::AzureDevops,
            "azure_devops",
            vec![("url", "https://dev.azure.com/contoso")],
        ),
        (Provider::Bitbucket, "bitbucket", vec![("organization", "acme")]),
        (
            Provider::Jira,
            "jira",
            vec![("url", "https://acme.atlassian.net"), ("email", "dev@example.com")],
        ),
        (Provider::Linear, "linear", vec![]),
        (Provider::Sentry, "sentry", vec![("organization", "acme")]),
        (Provider::Pagerduty, "pagerduty", vec![]),
        (Provider::Datadog, "datadog", vec![("application_key", KEY)]),
    ]
}

fn token_for(provider: Provider) -> &'static str {
    if provider == Provider::Datadog { KEY } else { GOOD }
}

async fn connected(organization: &Organization, provider: Provider, settings: Value) -> laravel::Result<Integration> {
    create!(Integration {
        organization_id: organization.id,
        provider,
        settings,
        token: token_for(provider),
    })
    .await
}

#[laravel::test(app = common::app)]
async fn saving_asks_the_service_and_shows_who_and_what_it_reaches(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _services = Services::new();
    for (provider, name, mut fields) in filled_in() {
        fields.extend([("provider", name), ("token", token_for(provider))]);
        save(&app, &organization, &person, &fields)
            .await
            .assert_redirect_back_without_errors();
    }
    let reached = async |provider| -> laravel::Result<(Value, Value)> {
        let settings = stored(&organization, provider).await?.unwrap().settings;
        assert!(settings["checked_at"].is_string(), "{provider:?}");
        assert_eq!(settings["problem"], Value::Null);
        Ok((settings["who"].clone(), settings["reaches"].clone()))
    };
    for (provider, who, reaches) in [
        (Provider::Github, json!("dev"), json!("2 repositories")),
        // The one without commits has nothing to work from.
        (Provider::Gitlab, json!("dev"), json!("1 repository")),
        (Provider::AzureDevops, json!("contoso"), json!("1 repository")),
        (Provider::Bitbucket, json!("acme"), json!("1 repository")),
        (Provider::Jira, json!("Dev Example"), json!("3 projects")),
        (Provider::Linear, json!("Dev Example · Acme"), json!("1 team")),
        (Provider::Sentry, json!("acme"), Value::Null),
        (Provider::Pagerduty, json!("acme"), json!("1 service")),
        (Provider::Datadog, Value::Null, json!("240 monitors")),
    ] {
        assert_eq!(reached(provider).await?, (who, reaches), "{provider:?}");
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_token_the_service_refuses_is_not_kept(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _services = Services::new();
    for (provider, name, fields) in filled_in() {
        let mut bad = fields.clone();
        bad.extend([("provider", name), ("token", "abc123")]);
        save(&app, &organization, &person, &bad)
            .await
            .assert_redirect_back_with_errors(&["token"]);
        assert!(stored(&organization, provider).await?.is_none(), "{provider:?}");

        // What worked before stays as it was.
        let settings = json!({ "url": fields.iter().find(|(key, _)| *key == "url").map(|(_, url)| url),
            "email": "dev@example.com", "organization": "acme" });
        connected(&organization, provider, settings.clone()).await?;
        save(&app, &organization, &person, &bad)
            .await
            .assert_redirect_back_with_errors(&["token"]);
        let kept = stored(&organization, provider).await?.unwrap();
        assert_eq!(kept.token.unwrap().to_string(), token_for(provider));
        assert_eq!(kept.settings, settings);
    }
    // Nothing the services answered is shown.
    let page = app.get("/integrations").acting_as(&person).await.text();
    assert!(!page.contains("secret-in-a-body"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_problem_is_named_beside_the_field_it_is_about(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let services = Services::new();
    let gitlab = [("provider", "gitlab"), ("token", GOOD)];

    // No token at all.
    save(&app, &organization, &person, &[("provider", "gitlab")])
        .await
        .assert_redirect_back_with_errors(&["token"]);
    services.http.assert_nothing_sent();

    // The service knows the token, but it may not do what Tollgate needs.
    services.fail(Some(403));
    save(&app, &organization, &person, &gitlab)
        .await
        .assert_redirect_back_with_errors(&["token"]);
    // The service is down, or something else lives at the address.
    for status in [404, 500] {
        services.fail(Some(status));
        save(&app, &organization, &person, &gitlab)
            .await
            .assert_redirect_back_with_errors(&["url"]);
    }
    services.fail(None);
    // An organization the token can't see, and one that can't be a name.
    for (provider, slug) in [
        ("sentry", "other"),
        ("bitbucket", "other"),
        ("bitbucket", ""),
        ("bitbucket", "../user"),
    ] {
        save(
            &app,
            &organization,
            &person,
            &[("provider", provider), ("organization", slug), ("token", GOOD)],
        )
        .await
        .assert_redirect_back_with_errors(&["organization"]);
    }
    assert_eq!(
        Integration::query()
            .filter(Integration::organization_id.eq(organization.id))
            .count()
            .await?,
        0
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn each_connection_names_what_stops_without_it(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let elsewhere = Organization::factory().create().await?;
    let github = connected(&organization, Provider::Github, json!({})).await?;
    let gitlab = connected(&organization, Provider::Gitlab, json!({})).await?;
    for provider in [Provider::Sentry, Provider::Linear] {
        connected(&organization, provider, json!({})).await?;
    }
    let project = async |organization: &Organization, name: &str, code_host| {
        create!(Project {
            organization_id: organization.id,
            name,
            code_host,
            integration_id: (code_host == CodeHost::Github).then_some(github.id),
            repo: format!("acme/{name}"),
            default_branch: "main",
            data_class: "internal",
            image: format!("busybox@sha256:{}", "a".repeat(64)),
            agent_command: vec!["true".to_string()],
        })
        .await
    };
    let web = project(&organization, "web", CodeHost::Github).await?;
    let mut api = project(&organization, "api", CodeHost::Local).await?;
    let mut gone = project(&organization, "gone", CodeHost::Github).await?;
    project(&elsewhere, "theirs", CodeHost::Github).await?;
    update!(api {
        sentry_project: Some("api".to_string())
    })
    .await?;
    update!(gone {
        removed_at: Some(laravel::now().timestamp())
    })
    .await?;
    for (project, provider) in [
        (&web, Provider::Github),
        (&api, Provider::Github),
        (&gone, Provider::Linear),
    ] {
        create!(TicketWatch {
            project_id: project.id,
            started_by_id: person.id,
            provider,
            place: "acme/tickets",
            agent: "command",
        })
        .await?;
    }
    create!(PolicyRepository {
        organization_id: organization.id,
        code_host: CodeHost::Gitlab,
        integration_id: Some(gitlab.id),
        repo: "acme/policy",
        branch: "main",
        directory: "",
        files: laravel::db::Json(Default::default()),
        problems: laravel::db::Json(Vec::new()),
        linked_by_id: person.id,
    })
    .await?;
    let page = app.get("/integrations").acting_as(&person).await;
    page.assert_ok().assert_dont_see("theirs");
    page.assert_inertia()
        .equals(
            "integrations.0.uses",
            json!({
                "projects": [
                    { "id": web.id, "name": "web", "for": ["code", "tickets"] },
                    { "id": api.id, "name": "api", "for": ["tickets"] },
                ],
                "rules": null,
            }),
        )
        .equals("integrations.1.uses", json!({ "projects": [], "rules": "acme/policy" }))
        .equals(
            "integrations.2.uses",
            json!({ "projects": [{ "id": api.id, "name": "api", "for": ["signals"] }], "rules": null }),
        )
        .equals("integrations.3.uses", json!({ "projects": [], "rules": null }));
    Ok(())
}

// Whoever loads tickets into runs by hand needs the tracker too, although nothing watches it.
#[laravel::test(app = common::app)]
async fn a_ticket_given_by_hand_counts_as_a_use(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    for provider in [Provider::Jira, Provider::Linear, Provider::Github] {
        connected(&organization, provider, json!({})).await?;
    }
    let project = common::project(&organization, std::path::Path::new("/nonexistent"), &["true"]).await?;
    let from = |provider, reference: &str| app::integrations::TicketSource {
        provider,
        reference: reference.into(),
        url: "https://tickets.example.com/1".into(),
        title: "Fix it".into(),
        author: None,
        hidden: Vec::new(),
        acceptance_criteria: Vec::new(),
        digest: "0".repeat(64),
        internal_id: None,
    };
    let started = async |source, by_itself: Option<ByItself>, days: i64| {
        create!(AgentRun {
            project_id: project.id,
            requested_by_id: person.id,
            ticket: "Fix it",
            mode: RunMode::Build,
            status: RunStatus::Delivered,
            rule_version_ids: Vec::<u64>::new(),
            agent: "command",
            base_ref: "main",
            ticket_source: Some(laravel::db::Json(source)),
            by_itself,
            created_at: laravel::now() - days.days(),
        })
        .await
    };
    started(from(Provider::Jira, "SHOP-12"), None, 3).await?;
    started(from(Provider::Jira, "SHOP-13"), None, 2).await?;
    // Long ago, and one Tollgate took by itself from a list nobody marks tickets for any more.
    started(from(Provider::Linear, "ENG-1"), None, 120).await?;
    started(from(Provider::Github, "acme/web#7"), Some(ByItself::MarkedTicket), 1).await?;

    app.get("/integrations")
        .acting_as(&person)
        .await
        .assert_inertia()
        .equals(
            "integrations.0.uses",
            json!({ "projects": [{ "id": project.id, "name": "demo", "for": ["given"] }], "rules": null }),
        )
        .equals("integrations.1.uses", json!({ "projects": [], "rules": null }))
        .equals("integrations.2.uses", json!({ "projects": [], "rules": null }));

    started(from(Provider::Github, "acme/web#8"), None, 1).await?;
    app.get("/integrations")
        .acting_as(&person)
        .await
        .assert_inertia()
        .equals("integrations.2.uses.projects.0.for", json!(["given"]));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_connection_can_be_checked_again(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let services = Services::new();
    let gitlab = connected(&organization, Provider::Gitlab, json!({})).await?;
    let check = async |user: &User| {
        app.post(format!("/integrations/{}/check", gitlab.id))
            .acting_as(user)
            .from("/integrations")
            .await
    };
    let settings = async || -> laravel::Result<Value> { Ok(Integration::find_or_fail(gitlab.id).await?.settings) };

    let engineer = member(&organization, Role::Engineer).await?;
    check(&engineer).await.assert_forbidden();
    services.http.assert_nothing_sent();

    check(&person).await.assert_redirect_back_without_errors();
    assert_eq!(settings().await?["who"], json!("dev"));

    // GitLab's tokens end after a year at most.
    services.fail(Some(401));
    check(&person).await.assert_redirect_back_without_errors();
    let broken = settings().await?;
    assert_eq!(
        broken["problem"],
        json!("GitLab doesn't accept this token. It may have expired, or been copied only in part.")
    );
    assert_eq!(broken["who"], json!("dev"));

    services.fail(None);
    check(&person).await;
    assert_eq!(settings().await?["problem"], Value::Null);

    // A service that is down says nothing about the token.
    services.fail(Some(503));
    check(&person).await;
    assert_eq!(settings().await?["problem"], Value::Null);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn connections_are_checked_once_a_day(_app: Application) -> laravel::Result<()> {
    let (organization, _) = alone().await?;
    let services = Services::new();
    let hours_ago = |hours: i64| json!((laravel::now() - hours.hours()).timestamp());
    let due = connected(&organization, Provider::Gitlab, json!({ "checked_at": hours_ago(25) })).await?;
    let fresh = connected(&organization, Provider::Linear, json!({ "checked_at": hours_ago(2) })).await?;
    services.fail(Some(401));

    let checked = app::actions::connections::check_due().await?;
    assert_eq!((checked.asked, checked.broken), (1, 1));
    assert!(
        Integration::find_or_fail(due.id).await?.settings["problem"].is_string(),
        "the page says what is wrong"
    );
    assert_eq!(
        Integration::find_or_fail(fresh.id).await?.settings["problem"],
        Value::Null
    );
    assert_eq!(app::actions::connections::check_due().await?.asked, 0);
    Ok(())
}

/// A code host beside GitHub, and its repository: as named, as the host spells it, and the
/// pipeline in it.
type Host = (Provider, &'static str, Value, &'static str, &'static str, &'static str);

fn hosts() -> [Host; 3] {
    [
        (
            Provider::Gitlab,
            "gitlab",
            json!({}),
            "acme/tools/fees",
            "acme/tools/Fees",
            ".gitlab-ci.yml",
        ),
        (
            Provider::AzureDevops,
            "azure_devops",
            json!({ "url": "https://dev.azure.com/contoso" }),
            "Parking/fees",
            "Parking/fees",
            "azure-pipelines.yml",
        ),
        (
            Provider::Bitbucket,
            "bitbucket",
            json!({ "organization": "acme" }),
            "acme/fees",
            "acme/fees",
            "bitbucket-pipelines.yml",
        ),
    ]
}

#[laravel::test(app = common::app)]
async fn a_new_project_picks_from_every_code_hosts_repositories(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _services = Services::new();
    for (provider, host, settings, repository, ..) in hosts() {
        let account = connected(&organization, provider, settings).await?;
        let page = app
            .get(format!(
                "/organizations/{}/projects/create?host={host}",
                organization.id
            ))
            .acting_as(&person)
            .await;
        page.assert_ok().assert_inertia().missing("offered");
        // One without commits has nothing to work from.
        page.assert_inertia().reload_only(&["offered"]).await.equals(
            "offered",
            json!({
                "host": host,
                "integration_id": account.id,
                "repositories": [{ "name": repository, "branch": "trunk" }],
            }),
        );
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_repository_on_every_code_host_says_what_to_check_and_protect(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let services = Services::new();
    for (provider, host, settings, repository, spelled, pipeline) in hosts() {
        let look = |repository: String| {
            app.get(format!(
                "/organizations/{}/projects/create?host={host}&repository={repository}",
                organization.id
            ))
            .acting_as(&person)
        };
        connected(&organization, provider, settings).await?;
        let page = look(repository.to_string()).await;
        let page = page.assert_ok().assert_inertia();
        page.equals("unread", Value::Null)
            .equals("host", host)
            .equals("found.repo", spelled)
            .equals("found.branch", "trunk")
            .equals("found.stack", "node")
            .equals("found.check", "npm test")
            .equals("found.files", 3)
            .equals("found.complete", true)
            .equals("found.protected", json!([pipeline, "test/**", "**/*.test.*"]));

        let within = repository.rsplit_once('/').unwrap().0;
        let within = if provider == Provider::Gitlab { "acme" } else { within };
        for (named, problem) in [
            (format!("{within}/empty"), "has no commits yet"),
            (format!("{within}/unknown"), "shows Tollgate no repository named"),
            ("../../user".to_string(), "That isn't a repository's path."),
        ] {
            let page = look(named).await;
            page.assert_ok().assert_inertia().equals("found", Value::Null);
            assert!(page.text().contains(&problem.replace('\'', "&#39;")) || page.text().contains(problem));
        }
        services.fail(Some(502));
        look(repository.to_string())
            .await
            .assert_ok()
            .assert_inertia()
            .equals("found", Value::Null)
            .equals(
                "unread",
                format!("{} didn't answer. Try again in a moment.", provider.label()),
            );
        services.fail(None);
    }
    Ok(())
}

const HOST: &str = "localhost:8000";
const BACK: &str = "http://localhost:8000/integrations/callback";

fn form_of(request: &Request) -> String {
    String::from_utf8_lossy(request.body()).into_owned()
}

/// The services people sign in to. Codes and refresh tokens work once, as they do there.
struct SignIns {
    /// What the next answer to Sentry's code is: an error, or nothing once it was allowed.
    waiting: Arc<Mutex<Option<&'static str>>>,
    /// The refresh token that works now, by how often one was used.
    renewals: Arc<Mutex<u32>>,
    http: HttpFake,
}

impl SignIns {
    fn new() -> SignIns {
        let waiting = Arc::new(Mutex::new(Some("authorization_pending")));
        let renewals = Arc::new(Mutex::new(0));
        let tokens = |access: &str, refresh: &str, seconds: u64| {
            ok(json!({ "access_token": access, "refresh_token": refresh, "expires_in": seconds }))
        };
        let refused = |error: &str| {
            client::response()
                .status(400)
                .json(json!({ "error": error, "error_description": "secret-in-a-body" }))
        };
        let exchange = move |request: &Request| {
            let form = form_of(request);
            assert!(!form.contains("client_secret"), "Tollgate has none");
            if form.contains("code=the-code") && form.contains("code_verifier=") && form.contains("client_id=app-id") {
                tokens(GOOD, "refresh-0", 7200)
            } else {
                refused("invalid_grant")
            }
        };
        let used = renewals.clone();
        let gitlab_tokens = move |request: &Request| {
            let form = form_of(request);
            if !form.contains("grant_type=refresh_token") {
                return exchange(request);
            }
            let mut used = used.lock().unwrap();
            if !form.contains(&format!("refresh_token=refresh-{used}")) {
                return refused("invalid_grant");
            }
            *used += 1;
            tokens(GOOD, &format!("refresh-{used}"), 7200)
        };
        let next = waiting.clone();
        let only = |answer: fn(&Request) -> FakeResponse| {
            move |request: &Request| {
                if request.has_header("authorization", &format!("Bearer {GOOD}")) {
                    answer(request)
                } else {
                    refuse(401)
                }
            }
        };
        let http = client::fake()
            .with("gitlab.com/oauth/token", gitlab_tokens)
            .with("gitlab.com/api/v4/*", only(gitlab))
            .with("api.linear.app/oauth/token", exchange)
            .with("api.linear.app/graphql", only(linear))
            .with("login.microsoftonline.com/organizations/oauth2/v2.0/token", exchange)
            .with("dev.azure.com/contoso/*", only(azure_devops))
            .with("sentry.io/oauth/device/code/", |request: &Request| {
                assert!(form_of(request).contains("client_id=app-id"));
                ok(json!({
                    "device_code": "the-device-code",
                    "user_code": "ABCD-EFGH",
                    "verification_uri": "https://sentry.io/oauth/device/",
                    "verification_uri_complete": "https://sentry.io/oauth/device/?user_code=ABCD-EFGH",
                    "expires_in": 600,
                    "interval": 5,
                }))
            })
            .with("sentry.io/oauth/token/", move |request: &Request| {
                assert!(form_of(request).contains("device_code=the-device-code"));
                match *next.lock().unwrap() {
                    Some(error) => refused(error),
                    None => tokens(GOOD, "refresh-0", 2_591_999),
                }
            })
            .with("sentry.io/api/0/organizations/", json!([{ "slug": "acme" }]))
            .with("sentry.io/api/0/*", only(sentry))
            .prevent_stray_requests();
        SignIns {
            waiting,
            renewals,
            http,
        }
    }
}

/// Presses Connect, and returns what the browser got and what it is told to open.
async fn start(
    app: &Application,
    organization: &Organization,
    user: &User,
    provider: &str,
    url: Option<&str>,
) -> (TestResponse, Value) {
    let started = app
        .post("/integrations/sign-in")
        .header("host", HOST)
        .acting_as(user)
        .json(json!({
            "organization_id": organization.id,
            "provider": provider,
            "url": url,
            "client_id": "app-id",
        }))
        .await;
    started.assert_ok();
    let answer = started.json();
    (started, answer)
}

fn query(url: &str, name: &str) -> String {
    let query = url.split_once('?').unwrap().1;
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(&format!("{name}=")))
        .unwrap_or_default()
        .to_string()
}

async fn come_back(app: &Application, started: &TestResponse, user: &User, answer: &str) -> TestResponse {
    come_back_to("/integrations/callback", app, started, user, answer).await
}

async fn come_back_to(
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

#[laravel::test(app = common::app)]
async fn a_service_is_connected_by_allowing_it_there(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let services = SignIns::new();
    for (provider, name, url, there, scope, who) in [
        (
            Provider::Gitlab,
            "gitlab",
            None,
            "https://gitlab.com/oauth/authorize?",
            "api",
            "dev",
        ),
        (
            Provider::Linear,
            "linear",
            None,
            "https://linear.app/oauth/authorize?",
            "read%2Cwrite",
            "Dev Example · Acme",
        ),
        (
            Provider::AzureDevops,
            "azure_devops",
            Some("https://dev.azure.com/contoso"),
            "https://login.microsoftonline.com/organizations/oauth2/v2.0/authorize?",
            "499b84ac-1321-427f-aa17-267ca6975798%2Fvso.code_write%20499b84ac-1321-427f-aa17-267ca6975798%2Fvso.code_status%20offline_access",
            "contoso",
        ),
    ] {
        let (started, answer) = start(&app, &organization, &person, name, url).await;
        let url = answer["url"].as_str().unwrap();
        assert!(url.starts_with(there), "{url}");
        assert_eq!(query(url, "scope"), scope);
        assert_eq!(query(url, "client_id"), "app-id");
        assert_eq!(query(url, "code_challenge_method"), "S256");
        assert_eq!(query(url, "redirect_uri"), BACK.replace(':', "%3A").replace('/', "%2F"));
        let state = query(url, "state");
        assert!(state.len() >= 32);
        assert!(stored(&organization, provider).await?.is_none());

        come_back(&app, &started, &person, &format!("code=the-code&state={state}"))
            .await
            .assert_redirect_to(page_of(&organization))
            .assert_session_has("status", format!("{} is connected.", provider.label()));
        let kept = stored(&organization, provider).await?.unwrap();
        assert_eq!(kept.settings["who"], json!(who));
        assert_eq!(kept.settings["signed_in"], json!(true));
        let raw: Option<String> = laravel::db::table("integrations")
            .filter(laravel::db::col("id").eq(kept.id))
            .value("token")
            .await?;
        assert!(!raw.unwrap().contains(GOOD), "encrypted at rest");
        app.get("/integrations")
            .acting_as(&person)
            .await
            .assert_ok()
            .assert_dont_see(GOOD)
            .assert_dont_see("refresh-0");
        // The same answer works once.
        come_back(&app, &started, &person, &format!("code=the-code&state={state}")).await;
    }
    // Azure DevOps' Git takes the sign-in as it is, and GitLab's as a password.
    let git = async |provider| -> laravel::Result<Option<String>> {
        let connection = Connection::for_organization(organization.id, provider).await?;
        Ok(connection.git_authorization())
    };
    assert_eq!(git(Provider::AzureDevops).await?, Some(format!("Bearer {GOOD}")));
    assert_eq!(git(Provider::Gitlab).await?, Some(basic("oauth2", GOOD)));
    services.http.assert_not_sent(|request| request.url().contains(GOOD));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn sentry_is_connected_with_a_code_it_already_filled_in(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let services = SignIns::new();
    let (started, answer) = start(&app, &organization, &person, "sentry", None).await;
    assert_eq!(
        answer,
        json!({
            "url": "https://sentry.io/oauth/device/?user_code=ABCD-EFGH",
            "code": "ABCD-EFGH",
            "every": 5,
        })
    );
    let ask = async || {
        app.put("/integrations/sign-in")
            .header("host", HOST)
            .with_cookies_from(&started)
            .acting_as(&person)
            .json(json!({}))
            .await
    };
    assert_eq!(ask().await.assert_ok().json(), json!({ "allowed": false }));
    assert!(stored(&organization, Provider::Sentry).await?.is_none());

    *services.waiting.lock().unwrap() = None;
    assert_eq!(ask().await.assert_ok().json(), json!({ "allowed": true }));
    let kept = stored(&organization, Provider::Sentry).await?.unwrap();
    // Which organization they are in is asked of Sentry.
    assert_eq!(kept.settings["organization"], json!("acme"));
    assert_eq!(kept.settings["who"], json!("acme"));

    // Someone who says no there hears so here.
    *services.waiting.lock().unwrap() = Some("access_denied");
    let (started, _) = start(&app, &organization, &person, "sentry", None).await;
    let denied = app
        .put("/integrations/sign-in")
        .header("host", HOST)
        .with_cookies_from(&started)
        .acting_as(&person)
        .json(json!({}))
        .await;
    denied.assert_unprocessable();
    assert!(!denied.text().contains("secret-in-a-body"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_the_answer_to_ones_own_sign_in_counts(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _services = SignIns::new();
    let (started, answer) = start(&app, &organization, &person, "gitlab", None).await;
    let state = query(answer["url"].as_str().unwrap(), "state");
    let other = member(&organization, Role::ChiefEngineer).await?;
    for (user, given) in [
        (&person, "code=the-code".to_string()),
        (&person, "code=the-code&state=made-up".to_string()),
        (&other, format!("code=the-code&state={state}")),
    ] {
        come_back(&app, &started, user, &given)
            .await
            .assert_redirect_to("/integrations")
            .assert_session_has(
                "problem",
                "That answer is not from a connection you started. Start again.",
            );
    }
    // They said no there, or the code doesn't work.
    for given in ["error=access_denied", "code=another"] {
        let (started, answer) = start(&app, &organization, &person, "gitlab", None).await;
        let state = query(answer["url"].as_str().unwrap(), "state");
        come_back(&app, &started, &person, &format!("{given}&state={state}"))
            .await
            .assert_redirect_to(page_of(&organization))
            .assert_dont_see("secret-in-a-body");
    }
    // And one that took more than an hour.
    let (started, answer) = start(&app, &organization, &person, "gitlab", None).await;
    let state = query(answer["url"].as_str().unwrap(), "state");
    app.travel(2.hours());
    come_back(&app, &started, &person, &format!("code=the-code&state={state}")).await;
    assert!(stored(&organization, Provider::Gitlab).await?.is_none());

    // Only who manages integrations may start one.
    let engineer = member(&organization, Role::Engineer).await?;
    app.post("/integrations/sign-in")
        .acting_as(&engineer)
        .json(json!({ "organization_id": organization.id, "provider": "gitlab", "client_id": "app-id" }))
        .await
        .assert_forbidden();
    Ok(())
}

/// A company's own GitLab.
fn own_gitlab() -> HttpFake {
    client::fake()
        .with("gitlab.example.com/oauth/token", |request: &Request| {
            assert!(form_of(request).contains("code=the-code"));
            ok(json!({ "access_token": GOOD, "refresh_token": "refresh-0", "expires_in": 7200 }))
        })
        .with("gitlab.example.com/api/v4/*", gitlab)
        .prevent_stray_requests()
}

/// Whoever runs the server that is asked sees what Tollgate sends a person there with. They
/// could send them on to another service with that, for Tollgate to hand them its answer.
#[laravel::test(app = common::app)]
async fn no_server_is_handed_what_another_one_answered(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let http = own_gitlab();
    let server = Some("https://gitlab.example.com");
    let (started, answer) = start(&app, &organization, &person, "gitlab", server).await;
    let url = answer["url"].as_str().unwrap();
    assert!(url.starts_with("https://gitlab.example.com/oauth/authorize?"), "{url}");
    let own = "/integrations/callback/gitlab.example.com";
    assert_eq!(
        query(url, "redirect_uri"),
        format!("http://{HOST}{own}").replace(':', "%3A").replace('/', "%2F")
    );
    let answer = format!("code=the-code&state={}", query(url, "state"));
    for another in [
        "/integrations/callback",
        "/integrations/callback/bitbucket.org",
        "/integrations/callback/gitlab.com",
        "/integrations/callback/gitlab.example.com_3a8443",
    ] {
        come_back_to(another, &app, &started, &person, &answer)
            .await
            .assert_redirect_to("/integrations")
            .assert_session_has(
                "problem",
                "That answer is not from a connection you started. Start again.",
            );
    }
    http.assert_nothing_sent();
    assert!(stored(&organization, Provider::Gitlab).await?.is_none());

    come_back_to(own, &app, &started, &person, &answer)
        .await
        .assert_session_has("status", "GitLab is connected.");
    // GitLab asks for the address again when a sign-in is renewed.
    let kept = stored(&organization, Provider::Gitlab).await?.unwrap();
    assert_eq!(kept.settings["redirect_uri"], json!(format!("http://{HOST}{own}")));
    Ok(())
}

/// Nor is what a service's own cloud answers taken for another server's.
#[laravel::test(app = common::app)]
async fn a_clouds_answer_counts_only_where_it_was_asked_from(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let services = SignIns::new();
    let (started, answer) = start(&app, &organization, &person, "gitlab", None).await;
    let answer = format!(
        "code=the-code&state={}",
        query(answer["url"].as_str().unwrap(), "state")
    );
    let another = "/integrations/callback/gitlab.example.com";
    come_back_to(another, &app, &started, &person, &answer)
        .await
        .assert_session_missing("status");
    services.http.assert_nothing_sent();
    come_back(&app, &started, &person, &answer)
        .await
        .assert_session_has("status", "GitLab is connected.");
    Ok(())
}

// The service has ended the refresh token before it by then, so the new one must not get lost.
#[laravel::test(app = common::app)]
async fn a_renewal_is_kept_although_its_page_was_closed(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let services = SignIns::new();
    let (started, answer) = start(&app, &organization, &person, "gitlab", None).await;
    let state = query(answer["url"].as_str().unwrap(), "state");
    come_back(&app, &started, &person, &format!("code=the-code&state={state}")).await;
    let gitlab = stored(&organization, Provider::Gitlab).await?.unwrap();
    let press = || {
        app.post(format!("/integrations/{}/check", gitlab.id))
            .acting_as(&person)
            .from("/integrations")
    };

    app.travel(3.hours());
    left_once(|| *services.renewals.lock().unwrap() == 1, press()).await;

    press()
        .await
        .assert_session_has("status", "GitLab works: it answered just now.");
    assert_eq!(*services.renewals.lock().unwrap(), 1);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_sign_in_is_renewed_before_it_ends(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let services = SignIns::new();
    let (started, answer) = start(&app, &organization, &person, "gitlab", None).await;
    let state = query(answer["url"].as_str().unwrap(), "state");
    come_back(&app, &started, &person, &format!("code=the-code&state={state}")).await;
    let connect = || Connection::for_organization(organization.id, Provider::Gitlab);

    connect().await?;
    assert_eq!(*services.renewals.lock().unwrap(), 0);
    // GitLab's lasts two hours, and each renewal ends the refresh token before it.
    for renewed in 1..=2 {
        app.travel(3.hours());
        let (one, two) = tokio::join!(connect(), connect());
        one?;
        two?;
        assert_eq!(*services.renewals.lock().unwrap(), renewed);
    }

    // A Tollgate put back from a backup may not be the only one that holds it, and whichever
    // renews it first ends it for the other.
    app.travel(3.hours());
    let put_back = restorations::wait("1.0.0", laravel::now().timestamp()).await?;
    let waits = connect().await.err().unwrap().to_string();
    assert_eq!(waits, restorations::WAITS);
    assert_eq!(*services.renewals.lock().unwrap(), 2);
    restorations::go_on(&put_back, &person).await?;
    connect().await?;
    assert_eq!(*services.renewals.lock().unwrap(), 3);

    // Someone took Tollgate's access away there.
    *services.renewals.lock().unwrap() = 9;
    app.travel(3.hours());
    let ended = connect().await.err().unwrap().to_string();
    assert_eq!(
        ended,
        "GitLab ended Tollgate's sign-in. Connect it again on the Integrations page."
    );
    let kept = stored(&organization, Provider::Gitlab).await?.unwrap();
    assert_eq!(kept.settings["problem"], json!(ended));
    // Checking says the same, and a token may take its place.
    app.post(format!("/integrations/{}/check", kept.id))
        .acting_as(&person)
        .from("/integrations")
        .await
        .assert_session_has("status", ended);
    save(&app, &organization, &person, &[("provider", "gitlab")])
        .await
        .assert_redirect_back_with_errors(&["token"]);
    let card = kept.id.to_string();
    let renewed = [
        ("provider", "gitlab"),
        ("integration_id", card.as_str()),
        ("token", GOOD),
    ];
    save(&app, &organization, &person, &renewed)
        .await
        .assert_redirect_back_without_errors();
    assert_eq!(
        stored(&organization, Provider::Gitlab).await?.unwrap().settings["signed_in"],
        Value::Null
    );
    Ok(())
}

/// Nobody can put that right, unlike the secret of a server's own app.
#[laravel::test(app = common::app)]
async fn a_sign_in_ends_with_the_app_it_was_made_with(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let services = SignIns::new();
    let (started, answer) = start(&app, &organization, &person, "gitlab", None).await;
    let state = query(answer["url"].as_str().unwrap(), "state");
    come_back(&app, &started, &person, &format!("code=the-code&state={state}")).await;
    drop(services);

    // Someone deleted the app they had made for Tollgate.
    let _http = client::fake()
        .with("gitlab.com/oauth/token", |_: &Request| {
            let said = json!({ "error": "invalid_client", "error_description": "secret-in-a-body" });
            client::response().status(401).json(said)
        })
        .prevent_stray_requests();
    app.travel(3.hours());
    let ended = Connection::for_organization(organization.id, Provider::Gitlab)
        .await
        .err()
        .unwrap()
        .to_string();
    assert_eq!(
        ended,
        "GitLab ended Tollgate's sign-in. Connect it again on the Integrations page."
    );
    let kept = stored(&organization, Provider::Gitlab).await?.unwrap();
    assert_eq!(kept.settings["problem"], json!(ended));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_service_without_tollgates_app_says_so(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let services = SignIns::new();
    for (provider, url, client_id, field) in [
        ("linear", None, None, "client_id"),
        ("linear", None, Some("not an id"), "client_id"),
        ("gitlab", Some("http://gitlab.example.com"), Some("app-id"), "url"),
        ("azure_devops", None, Some("app-id"), "url"),
        ("pagerduty", None, None, "client_id"),
    ] {
        app.post("/integrations/sign-in")
            .acting_as(&person)
            .json(json!({
                "organization_id": organization.id, "provider": provider, "url": url, "client_id": client_id,
            }))
            .await
            .assert_unprocessable()
            .assert_invalid(&[field]);
    }
    services.http.assert_nothing_sent();
    Ok(())
}
