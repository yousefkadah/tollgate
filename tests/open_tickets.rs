//! Acceptance (V54): a wish and a run start from a list of the tickets that are open, newest change
//! first, with nobody typing a number. Every tracker is offered, and one that isn't connected says
//! so. Tollgate only reads for it.

mod common;

use std::sync::{Arc, Mutex};

use app::integrations::{TicketSource, tickets::Ticket};
use app::models::{
    AgentRun, CodeHost, Integration, Organization, Project, Provider, Role, RunMode, RunStatus, TicketWatch, User,
};
use laravel::db::Json;
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::github::API;
use common::{IMAGE, active_rules, member, org_rules};

struct Team {
    organization: Organization,
    chief: User,
    engineer: User,
}

async fn team() -> laravel::Result<Team> {
    let organization = Organization::factory().create().await?;
    active_rules(&organization, org_rules()).await?;
    Ok(Team {
        chief: member(&organization, Role::ChiefEngineer).await?,
        engineer: member(&organization, Role::Engineer).await?,
        organization,
    })
}

impl Team {
    async fn project(&self, name: &str, host: CodeHost, repo: &str) -> laravel::Result<Project> {
        create!(Project {
            organization_id: self.organization.id,
            name,
            code_host: host,
            repo,
            default_branch: "main",
            data_class: "internal",
            image: IMAGE,
            agent_command: vec!["true".to_string()],
        })
        .await
    }

    async fn connect(&self, provider: Provider, settings: Value) -> laravel::Result<Integration> {
        create!(Integration {
            organization_id: self.organization.id,
            provider: provider,
            settings: settings,
            token: "the-token",
        })
        .await
    }
}

/// A run that once started in `project` from the ticket `reference`.
async fn started(project: &Project, person: &User, provider: Provider, reference: &str) -> laravel::Result<AgentRun> {
    let source: TicketSource = Ticket {
        provider,
        reference: reference.into(),
        url: "https://tracker.test/1".into(),
        title: "Once".into(),
        body: String::new(),
        author: None,
        internal_id: None,
    }
    .source();
    create!(AgentRun {
        project_id: project.id,
        requested_by_id: person.id,
        ticket: "Once",
        rule_version_ids: Vec::<u64>::new(),
        base_ref: "main",
        mode: RunMode::Build,
        agent: "command",
        status: RunStatus::Delivered,
        ticket_source: Json(source),
    })
    .await
}

async fn listed(app: &Application, project: &Project, of: &str, person: &User) -> TestResponse {
    app.get(format!("/projects/{}/tickets?{of}", project.id))
        .header("accept", "application/json")
        .acting_as(person)
        .await
}

async fn refused(app: &Application, project: &Project, of: &str, person: &User) -> (u16, String) {
    let answer = listed(app, project, of, person).await;
    let said = answer.json()["message"].as_str().unwrap_or_default().to_string();
    (answer.status().as_u16(), said)
}

fn references(answer: &TestResponse) -> Vec<String> {
    let listed = answer.json();
    let tickets = listed["tickets"].as_array().expect("a list");
    tickets
        .iter()
        .map(|ticket| ticket["reference"].as_str().unwrap().to_string())
        .collect()
}

#[laravel::test(app = common::app)]
async fn every_tracker_is_offered_and_says_whether_it_is_connected(app: Application) -> laravel::Result<()> {
    let team = team().await?;
    team.project("shop", CodeHost::Github, "acme/shop").await?;
    team.connect(Provider::Github, json!({ "api_url": API })).await?;
    for address in ["/wishes", "/runs/create"] {
        for (person, may_connect) in [(&team.engineer, false), (&team.chief, true)] {
            let page = app.get(address).acting_as(person).await;
            let page = page.assert_ok().assert_inertia();
            page.equals(&format!("trackers.{}.may_connect", team.organization.id), may_connect)
                .satisfies(&format!("trackers.{}.all", team.organization.id), |all: Vec<Value>| {
                    let said: Vec<_> = all
                        .iter()
                        .map(|one| (one["name"].as_str().unwrap(), one["connected"].as_bool().unwrap()))
                        .collect();
                    said == [("GitHub", true), ("GitLab", false), ("Jira", false), ("Linear", false)]
                });
        }
    }
    Ok(())
}

