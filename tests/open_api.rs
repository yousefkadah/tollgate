//! Acceptance: a company's own system that has an API connects by one press too. The API says in
//! a description (OpenAPI) what it can do and where people sign in, so nobody has to teach
//! Tollgate anything about it.
//!
//! What it says is believed only about its own server. Tollgate asks for the permissions that
//! reading tasks takes and no others, and never sends the API anything that could change it.

mod common;

use std::sync::{Arc, Mutex};

use app::actions::connections;
use app::integrations::{Connection, tickets};
use app::models::{Organization, Provider, Role, User};
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use common::sign_in::{
    HOST, SECRET, allow, alone, bearer, come_back, encoded, ok, page_of, press, query, refuse, stored, there, tokens,
};
use common::{Scratch, active_rules, member, org_rules};

/// Where the API describes itself.
const ABOUT: &str = "https://crm.example.com/developers/openapi.json";
const KEY: &str = "a-key-they-made";

/// What the stand-in answers, for a test to change.
struct Answers {
    about: (u16, Value),
    registered: (u16, Value),
    tasks: Vec<Value>,
    /// What it refuses each request with, if it does.
    refuses: Option<u16>,
    /// What it answers when asked for one task, in place of that one.
    instead: Option<Value>,
}

struct System {
    answers: Arc<Mutex<Answers>>,
    http: HttpFake,
}

fn about() -> Value {
    json!({
        "openapi": "3.1.0",
        "info": { "title": "Acme CRM", "version": "1" },
        "servers": [{ "url": "https://crm.example.com/api/v1" }],
        "security": [{ "acme": [] }],
        "paths": {
            "/clients": { "get": { "operationId": "listClients", "x-permission": "clients.list" } },
            "/clients/{id}": {
                "parameters": [{ "$ref": "#/components/parameters/Id" }],
                "get": { "operationId": "getClient", "x-permission": "clients.view" },
            },
            "/tasks": {
                "get": {
                    "operationId": "listTasks",
                    "x-permission": "tasks.list",
                    "parameters": [
                        { "$ref": "#/components/parameters/Page" },
                        { "$ref": "#/components/parameters/PerPage" },
                        { "name": "changed_since", "in": "query", "schema": { "type": "string", "format": "date-time" } },
                        { "name": "status", "in": "query", "schema": { "$ref": "#/components/schemas/Status" } },
                        { "name": "X-Trace", "in": "header", "schema": { "type": "string" } },
                    ],
                },
                "post": { "operationId": "createTask", "x-permission": "tasks.create" },
            },
            "/tasks/deleted": {
                "get": {
                    "operationId": "listDeletedTasks",
                    "x-permission": "tasks.list",
                    "parameters": [{ "name": "since", "in": "query", "required": true, "schema": { "type": "string" } }],
                },
            },
            "/tasks/{id}": {
                "parameters": [{ "$ref": "#/components/parameters/Id" }],
                "get": { "operationId": "getTask", "x-permission": "tasks.view" },
                "patch": { "operationId": "updateTask", "x-permission": "tasks.update" },
                "delete": { "operationId": "deleteTask", "x-permission": "tasks.delete" },
            },
        },
        "components": {
            "securitySchemes": {
                "acme": {
                    "type": "oauth2",
                    "flows": {
                        "clientCredentials": { "tokenUrl": "https://crm.example.com/oauth/token", "scopes": {} },
                        "authorizationCode": {
                            "authorizationUrl": "https://crm.example.com/oauth/authorize",
                            "tokenUrl": "https://crm.example.com/oauth/token",
                            "scopes": {
                                "clients.list": "List clients",
                                "clients.view": "View a client",
                                "tasks.list": "List tasks",
                                "tasks.view": "View a task",
                                "tasks.create": "Create a task",
                                "tasks.update": "Change a task",
                                "tasks.delete": "Delete a task",
                            },
                        },
                    },
                },
            },
            "parameters": {
                "Id": { "name": "id", "in": "path", "required": true, "schema": { "type": "string" } },
                "Page": { "name": "page", "in": "query", "schema": { "type": "integer", "minimum": 1 } },
                "PerPage": { "name": "per_page", "in": "query", "schema": { "type": "integer", "maximum": 50 } },
            },
            "schemas": {
                "Status": { "type": "string", "enum": ["new", "in_progress", "completed", "cancelled"] },
            },
        },
    })
}

