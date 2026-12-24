//! Acceptance: an organization connects several accounts of one code host side by side,
//! such as someone's own GitHub and their company's. Each project's code goes through its
//! own account and never through another: not after one is disconnected, and not because a
//! second one was connected. Changing which account a project goes through is a person's
//! decision, and it is on record.

mod common;

use std::sync::{Arc, Mutex};

use app::integrations::{Connection, accounts as choosing, code_host};
use app::models::{
    CodeHost, Integration, Organization, OrganizationEvent, PolicyRepository, Project, Provider, Role, TicketWatch,
    User,
};
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::model::{create, update};
use laravel::process;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

use common::github::{DELIVERED, Github};
use common::{IMAGE, Scratch, awaiting_approval_in, github_project, member, org_rules};

const DEV: &str = "dev-token";
const ACME: &str = "acme-token";

fn ok(body: Value) -> FakeResponse {
    client::response().status(200).json(body)
}

fn refused(status: u16) -> FakeResponse {
    client::response()
        .status(status)
        .json(json!({ "message": "secret-in-a-body" }))
}

/// The account a call was made with.
fn caller(request: &Request) -> Option<&'static str> {
    [("dev", DEV), ("acme", ACME)]
        .into_iter()
        .find(|(_, token)| request.has_header("authorization", &format!("Bearer {token}")))
        .map(|(name, _)| name)
}

/// GitHub with two accounts, each of which sees only its own repositories. A repository
/// both were let into is `shared/both`.
fn github() -> HttpFake {
    client::fake()
        .with("api.github.com/*", |request: &Request| {
            let Some(caller) = caller(request) else {
                return refused(401);
            };
            let path = request.url().split_once("api.github.com").unwrap().1;
            let path = path.split('?').next().unwrap();
            if path == "/user" {
                return ok(json!({ "login": caller }));
            }
            if path == "/user/repos" {
                return ok(json!([
                    { "full_name": format!("{caller}/site"), "default_branch": "main", "archived": false },
                    { "full_name": "shared/both", "default_branch": "main", "archived": false },
                ]));
            }
            let own = format!("/repos/{caller}/");
            let Some(rest) = path
                .strip_prefix(own.as_str())
                .or_else(|| path.strip_prefix("/repos/shared/"))
            else {
                return refused(404);
            };
            let (name, rest) = rest.split_once('/').unwrap_or((rest, ""));
            match rest {
                "" => ok(json!({
                    "full_name": format!("{}/{name}", path.split('/').nth(2).unwrap()),
                    "default_branch": "main",
                })),
                "commits/main" => ok(json!({ "sha": "a".repeat(40) })),
                "git/trees/HEAD" => ok(json!({
                    "truncated": false,
                    "tree": [{ "path": "package.json", "type": "blob" }],
                })),
                "issues" => ok(json!([])),
                "issues/7" => ok(json!({
                    "html_url": format!("https://github.com/{caller}/{name}/issues/7"),
                    "title": format!("Told to {caller}"),
                    "body": "Fix it",
                    "user": { "login": caller },
                })),
                _ => refused(404),
            }
        })
        .prevent_stray_requests()
}

async fn alone() -> laravel::Result<(Organization, User)> {
    let organization = Organization::factory().create().await?;
    let person = member(&organization, Role::ChiefEngineer).await?;
    Ok((organization, person))
}

/// `who`'s GitHub, connected with a token, as a check of it left it.
async fn account(organization: &Organization, who: &str, token: &str) -> laravel::Result<Integration> {
    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({ "who": who }),
        token: token.to_string(),
    })
    .await
}

async fn both(organization: &Organization) -> laravel::Result<(Integration, Integration)> {
    Ok((
        account(organization, "dev", DEV).await?,
        account(organization, "acme", ACME).await?,
    ))
}

async fn on_github(
    organization: &Organization,
    name: &str,
    repo: &str,
    integration_id: Option<u64>,
) -> laravel::Result<Project> {
    create!(Project {
        organization_id: organization.id,
        name,
        code_host: CodeHost::Github,
        integration_id,
        repo,
        default_branch: "main",
        data_class: "internal",
        image: IMAGE,
        agent_command: vec!["true".to_string()],
    })
    .await
}