fn issue(number: u64, title: &str) -> Value {
    json!({
        "number": number, "state": "open", "title": title, "assignee": null,
        "html_url": format!("https://github.test/acme/shop/issues/{number}"),
    })
}

/// A GitHub that answers each page of a repository's open issues with one of `pages`.
fn github(pages: Vec<Vec<Value>>) -> HttpFake {
    client::fake()
        .with("api.github.test/*", move |request: &Request| {
            assert_eq!(request.method().as_str(), "GET", "it only reads");
            let url = request.url().to_string();
            assert!(url.contains("/repos/acme/shop/issues?"), "{url}");
            let page = (1..=9).find(|page| url.contains(&format!("&page={page}"))).unwrap_or(1);
            client::response().json(Value::Array(pages.get(page - 1).cloned().unwrap_or_default()))
        })
        .prevent_stray_requests()
}

#[laravel::test(app = common::app)]
async fn the_open_issues_of_a_projects_repository_are_listed(app: Application) -> laravel::Result<()> {
    let team = team().await?;
    let shop = team.project("shop", CodeHost::Github, "acme/shop").await?;
    team.connect(Provider::Github, json!({ "api_url": API })).await?;
    let run = started(&shop, &team.engineer, Provider::Github, "acme/shop#7").await?;
    let mut taken = issue(7, "Fees are doubled");
    taken["assignee"] = json!({ "login": "ada" });
    let mut pull = issue(8, "Fix the fees");
    pull["pull_request"] = json!({});
    let http = github(vec![vec![taken, pull, issue(3, "Show the opening hours")]]);

    let answer = listed(&app, &shop, "provider=github", &team.engineer).await;
    answer.assert_ok();
    assert_eq!(
        answer.json(),
        json!({
            "more": false,
            "only": null,
            "tickets": [
                {
                    "reference": "acme/shop#7", "title": "Fees are doubled", "status": null, "priority": null,
                    "assignee": "ada", "taken": true, "project": null, "due": null,
                    "run": { "id": run.id, "status": "delivered" },
                },
                {
                    "reference": "acme/shop#3", "title": "Show the opening hours", "status": null,
                    "priority": null, "assignee": null, "taken": false, "project": null, "due": null, "run": null,
                },
            ],
        }),
        "a pull request is no ticket"
    );
    http.assert_sent(|request| {
        let url = request.url();
        url.contains("state=open") && url.contains("sort=updated") && url.contains("direction=desc")
    });
    Ok(())
}