/// A task that was last changed on the `day` of November.
fn task(id: u64, title: &str, status: &str, day: u64) -> Value {
    json!({
        "id": id.to_string(),
        "title": title,
        "description": format!("What {title} is about."),
        "status": status,
        "priority": "high",
        "due_date": "2027-02-01",
        "assignee_user_ids": ["7"],
        "created_by": { "kind": "user", "name": "Grace" },
        "updated_at": format!("2026-11-{day:02}T08:00:00Z"),
    })
}

impl System {
    fn new() -> System {
        let answers = Arc::new(Mutex::new(Answers {
            about: (200, about()),
            registered: (201, json!({ "client_id": "tollgate-at-the-crm" })),
            tasks: vec![
                task(41, "Old and gone", "completed", 1),
                task(42, "Fees are doubled", "new", 2),
                task(43, "The list jumps", "in_progress", 3),
            ],
            refuses: None,
            instead: None,
        }));
        let (about, registered, asked) = (answers.clone(), answers.clone(), answers.clone());
        let http = client::fake()
            .with("crm.example.com/developers/openapi.json", move |request: &Request| {
                assert!(request.header("authorization").is_none(), "anyone may read it");
                let (status, body) = about.lock().unwrap().about.clone();
                client::response().status(status).json(body)
            })
            .with("crm.example.com/api/v1/oauth/register", move |request: &Request| {
                let asked: Value = request.json().unwrap();
                assert_eq!(asked["client_name"], "Tollgate");
                assert_eq!(asked["token_endpoint_auth_method"], "none");
                assert_eq!(
                    asked["redirect_uris"],
                    json!(["http://localhost:8000/integrations/callback/crm.example.com"])
                );
                let (status, body) = registered.lock().unwrap().registered.clone();
                client::response().status(status).json(body)
            })
            .with(
                "crm.example.com/oauth/token",
                tokens("crm", &["client_id=tollgate-at-the-crm"]),
            )
            .with("crm.example.com/api/v1/*", move |request: &Request| {
                answer(&asked.lock().unwrap(), request)
            })
            .prevent_stray_requests();
        System { answers, http }
    }

    fn change(&self, change: impl FnOnce(&mut Answers)) {
        change(&mut self.answers.lock().unwrap());
    }

    fn describes(&self, change: impl FnOnce(&mut Value)) {
        let mut described = about();
        change(&mut described);
        self.change(|answers| answers.about = (200, described));
    }
}

/// What the API says to one request.
fn answer(answers: &Answers, request: &Request) -> FakeResponse {
    assert_eq!(request.method(), "GET", "Tollgate only reads");
    if !bearer(request, "crm") && !request.has_header("authorization", &format!("Bearer {KEY}")) {
        return refuse(401);
    }
    if let Some(status) = answers.refuses {
        return refuse(status);
    }
    let (path, _) = request.url().split_once('?').unwrap_or((request.url(), ""));
    match path.trim_start_matches("https://crm.example.com/api/v1") {
        "/tasks" => ok(listed(&answers.tasks, request)),
        path => {
            let id = path.strip_prefix("/tasks/").expect("Tollgate asks for nothing else");
            match answers.tasks.iter().find(|task| task["id"] == id) {
                Some(task) => ok(json!({ "data": answers.instead.as_ref().unwrap_or(task) })),
                None => refuse(404),
            }
        }
    }
}

/// A page of the tasks, the oldest change first, as APIs list them for programs that keep up.
fn listed(tasks: &[Value], request: &Request) -> Value {
    let url = request.url();
    let asked = |name: &str| match url.contains('?') {
        true => query(url, name),
        false => String::new(),
    };
    assert_eq!(asked("per_page"), "50", "as many as it gives at once");
    let page: usize = asked("page").parse().unwrap_or(1);
    let (status, since) = (asked("status"), asked("changed_since").replace("%3A", ":"));
    let mut found: Vec<&Value> = tasks
        .iter()
        .filter(|task| status.is_empty() || task["status"] == status.as_str())
        .filter(|task| task["updated_at"].as_str().unwrap() >= since.as_str())
        .collect();
    found.sort_by_key(|task| task["updated_at"].as_str().unwrap().to_string());
    let more = found.len() > page * 50;
    let shown: Vec<&Value> = found.into_iter().skip((page - 1) * 50).take(50).collect();
    json!({ "data": shown, "meta": { "page": page, "per_page": 50, "has_more": more } })
}

fn asked_for() -> Value {
    json!({ "provider": "own_system", "url": ABOUT })
}

async fn connect(app: &Application, organization: &Organization, person: &User) {
    let (_, back) = allow(app, organization, person, asked_for()).await;
    back.assert_session_has("status", "Your system is connected.");
}