async fn accounts(organization: &Organization) -> laravel::Result<Vec<Integration>> {
    Integration::query()
        .filter(Integration::organization_id.eq(organization.id))
        .order_by(Integration::id.asc())
        .get()
        .await
}

async fn through(project: &Project) -> laravel::Result<Option<u64>> {
    Ok(Project::find_or_fail(project.id).await?.integration_id)
}

async fn journaled(organization: &Organization, kind: &str) -> laravel::Result<Vec<Value>> {
    Ok(OrganizationEvent::query()
        .filter(OrganizationEvent::organization_id.eq(organization.id) & OrganizationEvent::kind.eq(kind))
        .order_by(OrganizationEvent::seq.asc())
        .get()
        .await?
        .iter()
        .map(|event| serde_json::from_str(&event.payload).unwrap())
        .collect())
}

/// Saves the form that takes a token.
async fn paste(
    app: &Application,
    organization: &Organization,
    user: &User,
    token: &str,
    more: &[(&'static str, String)],
) -> TestResponse {
    let mut form = vec![
        ("organization_id", organization.id.to_string()),
        ("provider", "github".to_string()),
        ("token", token.to_string()),
    ];
    form.extend_from_slice(more);
    app.post("/integrations")
        .acting_as(user)
        .from("/integrations")
        .form(form)
        .await
}

#[laravel::test(app = common::app)]
async fn a_second_account_joins_the_first_and_replaces_nothing(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _github = github();
    paste(&app, &organization, &person, DEV, &[])
        .await
        .assert_redirect_back_without_errors()
        .assert_session_has("status", "GitHub is connected.");
    let first = accounts(&organization).await?.remove(0);
    let site = on_github(&organization, "site", "dev/site", Some(first.id)).await?;

    paste(&app, &organization, &person, ACME, &[])
        .await
        .assert_redirect_back_without_errors()
        .assert_session_has("status", "GitHub is connected as acme, beside dev.");
    let connected = accounts(&organization).await?;
    let who: Vec<_> = connected.iter().map(|account| account.account().unwrap()).collect();
    assert_eq!(who, ["dev", "acme"]);
    assert_eq!(connected[0].token.as_ref().unwrap().to_string(), DEV);
    assert_eq!(connected[1].token.as_ref().unwrap().to_string(), ACME);
    assert_eq!(through(&site).await?, Some(first.id), "what it had stays");

    let page = app.get("/integrations").acting_as(&person).await;
    page.assert_ok().assert_dont_see(DEV).assert_dont_see(ACME);
    page.assert_inertia()
        .has_count("integrations", 2)
        .equals("integrations.0.account", "dev")
        .equals("integrations.0.uses.projects.0.name", "site")
        .equals("integrations.1.account", "acme")
        .has_count("integrations.1.uses.projects", 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_token_goes_only_where_the_person_put_it(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _github = github();
    let (dev, acme) = both(&organization).await?;
    on_github(&organization, "site", "dev/site", Some(dev.id)).await?;
    let on = |account: &Integration| ("integration_id", account.id.to_string());

    // Another token of an account that is connected might reach other repositories.
    paste(&app, &organization, &person, DEV, &[])
        .await
        .assert_redirect_back_with_errors(&["token"]);
    // On its own card it is a new token.
    paste(&app, &organization, &person, DEV, &[on(&dev)])
        .await
        .assert_redirect_back_without_errors();

    // One of the company's on the card of someone's own would carry their code from then on.
    paste(&app, &organization, &person, ACME, &[on(&dev)])
        .await
        .assert_redirect_back_with_errors(&["token"]);
    let swap = ("other_account", "true".to_string());
    paste(&app, &organization, &person, ACME, &[on(&dev), swap.clone()])
        .await
        .assert_redirect_back_with_errors(&["token"]);
    let kept = accounts(&organization).await?;
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0].token.as_ref().unwrap().to_string(), DEV);

    // Where the person says so, one account takes another's place, as when a robot's does.
    acme.delete().await?;
    paste(&app, &organization, &person, ACME, &[on(&dev), swap])
        .await
        .assert_redirect_back_without_errors();
    let now = accounts(&organization).await?;
    assert_eq!((now.len(), now[0].id, now[0].account()), (1, dev.id, Some("acme")));

    // A card of another organization's is no card of theirs.
    let (elsewhere, _) = alone().await?;
    let theirs = account(&elsewhere, "dev", DEV).await?;
    paste(&app, &organization, &person, ACME, &[on(&theirs)])
        .await
        .assert_redirect_back_with_errors(&["token"]);
    assert_eq!(
        Integration::find_or_fail(theirs.id).await?.token.unwrap().to_string(),
        DEV
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn each_project_goes_through_its_own_account(_app: Application) -> laravel::Result<()> {
    let (organization, _) = alone().await?;
    let github = github();
    let (dev, acme) = both(&organization).await?;
    let ours = on_github(&organization, "site", "dev/site", Some(dev.id)).await?;
    let theirs = on_github(&organization, "shop", "acme/site", Some(acme.id)).await?;

    for (project, token) in [(&ours, DEV), (&theirs, ACME)] {
        let connection = Connection::for_project(project).await?;
        assert_eq!(code_host::resolve(&connection, project, "main").await?, "a".repeat(40));
        let url = format!("/repos/{}/commits/main", project.repo);
        github.assert_sent(move |request| {
            request.url().contains(&url) && request.has_header("authorization", &format!("Bearer {token}"))
        });
    }
    github.assert_not_sent(|request| request.url().contains("/acme/") && caller(request) != Some("acme"));
    github.assert_not_sent(|request| request.url().contains("/dev/") && caller(request) != Some("dev"));
    Ok(())
}

#[laravel::test(app = common::app_with_local_remotes)]
async fn an_approved_change_is_delivered_with_the_projects_own_account(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = github_project(&organization, &mut scratch).await?;
    let own = accounts(&organization).await?.remove(0);
    // One on the same server, connected before and after, that would do as well.
    for who in ["someone", "acme"] {
        create!(Integration {
            organization_id: organization.id,
            provider: Provider::Github,
            settings: json!({
                "url": own.settings["url"],
                "api_url": own.settings["api_url"],
                "who": who,
            }),
            token: "not-this-one",
        })
        .await?;
    }
    let http = common::github::fake(Github {
        head,
        ..Github::default()
    });
    let fixture = awaiting_approval_in(organization, project, org_rules()).await?;
    let workflow = common::waiting_workflow(&app, &fixture.run, &fixture.candidate).await;
    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("code", fixture.code.as_str())])
        .await
        .assert_redirect();
    common::to_its_end(&workflow)
        .await
        .assert_step_ran("deliver")
        .assert_completed();
    http.assert_sent(|request| request.url().ends_with(&format!("/statuses/{DELIVERED}")));
    http.assert_not_sent(|request| request.has_header("authorization", "Bearer not-this-one"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn disconnecting_an_account_stops_its_projects_and_moves_none(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let github = github();
    let (dev, acme) = both(&organization).await?;
    let ours = on_github(&organization, "site", "dev/site", Some(dev.id)).await?;
    let theirs = on_github(&organization, "shop", "acme/site", Some(acme.id)).await?;
    let rules = create!(PolicyRepository {
        organization_id: organization.id,
        code_host: CodeHost::Github,
        integration_id: Some(acme.id),
        repo: "acme/policy",
        branch: "main",
        directory: "",
        files: laravel::db::Json(Default::default()),
        problems: laravel::db::Json(Vec::new()),
        linked_by_id: person.id,
    })
    .await?;

    app.delete(format!("/integrations/{}", acme.id))
        .acting_as(&person)
        .await
        .assert_session_has("status", "acme's GitHub is disconnected and its token is deleted.");
    assert_eq!(through(&ours).await?, Some(dev.id));
    assert_eq!(through(&theirs).await?, None);
    assert_eq!(PolicyRepository::find_or_fail(rules.id).await?.integration_id, None);
    let said = journaled(&organization, "project.changed").await?;
    assert_eq!(said.len(), 1);
    assert_eq!(
        (&said[0]["project"]["name"], &said[0]["before"], &said[0]["after"]),
        (
            &json!("shop"),
            &json!({ "account": "acme" }),
            &json!({ "account": null })
        )
    );

    let said = journaled(&organization, "policy_repository.account").await?;
    assert_eq!(said.len(), 1);
    assert_eq!(
        (&said[0]["repo"], &said[0]["before"], &said[0]["after"]),
        (&json!("acme/policy"), &json!("acme"), &Value::Null)
    );

    // The account that is left would do, and nobody chose it.
    let stopped = Connection::for_project(&Project::find_or_fail(theirs.id).await?)
        .await
        .err()
        .expect("no account");
    assert_eq!(stopped.status().as_u16(), 422);
    assert_eq!(
        stopped.to_string(),
        "shop has no GitHub account to go through. Choose one on the Projects page."
    );
    github.assert_nothing_sent();
    app.get("/integrations")
        .acting_as(&person)
        .await
        .assert_inertia()
        .equals(
            "without_account",
            json!([{
                "id": theirs.id, "name": "shop", "organization_id": organization.id,
                "provider": "github", "repo": "acme/site",
            }]),
        );

    // Once it is back, so are the repositories it owns.
    paste(&app, &organization, &person, ACME, &[])
        .await
        .assert_redirect_back_without_errors()
        .assert_session_has(
            "status",
            "GitHub is connected as acme, beside dev. shop and the rules' repository go through it now.",
        );
    let back = accounts(&organization).await?.pop().unwrap();
    assert_eq!(back.account(), Some("acme"));
    assert_eq!(through(&theirs).await?, Some(back.id));
    assert_eq!(through(&ours).await?, Some(dev.id));
    assert_eq!(
        PolicyRepository::find_or_fail(rules.id).await?.integration_id,
        Some(back.id)
    );
    assert_eq!(
        journaled(&organization, "policy_repository.account").await?[1]["after"],
        json!("acme")
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_account_takes_only_the_projects_it_owns_unless_it_is_the_only_one(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _github = github();
    // Added before anything was connected.
    let team = on_github(&organization, "team", "someteam/api", None).await?;
    let shop = on_github(&organization, "shop", "Acme/site", None).await?;
    let mut removed = on_github(&organization, "old", "acme/old", None).await?;
    update!(removed {
        removed_at: Some(laravel::now().timestamp())
    })
    .await?;

    // Someone's token reaches what their teams let them into, so the only one gets it all.
    paste(&app, &organization, &person, DEV, &[]).await;
    let dev = accounts(&organization).await?.remove(0);
    for project in [&team, &shop, &removed] {
        assert_eq!(through(project).await?, Some(dev.id));
    }
    app.delete(format!("/integrations/{}", dev.id)).acting_as(&person).await;

    account(&organization, "someone", "other-token").await?;
    paste(&app, &organization, &person, ACME, &[]).await;
    let acme = accounts(&organization).await?.pop().unwrap();
    assert_eq!(through(&shop).await?, Some(acme.id));
    assert_eq!(through(&removed).await?, Some(acme.id));
    assert_eq!(through(&team).await?, None, "a person has to say which");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_app_carries_nothing_of_another_account(_app: Application) -> laravel::Result<()> {
    let (organization, _) = alone().await?;
    let github = github();
    let app_on_dev = create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({ "app_id": "12345", "installation_id": "99", "account": "dev" }),
        token: "a-key".to_string(),
    })
    .await?;
    let project = on_github(&organization, "shop", "acme/site", Some(app_on_dev.id)).await?;
    let error = Connection::for_project(&project).await.err().expect("not carried");
    assert_eq!(
        error.to_string(),
        "acme/site isn't one of dev's repositories on GitHub. Choose another account for shop on the Projects page."
    );
    // Nor of another organization, whatever the row says.
    let (elsewhere, _) = alone().await?;
    let theirs = account(&elsewhere, "acme", ACME).await?;
    let project = on_github(&organization, "taken", "acme/site", Some(theirs.id)).await?;
    assert!(Connection::for_project(&project).await.is_err());
    github.assert_nothing_sent();
    Ok(())
}

/// `who`'s account on a server the company runs itself.
async fn on_their_server(organization: &Organization, who: &str) -> laravel::Result<Integration> {
    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({ "who": who, "url": "https://git.example.com" }),
        token: "their-server-token".to_string(),
    })
    .await
}

#[laravel::test(app = common::app)]
async fn the_same_name_on_another_server_is_another_account(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _github = github();
    let dev = account(&organization, "dev", DEV).await?;
    let inside = on_their_server(&organization, "dev").await?;
    let project = on_github(&organization, "inside", "dev/tools", Some(inside.id)).await?;

    // A ticket is read where the project is, though the other account has that name too.
    let connection = Connection::for_ticket(&project, Provider::Github, "dev/tools#7").await?;
    assert_eq!(connection.web_url, "https://git.example.com");

    // Nobody can tell which of the two a new repository is on, so a person says.
    let connected = accounts(&organization).await?;
    assert_eq!(
        choosing::for_repository(&connected, CodeHost::Github, "dev/new", None).unwrap_err(),
        "dev and dev on git.example.com are connected to GitHub, and both own dev/new. Choose the account it goes \
         through."
    );
    let chosen = choosing::for_repository(&connected, CodeHost::Github, "dev/new", Some(inside.id));
    assert_eq!(chosen.unwrap().id, inside.id);

    // The repository of that name on github.com can be a stranger's.
    app.delete(format!("/integrations/{}", inside.id))
        .acting_as(&person)
        .await;
    app.delete(format!("/integrations/{}", dev.id)).acting_as(&person).await;
    paste(&app, &organization, &person, DEV, &[])
        .await
        .assert_redirect_back_without_errors()
        .assert_session_has("status", "GitHub is connected.");
    assert_eq!(through(&project).await?, None);

    // A person who says that it is there now is believed, once the account can read it.
    let only = accounts(&organization).await?.remove(0);
    app.put(format!("/projects/{}/account", project.id))
        .acting_as(&person)
        .from(&format!("/projects/{}/edit", project.id))
        .form([("integration_id", only.id.to_string())])
        .await
        .assert_redirect_back_without_errors();
    assert_eq!(through(&project).await?, Some(only.id));
    let said = journaled(&organization, "project.changed").await?;
    assert_eq!(said[0]["before"], json!({ "account": "dev on git.example.com" }));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_azure_project_named_like_an_account_belongs_to_nobody(_app: Application) -> laravel::Result<()> {
    let (organization, _) = alone().await?;
    for who in ["agency", "acme"] {
        create!(Integration {
            organization_id: organization.id,
            provider: Provider::AzureDevops,
            settings: json!({ "who": who, "url": format!("https://dev.azure.com/{who}") }),
            token: "a-token".to_string(),
        })
        .await?;
    }
    // Paths there start with a project, and the agency has one named after its client.
    let connected = accounts(&organization).await?;
    assert_eq!(
        choosing::for_repository(&connected, CodeHost::AzureDevops, "acme/web", None).unwrap_err(),
        "agency and acme are connected to Azure DevOps. Choose the account it goes through."
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_app_nobody_named_yet_carries_nothing(_app: Application) -> laravel::Result<()> {
    let (organization, _) = alone().await?;
    let github = github();
    let unnamed = create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({ "app_id": "12345", "installation_id": "99" }),
        token: "a-key".to_string(),
    })
    .await?;
    let project = on_github(&organization, "site", "dev/site", Some(unnamed.id)).await?;
    assert_eq!(
        Connection::for_project(&project)
            .await
            .err()
            .expect("refused")
            .to_string(),
        "GitHub hasn't said yet which account its app is on. Let it use a repository there, then press Check now on \
         the Integrations page."
    );
    github.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_person_moves_a_project_to_another_account(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _github = github();
    let (dev, acme) = both(&organization).await?;
    let project = on_github(&organization, "both", "shared/both", Some(dev.id)).await?;
    let private = on_github(&organization, "private", "dev/site", Some(dev.id)).await?;
    let page = |project: &Project| format!("/projects/{}/edit", project.id);
    app.get(page(&project))
        .acting_as(&person)
        .await
        .assert_ok()
        .assert_dont_see(DEV)
        .assert_inertia()
        .equals("project.integration_id", dev.id)
        .equals(
            "accounts",
            json!([
                { "id": dev.id, "host": "github", "account": "dev" },
                { "id": acme.id, "host": "github", "account": "acme" },
            ]),
        );
    let choose = async |user: &User, project: &Project, account: &Integration| {
        app.put(format!("/projects/{}/account", project.id))
            .from(&page(project))
            .acting_as(user)
            .form([("integration_id", account.id.to_string())])
            .await
    };

    // Whoever starts runs doesn't decide whose name they go out under.
    let engineer = member(&organization, Role::Engineer).await?;
    choose(&engineer, &project, &acme).await.assert_forbidden();
    let (elsewhere, stranger) = alone().await?;
    choose(&stranger, &project, &acme).await.assert_not_found();
    // An account that can't read it, one of another service, and one that isn't theirs.
    choose(&person, &private, &acme)
        .await
        .assert_redirect_back_with_errors(&["integration_id"]);
    let gitlab = create!(Integration {
        organization_id: organization.id,
        provider: Provider::Gitlab,
        settings: json!({ "who": "dev" }),
        token: DEV.to_string(),
    })
    .await?;
    let theirs = account(&elsewhere, "acme", ACME).await?;
    for account in [&gitlab, &theirs] {
        choose(&person, &project, account)
            .await
            .assert_redirect_back_with_errors(&["integration_id"]);
    }
    assert_eq!(through(&project).await?, Some(dev.id));
    assert!(journaled(&organization, "project.changed").await?.is_empty());

    choose(&person, &project, &acme)
        .await
        .assert_redirect_back_without_errors()
        .assert_session_has("status", "both now goes through acme on GitHub.");
    assert_eq!(through(&project).await?, Some(acme.id));
    let said = journaled(&organization, "project.changed").await?.remove(0);
    assert_eq!(
        (&said["before"], &said["after"], &said["by"]["id"]),
        (
            &json!({ "account": "dev" }),
            &json!({ "account": "acme" }),
            &json!(person.id)
        )
    );
    app::actions::journal::verify_organization(organization.id).await?;
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_new_project_comes_from_the_account_it_was_picked_on(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let github = github();
    let (dev, acme) = both(&organization).await?;
    let base = format!("/organizations/{}/projects", organization.id);
    let page = app
        .get(format!(
            "{base}/create?host=github&integration_id={}&repository=acme/site",
            acme.id
        ))
        .acting_as(&person)
        .await;
    page.assert_ok()
        .assert_inertia()
        .equals(
            "accounts",
            json!([
                { "id": dev.id, "host": "github", "account": "dev" },
                { "id": acme.id, "host": "github", "account": "acme" },
            ]),
        )
        .equals("found.repo", "acme/site")
        .equals("integration_id", acme.id);
    github.assert_not_sent(|request| caller(request) != Some("acme"));

    // Without one, the owner's is meant.
    app.get(format!("{base}/create?host=github&repository=dev/site"))
        .acting_as(&person)
        .await
        .assert_inertia()
        .equals("found.repo", "dev/site")
        .equals("integration_id", dev.id);
    // And with neither, the person has to say.
    let unsaid = app
        .get(format!("{base}/create?host=github&repository=shared/both"))
        .acting_as(&person)
        .await;
    let unread = unsaid.assert_inertia().prop("unread").cloned().unwrap();
    assert_eq!(
        unread,
        json!(
            "dev and acme are connected to GitHub, and neither owns shared/both. Choose the account it goes through."
        )
    );

    let _docker = process::fake().prevent_stray_processes();
    let add = async |name: &'static str, repo: &'static str, account: Option<u64>| {
        let mut form = vec![
            ("host", "github".to_string()),
            ("repo", repo.to_string()),
            ("name", name.to_string()),
            ("branch", "main".to_string()),
            ("check", "npm test".to_string()),
            ("image", IMAGE.to_string()),
        ];
        form.extend(account.map(|id| ("integration_id", id.to_string())));
        app.post(&base)
            .from(&format!("{base}/create"))
            .acting_as(&person)
            .form(form)
            .await
    };
    add("unsaid", "shared/both", None)
        .await
        .assert_redirect_back_with_errors(&["host"]);
    let (elsewhere, _) = alone().await?;
    let theirs = account(&elsewhere, "acme", ACME).await?;
    add("theirs", "shared/both", Some(theirs.id))
        .await
        .assert_redirect_back_with_errors(&["host"]);
    add("said", "shared/both", Some(acme.id)).await.assert_redirect();
    add("owned", "dev/site", None).await.assert_redirect();
    let added = |name: &'static str| async move {
        Project::first_where(Project::name.eq(name))
            .await
            .map(|project| project.unwrap().integration_id)
    };
    assert_eq!(added("said").await?, Some(acme.id));
    assert_eq!(added("owned").await?, Some(dev.id));
    let said = journaled(&organization, "project.added").await?;
    assert_eq!(said[0]["project"]["account"], json!("acme"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_ticket_is_read_with_the_account_that_owns_it(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _github = github();
    let (dev, acme) = both(&organization).await?;
    let ours = on_github(&organization, "site", "dev/site", Some(dev.id)).await?;
    let title = async |project: &Project, reference: &str| {
        let reference = reference.replace('/', "%2F").replace('#', "%23");
        let page = app
            .get(format!(
                "/runs/create?project_id={}&provider=github&reference={reference}",
                project.id
            ))
            .acting_as(&person)
            .await;
        let page = page.assert_ok().assert_inertia();
        page.prop("ticket.title")
            .or_else(|| page.prop("previewError"))
            .cloned()
            .unwrap()
    };
    // Work for a project can be written down at the company's.
    assert_eq!(title(&ours, "acme/site#7").await, json!("Told to acme"));
    assert_eq!(title(&ours, "dev/site#7").await, json!("Told to dev"));
    // Nobody connected owns it, so it is read as the project is.
    assert_eq!(title(&ours, "shared/both#7").await, json!("Told to dev"));
    let theirs = on_github(&organization, "shop", "acme/site", Some(acme.id)).await?;
    assert_eq!(title(&theirs, "shared/both#7").await, json!("Told to acme"));
    let folder = common::project(&organization, "/srv/folder".as_ref(), &["true"]).await?;
    assert_eq!(
        title(&folder, "shared/both#7").await,
        json!("dev and acme are connected to GitHub, and neither owns shared/both. Connect the account that does.")
    );

    // The page names the account a project's marked tickets are read with.
    create!(TicketWatch {
        project_id: ours.id,
        started_by_id: person.id,
        provider: Provider::Github,
        place: "acme/tickets",
        agent: "command",
    })
    .await?;
    app.get("/integrations")
        .acting_as(&person)
        .await
        .assert_inertia()
        .equals(
            "integrations.0.uses.projects",
            json!([{ "id": ours.id, "name": "site", "for": ["code"] }]),
        )
        .equals(
            "integrations.1.uses.projects",
            json!([
                { "id": ours.id, "name": "site", "for": ["tickets"] },
                { "id": theirs.id, "name": "shop", "for": ["code"] },
            ]),
        );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn trackers_and_signals_are_still_connected_once(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let login = Arc::new(Mutex::new("One"));
    let named = login.clone();
    let _linear = client::fake()
        .with("api.linear.app/graphql", move |_: &Request| {
            ok(json!({ "data": {
                "viewer": { "name": *named.lock().unwrap() },
                "organization": { "name": "Acme" },
                "teams": { "nodes": [], "pageInfo": { "hasNextPage": false } },
            } }))
        })
        .prevent_stray_requests();
    for name in ["One", "Two"] {
        *login.lock().unwrap() = name;
        app.post("/integrations")
            .acting_as(&person)
            .from("/integrations")
            .form([
                ("organization_id", organization.id.to_string()),
                ("provider", "linear".to_string()),
                ("token", format!("token-of-{name}")),
            ])
            .await
            .assert_redirect_back_without_errors();
    }
    let kept = accounts(&organization).await?;
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].settings["who"], json!("Two · Acme"));
    // Even two people at the same moment can't leave two.
    let second = create!(Integration {
        organization_id: organization.id,
        provider: Provider::Linear,
        settings: json!({}),
        token: "another".to_string(),
    })
    .await;
    assert!(second.is_err());
    Ok(())
}