#[laravel::test(app = common::app)]
async fn many_open_pull_requests_dont_hide_the_issues(app: Application) -> laravel::Result<()> {
    let team = team().await?;
    let shop = team.project("shop", CodeHost::Github, "acme/shop").await?;
    team.connect(Provider::Github, json!({ "api_url": API })).await?;
    let pulls = (100..200).map(|number| {
        let mut pull = issue(number, "A change");
        pull["pull_request"] = json!({});
        pull
    });
    let http = github(vec![pulls.collect(), vec![issue(3, "Show the opening hours")]]);

    let answer = listed(&app, &shop, "provider=github", &team.engineer).await;
    assert_eq!(references(&answer), ["acme/shop#3"]);
    assert_eq!(answer.json()["more"], json!(false));
    assert_eq!(http.sent().len(), 2);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_list_that_isnt_there_says_why(app: Application) -> laravel::Result<()> {
    let team = team().await?;
    let shop = team.project("shop", CodeHost::Github, "acme/shop").await?;
    let http = client::fake()
        .with("api.github.test/*", |_: &Request| client::response().status(410))
        .prevent_stray_requests();
    let asked = async |of: &str| refused(&app, &shop, of, &team.engineer).await;

    assert_eq!(
        asked("provider=github").await,
        (422, "Set up the GitHub integration first.".into())
    );
    assert_eq!(
        asked("provider=jira").await,
        (422, "Set up the Jira integration first.".into())
    );
    assert_eq!(
        asked("provider=gitlab").await,
        (422, "shop isn't on GitLab. Type the number of its issue there.".into())
    );
    assert_eq!(
        asked("provider=sentry").await,
        (422, "Tollgate doesn't read tickets from Sentry yet.".into())
    );
    http.assert_nothing_sent();

    team.connect(Provider::Github, json!({ "api_url": API })).await?;
    assert_eq!(
        asked("provider=github").await,
        (422, "Issues are switched off for acme/shop on GitHub.".into())
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_who_may_start_runs_sees_a_list(app: Application) -> laravel::Result<()> {
    let team = team().await?;
    let shop = team.project("shop", CodeHost::Github, "acme/shop").await?;
    team.connect(Provider::Github, json!({ "api_url": API })).await?;
    let http = github(vec![vec![issue(3, "Show the opening hours")]]);
    let auditor = member(&team.organization, Role::Auditor).await?;
    let other = Organization::factory().create().await?;
    let stranger = member(&other, Role::ChiefEngineer).await?;
    listed(&app, &shop, "provider=github", &auditor)
        .await
        .assert_forbidden();
    listed(&app, &shop, "provider=github", &stranger)
        .await
        .assert_not_found();
    http.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_gitlab_project_lists_its_issues(app: Application) -> laravel::Result<()> {
    let team = team().await?;
    let shop = team.project("shop", CodeHost::Gitlab, "acme/web/shop").await?;
    team.connect(Provider::Gitlab, json!({ "url": "https://gitlab.test" }))
        .await?;
    let http = client::fake()
        .with(
            "gitlab.test/api/v4/projects/*",
            json!([{
                "iid": 4, "title": "Fees are doubled", "state": "opened", "assignees": [{ "name": "Ada" }],
                "due_date": "2027-01-31", "web_url": "https://gitlab.test/acme/web/shop/-/issues/4",
            }]),
        )
        .prevent_stray_requests();
    let answer = listed(&app, &shop, "provider=gitlab", &team.engineer).await;
    answer.assert_ok();
    let ticket = &answer.json()["tickets"][0];
    assert_eq!(ticket["reference"], "acme/web/shop#4");
    assert_eq!(
        (&ticket["assignee"], &ticket["due"]),
        (&json!("Ada"), &json!("2027-01-31"))
    );
    http.assert_sent(|request| {
        request.url().contains("/projects/acme%2Fweb%2Fshop/issues?") && request.url().contains("state=opened")
    });
    Ok(())
}

/// A Jira and a Linear that note what they are asked for.
fn trackers(asked: Arc<Mutex<Vec<String>>>) -> HttpFake {
    let (jql, filter) = (asked.clone(), asked);
    client::fake()
        .with("jira.test/rest/api/2/search*", move |request: &Request| {
            assert_eq!(request.method().as_str(), "GET", "it only reads");
            let url = client::reqwest::Url::parse(request.url()).unwrap();
            let wanted = url.query_pairs().find(|(name, _)| name == "jql").unwrap().1.to_string();
            jql.lock().unwrap().push(wanted);
            client::response().json(json!({ "issues": [{ "key": "ENG-7", "fields": {
                "summary": "Fees are doubled",
                "status": { "name": "To do", "statusCategory": { "key": "new" } },
                "priority": { "name": "High" }, "assignee": { "displayName": "Ada" },
                "duedate": "2027-01-31", "project": { "key": "ENG", "name": "Engineering" },
            } }] }))
        })
        .with("api.linear.app/graphql", move |request: &Request| {
            let wanted = &request.data()["variables"]["filter"];
            filter.lock().unwrap().push(wanted["team"].to_string());
            client::response().json(json!({ "data": { "issues": {
                "pageInfo": { "hasNextPage": true },
                "nodes": [{
                    "identifier": "ENG-7", "title": "Fees are doubled", "priorityLabel": "No priority",
                    "dueDate": null, "state": { "name": "Todo", "type": "unstarted" }, "assignee": null,
                    "team": { "name": "Engineering" },
                }],
            } } }))
        })
        .prevent_stray_requests()
}

#[laravel::test(app = common::app)]
async fn whoever_connects_services_sees_all_that_is_open_in_jira_and_linear(app: Application) -> laravel::Result<()> {
    let team = team().await?;
    let shop = team.project("shop", CodeHost::Local, "/srv/shop").await?;
    team.connect(Provider::Jira, json!({ "url": "https://jira.test" }))
        .await?;
    team.connect(Provider::Linear, json!({})).await?;
    let asked = Arc::new(Mutex::new(Vec::new()));
    let _http = trackers(asked.clone());

    let jira = listed(&app, &shop, "provider=jira", &team.chief).await;
    jira.assert_ok();
    assert_eq!(
        jira.json(),
        json!({ "more": false, "only": null, "tickets": [{
            "reference": "ENG-7", "title": "Fees are doubled", "status": "To do", "priority": "High",
            "assignee": "Ada", "taken": true, "project": "Engineering", "due": "2027-01-31", "run": null,
        }] })
    );
    let linear = listed(&app, &shop, "provider=linear", &team.chief).await.json();
    assert_eq!(linear["more"], json!(true));
    let ticket = &linear["tickets"][0];
    assert_eq!((&ticket["status"], &ticket["priority"]), (&json!("Todo"), &Value::Null));
    assert_eq!(
        *asked.lock().unwrap(),
        ["statusCategory != Done ORDER BY updated DESC", "null"]
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn others_see_only_the_places_work_already_comes_from(app: Application) -> laravel::Result<()> {
    let team = team().await?;
    let shop = team.project("shop", CodeHost::Local, "/srv/shop").await?;
    team.connect(Provider::Jira, json!({ "url": "https://jira.test" }))
        .await?;
    team.connect(Provider::Linear, json!({})).await?;
    let asked = Arc::new(Mutex::new(Vec::new()));
    let http = trackers(asked.clone());

    // Nobody gave an agent a ticket from there yet, so nothing says which ones are for everybody.
    let none = listed(&app, &shop, "provider=jira", &team.engineer).await;
    assert_eq!(none.json(), json!({ "more": false, "only": [], "tickets": [] }));
    http.assert_nothing_sent();

    started(&shop, &team.chief, Provider::Jira, "ENG-3").await?;
    started(&shop, &team.chief, Provider::Linear, "OPS-3").await?;
    create!(TicketWatch {
        project_id: shop.id,
        started_by_id: team.chief.id,
        provider: Provider::Jira,
        place: "web",
        agent: "command",
    })
    .await?;
    // What an agent was given for a project this person doesn't see stays out.
    let mut secret = team.project("secret", CodeHost::Local, "/srv/secret").await?;
    started(&secret, &team.chief, Provider::Jira, "BOARD-3").await?;
    update!(secret { limited: true }).await?;

    let some = listed(&app, &shop, "provider=jira", &team.engineer).await.json();
    assert_eq!(some["only"], json!(["ENG", "WEB"]));
    assert_eq!(some["tickets"][0]["reference"], "ENG-7");
    let some = listed(&app, &shop, "provider=linear", &team.engineer).await.json();
    assert_eq!(some["only"], json!(["OPS"]));
    assert_eq!(
        *asked.lock().unwrap(),
        [
            "project in (\"ENG\", \"WEB\") AND statusCategory != Done ORDER BY updated DESC",
            "{\"key\":{\"in\":[\"OPS\"]}}"
        ]
    );
    Ok(())
}