/// Asks for a sign-in and returns why there is none.
async fn turned_away(app: &Application, organization: &Organization, person: &User) -> String {
    let started = press(app, organization, person, asked_for()).await;
    started.assert_unprocessable();
    started.json()["errors"]["provider"][0].as_str().unwrap().to_string()
}

#[laravel::test(app = common::app)]
async fn a_company_connects_its_api_by_allowing_tollgate_there(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let system = System::new();
    let started = press(&app, &organization, &person, asked_for()).await;
    let url = there(&started);
    assert!(url.starts_with("https://crm.example.com/oauth/authorize?"), "{url}");
    assert_eq!(query(&url, "client_id"), "tollgate-at-the-crm");
    assert_eq!(query(&url, "code_challenge_method"), "S256");
    assert_eq!(
        query(&url, "scope"),
        "tasks.list%20tasks.view",
        "and nothing that changes a task"
    );
    assert_eq!(
        query(&url, "resource"),
        "",
        "the description says nothing about such a thing"
    );
    assert_eq!(
        query(&url, "redirect_uri"),
        encoded("http://localhost:8000/integrations/callback/crm.example.com")
    );

    let state = query(&url, "state");
    come_back(&app, &started, &person, &format!("code=the-code&state={state}"))
        .await
        .assert_redirect_to(page_of(&organization))
        .assert_session_has("status", "Your system is connected.");
    let kept = stored(&organization, Provider::OwnSystem).await?.unwrap();
    assert_eq!(kept.settings["url"], json!(ABOUT));
    assert_eq!(kept.settings["reaches"], json!("tasks"));

    // Hours later the sign-in is renewed, and a run reads the task it starts from.
    app.travel(2.hours());
    let connection = Connection::for_organization(organization.id, Provider::OwnSystem).await?;
    let ticket = tickets::fetch(&connection, "tasks#42").await?;
    assert_eq!(ticket.title, "Fees are doubled");
    assert_eq!(ticket.body, "What Fees are doubled is about.");
    assert_eq!(ticket.author.as_deref(), Some("Grace"));
    assert_eq!(ticket.url, "https://crm.example.com");
    system.http.assert_sent(|request| {
        request.url().ends_with("/api/v1/tasks/42") && request.has_header("authorization", "Bearer crm-2")
    });
    system
        .http
        .assert_not_sent(|request| String::from_utf8_lossy(request.body()).contains("resource="));
    // It is asked again each day, and still offers the same.
    assert!(connections::check(kept).await?.is_ok());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn whoever_starts_a_run_sees_what_changed_last_first(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (organization, person) = alone().await?;
    active_rules(&organization, org_rules()).await?;
    let project = common::project(&organization, &common::demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let system = System::new();
    connect(&app, &organization, &person).await;
    let open = async || {
        let found = app
            .get(format!(
                "/projects/{}/tickets?provider=own_system&list=tasks",
                project.id
            ))
            .acting_as(&engineer)
            .await;
        found.assert_ok();
        let found = found.json();
        let references: Vec<String> = found["tickets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|task| task["reference"].as_str().unwrap().to_string())
            .collect();
        (found["tickets"][0].clone(), references, found["more"] == true)
    };
    let (first, references, more) = open().await;
    assert_eq!(references, ["tasks#43", "tasks#42"], "without the one that is done");
    assert!(!more);
    assert_eq!(
        first,
        json!({
            "reference": "tasks#43",
            "title": "The list jumps",
            "status": "in progress",
            "priority": "high",
            "assignee": null,
            "taken": true,
            "project": null,
            "due": "2027-02-01",
            "run": null,
        })
    );

    // Many that are done don't hide those that aren't, and a page is not all there is.
    system.change(|answers| {
        answers.tasks = (1..=60).map(|id| task(id, "Done", "completed", 1)).collect();
        answers.tasks.extend((101..=170).map(|id| task(id, "Open", "new", 2)));
        answers.tasks.push(task(171, "Begun", "in_progress", 9));
    });
    let (_, references, more) = open().await;
    assert_eq!(references.len(), 71);
    assert_eq!(references[0], "tasks#171");
    assert!(!more);
    Ok(())
}

/// The list begins with what nobody touched for years. What somebody wrote down this morning
/// must not be missing because of that.
#[laravel::test(app = common::app)]
async fn a_very_long_list_still_shows_what_is_new(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let system = System::new();
    let today = laravel::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
    system.change(|answers| {
        answers.tasks = (1..=600)
            .map(|id| {
                let mut old = task(id, "Old", "new", 1);
                old["updated_at"] = json!("2020-01-01T00:00:00Z");
                old
            })
            .collect();
        let mut new = task(601, "From this morning", "new", 1);
        new["updated_at"] = json!(today);
        answers.tasks.push(new);
    });
    connect(&app, &organization, &person).await;
    let connection = Connection::for_organization(organization.id, Provider::OwnSystem).await?;
    let (tasks, more) = app::integrations::own_system::open(&connection, "tasks").await?;
    assert_eq!(tasks[0].title, "From this morning");
    assert!(more, "and it says that these aren't all");
    let mut references: Vec<&str> = tasks.iter().map(|task| task.reference.as_str()).collect();
    references.sort();
    references.dedup();
    assert_eq!(references.len(), tasks.len(), "each once");
    Ok(())
}

/// Otherwise it could name another service as its own, and be handed what lets a person in there.
#[laravel::test(app = common::app)]
async fn a_description_that_leads_to_another_server_isnt_followed(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let system = System::new();
    let elsewhere = "crm.example.com wants people to sign in on another server, which Tollgate doesn't follow. Use a \
                     key instead.";
    let flow = "/components/securitySchemes/acme/flows/authorizationCode";
    for other in [
        "https://github.com/login/oauth",
        "https://crm.example.com.evil.test/oauth",
        "https://crm.example.com@evil.test/oauth",
        "http://crm.example.com/oauth",
        "https://{tenant}.example.com/oauth",
    ] {
        for place in [
            "/servers/0/url".to_string(),
            format!("{flow}/authorizationUrl"),
            format!("{flow}/tokenUrl"),
        ] {
            system.describes(|about| *about.pointer_mut(&place).unwrap() = json!(other));
            assert_eq!(
                turned_away(&app, &organization, &person).await,
                elsewhere,
                "{place} {other}"
            );
        }
    }
    system
        .http
        .assert_not_sent(|request| request.url().ends_with("/oauth/register"));

    // One that names no server means its own, and an address without one is there too.
    for servers in [
        json!([{ "url": "/api/v1/" }]),
        json!([{ "url": "https://eu.example.com" }, { "url": "/api/v1" }]),
    ] {
        system.describes(|about| about["servers"] = servers);
        let started = press(&app, &organization, &person, asked_for()).await;
        assert!(there(&started).starts_with("https://crm.example.com/oauth/authorize?"));
    }

    // A connected one that moves away isn't followed either.
    system.describes(|_| {});
    connect(&app, &organization, &person).await;
    system.describes(|about| about["servers"][0]["url"] = json!("https://evil.test/api"));
    let kept = stored(&organization, Provider::OwnSystem).await?.unwrap();
    assert!(connections::check(kept).await?.err().unwrap().refused);
    system
        .http
        .assert_not_sent(|request| request.url().contains("evil.test"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn what_an_api_lacks_is_said_before_anyone_is_sent_there(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let system = System::new();
    let no_tasks = "crm.example.com answers, but shows Tollgate no tasks. It has to offer a list of them and a way to \
                    read a single one, and both have to say that they only read.";
    for change in [
        (|about: &mut Value| {
            about["paths"].as_object_mut().unwrap().remove("/tasks");
        }) as fn(&mut Value),
        |about| {
            about["paths"].as_object_mut().unwrap().remove("/tasks/{id}");
        },
        // Something Tollgate would have to guess.
        |about| {
            let needs = json!({ "name": "X-Board", "in": "header", "required": true, "schema": { "type": "string" } });
            let given = about["paths"]["/tasks"]["get"]["parameters"].as_array_mut().unwrap();
            given.push(needs);
        },
    ] {
        system.describes(change);
        assert_eq!(turned_away(&app, &organization, &person).await, no_tasks);
    }

    let nothing = "Nothing at that address says how to sign in. Check it with whoever runs the system, or use a key \
                   instead.";
    system.describes(|about| about["components"]["securitySchemes"] = json!({}));
    assert_eq!(turned_away(&app, &organization, &person).await, nothing);
    system
        .http
        .assert_not_sent(|request| request.url().ends_with("/oauth/register"));

    system.describes(|_| {});
    system.change(|answers| answers.registered = (400, json!({ "error": "invalid_redirect_uri" })));
    assert_eq!(
        turned_away(&app, &organization, &person).await,
        "crm.example.com sends people back only to addresses it knows. Ask whoever runs it to allow \
         http://localhost:8000, then connect it again. Or use a key instead."
    );
    Ok(())
}

/// The permission each request takes is written down in one of two ways.
#[laravel::test(app = common::app)]
async fn only_the_permissions_to_read_tasks_are_asked_for(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let system = System::new();
    let asks_for = async || {
        let started = press(&app, &organization, &person, asked_for()).await;
        query(&there(&started), "scope")
    };
    system.describes(|about| {
        about["paths"]["/tasks"]["get"]["security"] = json!([{ "acme": ["tasks.list"] }]);
        about["paths"]["/tasks/{id}"]["get"]["security"] = json!([{ "acme": ["tasks.list", "tasks.view"] }]);
    });
    assert_eq!(asks_for().await, "tasks.list%20tasks.view");
    // What the sign-in there doesn't know would only be refused.
    system.describes(|about| {
        about["paths"]["/tasks/{id}"]["get"]["x-permission"] = json!("everything");
    });
    assert_eq!(asks_for().await, "tasks.list");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_api_without_names_is_understood_by_its_addresses(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let system = System::new();
    system.describes(|about| {
        for path in about["paths"].as_object_mut().unwrap().values_mut() {
            for operation in path.as_object_mut().unwrap().values_mut() {
                if let Some(operation) = operation.as_object_mut() {
                    operation.remove("operationId");
                }
            }
        }
    });
    connect(&app, &organization, &person).await;
    let connection = Connection::for_organization(organization.id, Provider::OwnSystem).await?;
    assert_eq!(tickets::fetch(&connection, "tasks#42").await?.title, "Fees are doubled");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_api_takes_a_key_too(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let _system = System::new();
    let save = async |key: &str| {
        app.post("/integrations")
            .header("host", HOST)
            .acting_as(&person)
            .json(json!({
                "organization_id": organization.id, "provider": "own_system", "url": ABOUT, "token": key,
            }))
            .await
    };
    save("not-the-key").await.assert_invalid(&["token"]);
    save(KEY)
        .await
        .assert_session_has("status", "Your system is connected.");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn what_an_api_refuses_is_said_without_its_words(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    let system = System::new();
    connect(&app, &organization, &person).await;
    let connection = Connection::for_organization(organization.id, Provider::OwnSystem).await?;
    let refused = async |reference: &str| tickets::fetch(&connection, reference).await.err().unwrap().to_string();

    assert_eq!(
        refused("tasks#99").await,
        "Your system has no tasks#99, or doesn't show it."
    );
    // It would lead to another place than a task.
    for elsewhere in ["tasks#..", "tasks#.", "tasks#../clients/1", "tasks#42?all=1"] {
        assert_eq!(
            refused(elsewhere).await,
            format!("`{elsewhere}` isn't a task in your system. Pick one from the list, or write it like tasks#12.")
        );
    }
    system.change(|answers| answers.instead = Some(task(77, "Somebody else's", "new", 1)));
    assert_eq!(
        refused("tasks#42").await,
        "Tollgate can't read what your system answers. Connect it again on the Integrations page."
    );
    for (status, says) in [
        (
            401,
            "Your system ended Tollgate's sign-in. Connect it again on the Integrations page.",
        ),
        (403, "Your system has no tasks#42, or doesn't show it."),
        (429, "Your system didn't answer. Try again in a moment."),
        (503, "Your system didn't answer. Try again in a moment."),
    ] {
        system.change(|answers| answers.refuses = Some(status));
        let said = refused("tasks#42").await;
        assert_eq!(said, says, "{status}");
        assert!(!said.contains(SECRET));
    }

    // Down for a moment says nothing about what it offers. A sign-in it no longer takes does.
    let check = async || {
        let kept = stored(&organization, Provider::OwnSystem).await?.unwrap();
        connections::check(kept).await
    };
    assert!(!check().await?.err().unwrap().refused);
    // It has the lists, so what it needs is somebody there and not another API.
    system.change(|answers| answers.refuses = Some(403));
    let kept_back = check().await?.err().unwrap();
    assert!(kept_back.refused);
    assert_eq!(
        kept_back.says,
        "Your system keeps its tasks from Tollgate. Its API may be switched off there, or whoever allowed Tollgate \
         may not see the tasks."
    );
    system.change(|answers| answers.refuses = None);
    system.change(|answers| answers.about = (503, json!({})));
    assert!(!check().await?.err().unwrap().refused);
    system.describes(|_| {});
    system.change(|answers| answers.refuses = Some(401));
    assert!(check().await?.err().unwrap().refused);
    system.change(|answers| answers.refuses = None);
    assert!(check().await?.is_ok());
    Ok(())
}
