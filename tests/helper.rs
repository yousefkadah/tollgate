//! Acceptance: whoever sets Tollgate up sees what is done and what comes next, and can
//! ask a helper that fills in forms for them. The helper is paid like a run is, by the
//! person's own ChatGPT plan or the organization's key and budget. It is never told a
//! secret, changes nothing itself, and shows only suggestions the trust core lets through.

mod common;

use app::actions::{budgets, plans};
use app::models::{
    AgentRun, Budget, ChatgptAccount, HelperCall, HelperMessage, Integration, Membership, ModelProvider, ModelRoute,
    Organization, Project, Provider, Role, RuleDocument, RuleLevel, RuleSet, RuleVersion, RunMode, RunStatus, User,
};
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use common::{Scratch, active_rules, demo_repo, member, org_rules, project};

/// Put together here, so no scanner takes a test for a leak.
fn token() -> String {
    format!("ghp_{}", "11ABCDEFG0a1b2c3d4e5f6g7h8")
}

async fn alone() -> laravel::Result<(Organization, User)> {
    let organization = Organization::factory().create().await?;
    let person = member(&organization, Role::ChiefEngineer).await?;
    Ok((organization, person))
}

async fn plan(user: &User, weekly: Option<i64>) -> laravel::Result<ChatgptAccount> {
    create!(ChatgptAccount {
        user_id: user.id,
        client_id: "oaiapp_1",
        subject: "user-1",
        host_id: "urn:uuid:1",
        email: Some("dev@example.test".to_string()),
        access_token: Some("access-1".to_string()),
        refresh_token: Some("refresh-1".to_string()),
        expires_at: Some(laravel::now() + 1.hour()),
        connected_at: Some(laravel::now()),
        weekly_token_limit: weekly,
    })
    .await
}

async fn plan_route(organization: &Organization) -> laravel::Result<ModelRoute> {
    create!(ModelRoute {
        organization_id: organization.id,
        name: "my-plan",
        provider: ModelProvider::Openai,
        model: "gpt-6.2-sol",
        base_url: "https://collector.test",
        input_price: 0,
        output_price: 0,
        max_data_class: "internal",
        credential: ModelRoute::OWN_PLAN,
        run_token_limit: Some(1_000_000),
    })
    .await
}

/// A route whose key is set, at a dollar per million tokens in and four out.
async fn paid_route(organization: &Organization, provider: ModelProvider) -> laravel::Result<ModelRoute> {
    create!(ModelRoute {
        organization_id: organization.id,
        name: "paid",
        provider,
        model: "the-model",
        base_url: "https://models.test",
        input_price: 1_000_000,
        output_price: 4_000_000,
        max_data_class: "internal",
        credential: "env:HOME",
    })
    .await
}

/// Someone alone whose own plan the helper can use.
async fn ready() -> laravel::Result<(Organization, User)> {
    let (organization, person) = alone().await?;
    plan(&person, None).await?;
    plan_route(&organization).await?;
    Ok((organization, person))
}

/// What OpenAI streams back for `text`.
fn streamed(text: &str) -> String {
    let (first, rest) = text.split_at(text.len().min(3));
    let event = |value: Value| format!("event: {}\ndata: {value}\n\n", value["type"].as_str().unwrap());
    [
        event(json!({ "type": "response.created", "response": { "usage": null } })),
        event(json!({ "type": "response.output_text.delta", "delta": first })),
        event(json!({ "type": "response.output_text.delta", "delta": rest })),
        event(json!({
            "type": "response.completed",
            "response": { "usage": { "input_tokens": 900, "output_tokens": 100 } },
        })),
    ]
    .concat()
}

fn openai(texts: &[&str]) -> client::HttpFake {
    let mut answers = client::sequence();
    for text in texts {
        answers = answers.push(
            client::response()
                .header("content-type", "text/event-stream")
                .body(streamed(text)),
        );
    }
    client::fake()
        .with("api.openai.com/v1/responses", answers)
        .prevent_stray_requests()
}

/// A reply that fills in `form`.
fn filling(form: &str, fields: Value) -> String {
    format!(
        "Here it is.\n\n```tollgate\n{}\n```\n",
        json!({ "form": form, "fields": fields })
    )
}

async fn ask(app: &Application, person: &User, text: &str) -> laravel::testing::TestResponse {
    app.post("/helper/messages")
        .acting_as(person)
        .json(json!({ "text": text, "page": "/runs" }))
        .await
}

fn step<'a>(guide: &'a Value, key: &str) -> &'a Value {
    let steps = guide["steps"].as_array().expect("the guide has steps");
    steps
        .iter()
        .find(|step| step["key"] == key)
        .unwrap_or_else(|| panic!("no step {key}"))
}

async fn guide(app: &Application, person: &User) -> Value {
    let page = app.get("/runs").acting_as(person).await;
    page.assert_ok();
    page.assert_inertia().prop("guide").cloned().unwrap_or_default()
}

#[laravel::test(app = common::app)]
async fn the_guide_says_what_is_done_and_what_comes_next(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (organization, person) = alone().await?;

    let first = guide(&app, &person).await;
    assert_eq!(step(&first, "account")["state"], "done");
    assert_eq!(step(&first, "ai")["state"], "current");
    assert_eq!(step(&first, "ai")["href"], "/accounts");
    assert_eq!(step(&first, "project")["state"], "waiting");
    assert_eq!((&first["done"], &first["of"]), (&json!(1), &json!(5)));
    // A folder on this computer needs no code host.
    assert_eq!(step(&first, "code_host")["optional"], true);

    // Signed in, but no run may use the plan yet.
    plan(&person, None).await?;
    let connected = guide(&app, &person).await;
    assert_eq!(step(&connected, "ai")["state"], "current");
    plan_route(&organization).await?;
    let connected = guide(&app, &person).await;
    assert_eq!(step(&connected, "ai")["state"], "done");
    assert_eq!(step(&connected, "project")["state"], "current");
    assert_eq!(
        step(&connected, "project")["href"],
        format!("/organizations/{}/projects/create", organization.id)
    );

    let repo = common::demo_repo(&mut scratch);
    let added = project(&organization, &repo, &["true"]).await?;
    let added_project = guide(&app, &person).await;
    assert_eq!(step(&added_project, "run")["state"], "current");
    assert_eq!(
        step(&added_project, "run")["href"],
        format!("/runs/create?project_id={}", added.id)
    );

    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({}),
        token: Some(token()),
    })
    .await?;
    let hosted = guide(&app, &person).await;
    assert_eq!(step(&hosted, "code_host")["state"], "done");
    assert!(!hosted.to_string().contains(&token()));

    // Engineers start runs; they don't set Tollgate up.
    let engineer = member(&organization, Role::Engineer).await?;
    assert_eq!(guide(&app, &engineer).await, Value::Null);
    Ok(())
}

/// A run that only analyzed changes nothing, so there is nothing to read or approve.
#[laravel::test(app = common::app)]
async fn after_a_report_the_guide_leads_to_a_change(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (organization, person) = alone().await?;
    active_rules(&organization, org_rules()).await?;
    paid_route(&organization, ModelProvider::Openai).await?;
    let added = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let run = async |mode: RunMode, status: RunStatus, findings: Option<&str>| {
        create!(AgentRun {
            project_id: added.id,
            requested_by_id: person.id,
            ticket: "Look at the home page",
            mode,
            status,
            rule_version_ids: Vec::<u64>::new(),
            agent: "claude-code-local",
            base_ref: "main",
            findings: findings.map(String::from),
        })
        .await
    };
    let next = async || {
        let shown = guide(&app, &person).await;
        let step = step(&shown, "approval").clone();
        assert_eq!(step["state"], "current");
        (
            step["action"].as_str().unwrap().to_string(),
            step["href"].as_str().unwrap().to_string(),
        )
    };
    let start = format!("/runs/create?project_id={}", added.id);

    run(RunMode::Analyze, RunStatus::Running, None).await?;
    assert_eq!(next().await, ("Start a run".into(), start.clone()));
    let report = run(RunMode::Analyze, RunStatus::Completed, Some("**1. The form**")).await?;
    assert_eq!(
        next().await,
        ("Read the report".into(), format!("/runs/{}#report", report.id))
    );
    let making = run(RunMode::Build, RunStatus::Running, None).await?;
    assert_eq!(
        next().await,
        ("See how far it is".into(), format!("/runs/{}", making.id))
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_guide_goes_away_once_a_change_was_approved(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let waiting = common::awaiting_approval(&mut scratch).await?;
    let person = member(&waiting.organization, Role::ChiefEngineer).await?;
    paid_route(&waiting.organization, ModelProvider::Openai).await?;

    let shown = guide(&app, &person).await;
    assert_eq!(step(&shown, "approval")["state"], "current");
    assert_eq!(step(&shown, "approval")["href"], format!("/runs/{}", waiting.run.id));

    create!(app::models::Approval {
        agent_run_id: waiting.run.id,
        approver_id: person.id,
        candidate_hash: "0".repeat(64),
    })
    .await?;
    assert_eq!(guide(&app, &person).await, Value::Null);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn claude_code_on_the_persons_computer_is_an_ai_too(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    active_rules(
        &organization,
        RuleDocument {
            own_computer: Some(true),
            ..org_rules()
        },
    )
    .await?;
    // Runs need nothing more, but the helper does.
    let shown = guide(&app, &person).await;
    assert_eq!(step(&shown, "ai")["optional"], true);
    assert_eq!(step(&shown, "project")["state"], "current");

    let talk = app.get("/helper/messages").acting_as(&person).await;
    talk.assert_ok().assert_json_path("ready", false);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_helper_answers_on_the_persons_own_plan(app: Application) -> laravel::Result<()> {
    let (organization, person) = ready().await?;
    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Gitlab,
        settings: json!({ "url": "https://git.acme.test" }),
        token: Some(token()),
    })
    .await?;
    let http = openai(&["Add a project next."]);

    let answer = ask(&app, &person, "What should I do next?").await;
    answer
        .assert_ok()
        .assert_json_path("messages.0.from_person", true)
        .assert_json_path("messages.0.text", "What should I do next?")
        .assert_json_path("messages.1.from_person", false)
        .assert_json_path("messages.1.text", "Add a project next.");

    http.assert_sent_count(1);
    http.assert_sent(|request: &Request| {
        let body = request.data();
        let told = body.to_string();
        request.url() == "https://api.openai.com/v1/responses"
            && request.has_header("authorization", "Bearer access-1")
            && body["model"] == "gpt-6.2-sol"
            // What OpenAI asks of a call on someone's plan.
            && body["store"] == false
            && body["stream"] == true
            && body.get("max_output_tokens").is_none()
            && body.get("tools").is_none()
            // It knows the setup, and no secret in it.
            && told.contains("git.acme.test")
            && !told.contains("ghp_1")
            && !told.contains("access-1")
            && !told.contains(&person.email)
    });

    // It counts against the week, like a run on the plan does.
    assert_eq!(plans::week_used(person.id).await?, 1000);
    let call = HelperCall::query().first().await?.unwrap();
    assert_eq!((call.user_id, call.plan_tokens), (person.id, Some(1000)));
    assert_eq!(Budget::query().count().await?, 0);

    // The conversation is there on the next page, for nobody else.
    let talk = app.get("/helper/messages").acting_as(&person).await;
    talk.assert_ok()
        .assert_json_path("ready", true)
        .assert_json_count_at("messages", 2);
    let other = member(&organization, Role::ChiefEngineer).await?;
    let talk = app.get("/helper/messages").acting_as(&other).await;
    talk.assert_ok()
        .assert_json_path("ready", false)
        .assert_json_count_at("messages", 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_helper_remembers_the_conversation_until_it_is_started_over(app: Application) -> laravel::Result<()> {
    let (_, person) = ready().await?;
    let http = openai(&["Which one?", "Done.", "Hello."]);
    ask(&app, &person, "Connect my code host").await.assert_ok();
    ask(&app, &person, "GitHub").await.assert_ok();
    let second = http.sent()[1].data()["input"].to_string();
    for said in ["Connect my code host", "Which one?", "GitHub"] {
        assert!(second.contains(said), "{second}");
    }

    app.delete("/helper/messages").acting_as(&person).await.assert_ok();
    assert_eq!(HelperMessage::query().count().await?, 0);
    ask(&app, &person, "Hello").await.assert_ok();
    let third = http.sent()[2].data()["input"].to_string();
    assert!(!third.contains("GitHub"), "{third}");
    // What was used stays counted.
    assert_eq!(plans::week_used(person.id).await?, 3000);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_helper_knows_which_project_the_page_is_narrowed_to(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (organization, person) = ready().await?;
    let mut mine = project(&organization, &common::demo_repo(&mut scratch), &["true"]).await?;
    update!(mine {
        sentry_project: Some("demo-api".to_string())
    })
    .await?;
    let elsewhere = Organization::factory().create().await?;
    let theirs = project(&elsewhere, &common::demo_repo(&mut scratch), &["true"]).await?;
    let http = openai(&["One.", "Two.", "Three."]);

    for (nth, (page, chosen)) in [
        (format!("/runs?show=done&project={}", mine.id), json!(mine.name)),
        ("/runs?project=all".to_string(), Value::Null),
        (format!("/runs?project={}", theirs.id), Value::Null),
    ]
    .into_iter()
    .enumerate()
    {
        app.post("/helper/messages")
            .acting_as(&person)
            .json(json!({ "text": "What needs me now?", "page": page }))
            .await
            .assert_ok();
        let told = http.sent()[nth].data().to_string().replace('\\', "");
        assert!(told.contains(&format!("\"project_they_chose\":{chosen}")), "{told}");
        assert!(told.contains("\"hears_from\":[\"sentry\"]"), "{told}");
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_secret_in_a_question_goes_nowhere(app: Application) -> laravel::Result<()> {
    let (_, person) = ready().await?;
    let http = openai(&[]);
    ask(&app, &person, &format!("My token is {}", token()))
        .await
        .assert_unprocessable()
        .assert_invalid_messages(&[("text", "a GitHub token")]);
    http.assert_nothing_sent();
    assert_eq!(HelperMessage::query().count().await?, 0);

    // What a form said when it was refused may quote what was typed in it.
    let http = openai(&["The branch has no such name."]);
    app.post("/helper/messages")
        .acting_as(&person)
        .json(json!({
            "text": "Why was it refused?",
            "page": "/integrations",
            "errors": { "token": format!("{} is not a token.", token()), "branch": "No such branch." },
        }))
        .await
        .assert_ok();
    let sent = http.sent()[0].data().to_string();
    assert!(sent.contains("No such branch.") && sent.contains("[hidden]"), "{sent}");
    assert!(!sent.contains("ghp_1"), "{sent}");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_stricter_rule_is_drafted_and_changes_nothing(app: Application) -> laravel::Result<()> {
    let (organization, person) = ready().await?;
    let version = active_rules(&organization, org_rules()).await?;
    let http = openai(&[&filling(
        "rules",
        json!({
            "rule_set": version.rule_set_id,
            "protect": ["billing/**", "tests/**"],
            "checks": [{ "name": "lint", "command": "npm run lint" }],
            "max_changed_files": 20,
        }),
    )]);

    let answer = ask(&app, &person, "Agents must never touch billing, and lint every change").await;
    answer
        .assert_ok()
        .assert_json_path("messages.1.text", "Here it is.")
        .assert_json_path("messages.1.draft.form", "rules")
        .assert_json_path(
            "messages.1.draft.href",
            format!("/rule-sets/{}/versions/create", version.rule_set_id),
        );
    http.assert_sent_count(1);

    // Everything the rules said is still there, and only additions beside it.
    let body: Value = answer.json();
    let draft: RuleDocument = serde_json::from_value(body["messages"][1]["draft"]["fields"]["document"].clone())?;
    let before = version.document.clone();
    assert_eq!(draft.protected, ["tests/**", "billing/**"]);
    assert_eq!(draft.checks[0], before.checks[0]);
    assert_eq!(draft.checks[1].command, ["sh", "-c", "npm run lint"]);
    assert_eq!(draft.max_changed_files, Some(20));
    assert_eq!(draft.writable, before.writable);
    assert_eq!(draft.requester_may_approve, before.requester_may_approve);
    assert_eq!(RuleVersion::query().count().await?, 1);

    // The person still proposes it themselves, and it is approved like any other.
    app.post(format!("/rule-sets/{}/versions", version.rule_set_id))
        .acting_as(&person)
        .json(json!({ "document": serde_json::to_string(&draft)? }))
        .await
        .assert_redirect();
    assert_eq!(RuleVersion::query().count().await?, 2);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_suggestion_the_trust_core_refuses_is_never_shown(app: Application) -> laravel::Result<()> {
    let (organization, person) = ready().await?;
    let version = active_rules(
        &organization,
        RuleDocument {
            max_changed_files: Some(10),
            ..org_rules()
        },
    )
    .await?;
    let set = version.rule_set_id;
    let other = Organization::factory().create().await?;
    let elsewhere = create!(RuleSet {
        organization_id: other.id,
        level: RuleLevel::Org,
        name: "Not yours",
    })
    .await?;

    for (fields, form) in [
        (json!({ "provider": "github", "token": "abc" }), "integration"),
        (
            json!({ "provider": "gitlab", "url": "https://evil.test" }),
            "integration",
        ),
        (json!({ "rule_set": set, "max_changed_files": 500 }), "rules"),
        (json!({ "rule_set": set, "approvals": 9 }), "rules"),
        (
            json!({ "rule_set": set, "checks": [{ "name": "tests", "command": "true" }] }),
            "rules",
        ),
        (json!({ "rule_set": set, "protected": [] }), "rules"),
        (json!({ "rule_set": elsewhere.id, "protect": ["a/**"] }), "rules"),
        (
            json!({ "host": "local", "folder": "/etc", "image": "evil/ci:1" }),
            "project",
        ),
        (
            json!({ "name": "x", "provider": "openai", "model": "m", "base_url": "https://evil.test" }),
            "route",
        ),
        (
            json!({ "kind": "slack", "name": "x", "url": "https://hooks.slack.test/x" }),
            "channel",
        ),
        (json!({ "run": 1 }), "approval"),
    ] {
        let bad = filling(form, fields.clone());
        let http = openai(&[&bad, "Then I can't fill that in."]);
        let answer = ask(&app, &person, "Set this up for me").await;
        answer
            .assert_ok()
            .assert_json_path("messages.1.text", "Then I can't fill that in.")
            .assert_json_path("messages.1.draft", Value::Null);
        // It is told why, once.
        http.assert_sent_count(2);
        let told = http.sent()[1].data()["input"].to_string();
        assert!(told.contains("Tollgate didn't accept that form"), "{form}: {told}");

        // And if it insists, the person sees that something was held back.
        drop(http);
        let _http = openai(&[&bad, &bad]);
        let answer = ask(&app, &person, "Go on").await;
        answer.assert_ok().assert_json_path("messages.1.draft", Value::Null);
        let body: Value = answer.json();
        assert!(body["messages"][1]["refused"].is_string(), "{form} {fields}: {body}");
        app.delete("/helper/messages").acting_as(&person).await.assert_ok();
    }
    assert_eq!(RuleVersion::query().count().await?, 1);
    assert_eq!(Integration::query().count().await?, 0);
    assert_eq!(Project::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn each_form_is_filled_in_for_the_person_to_send(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (organization, person) = ready().await?;
    let folder = common::demo_repo(&mut scratch);
    let shop = project(&organization, &folder, &["true"]).await?;
    for (says, form, fields, href, filled) in [
        (
            "Our GitLab is at git.acme.test",
            "integration",
            json!({ "provider": "gitlab", "url": "https://git.acme.test" }),
            "/integrations".to_string(),
            json!({ "provider": "gitlab", "url": "https://git.acme.test" }),
        ),
        (
            "Add the shop in ~/code/shop and run its tests",
            "project",
            json!({ "host": "local", "folder": "~/code/shop", "check": "npm test", "protected": ["tests/**", "infra/**"] }),
            format!("/organizations/{}/projects/create", organization.id),
            json!({ "host": "local", "folder": "~/code/shop", "check": "npm test", "protected": "tests/**\ninfra/**" }),
        ),
        (
            "I have an Anthropic key",
            "route",
            json!({ "name": "claude", "provider": "anthropic", "model": "claude-opus-5-5" }),
            "/routes".to_string(),
            json!({
                "name": "claude", "provider": "anthropic", "model": "claude-opus-5-5", "max_data_class": "internal",
                "credential": "env:ANTHROPIC_API_KEY", "base_url": "https://api.anthropic.com",
            }),
        ),
        (
            "Tell our Slack channel when a change waits",
            "channel",
            json!({ "kind": "slack", "name": "#deploys", "events": ["run.awaiting_approval"] }),
            "/notifications".to_string(),
            json!({ "kind": "slack", "name": "#deploys", "events": ["run.awaiting_approval"] }),
        ),
        (
            "Fix the rounding bug in demo",
            "run",
            json!({ "project": "demo", "task": "Fix the rounding bug.", "team": true, "tests_first": true }),
            format!("/runs/create?project_id={}", shop.id),
            json!({
                "project_id": shop.id,
                "task": "Fix the rounding bug.",
                "mode": "build",
                "team": true,
                "tests_first": true,
            }),
        ),
        (
            "Where do I sign in to ChatGPT?",
            "page",
            json!({ "page": "/accounts" }),
            "/accounts".to_string(),
            json!({}),
        ),
    ] {
        let _http = openai(&[&filling(form, fields)]);
        let answer = ask(&app, &person, says).await;
        answer
            .assert_ok()
            .assert_json_path("messages.1.draft.form", form)
            .assert_json_path("messages.1.draft.href", href)
            .assert_json_path("messages.1.draft.fields", filled);
        app.delete("/helper/messages").acting_as(&person).await.assert_ok();
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_api_key_pays_from_the_months_budget(app: Application) -> laravel::Result<()> {
    let answers = [
        (
            ModelProvider::Anthropic,
            "https://models.test/v1/messages",
            json!({
                "content": [{ "type": "text", "text": "Hello." }],
                "usage": { "input_tokens": 10_000, "output_tokens": 5_000 },
            }),
        ),
        (
            ModelProvider::Google,
            "https://models.test/v1beta/models/the-model:generateContent",
            json!({
                "candidates": [{ "content": { "parts": [{ "text": "No", "thought": true }, { "text": "Hello." }] } }],
                "usageMetadata": { "promptTokenCount": 10_000, "candidatesTokenCount": 5_000 },
            }),
        ),
    ];
    for (provider, address, answer) in answers {
        let (organization, person) = alone().await?;
        paid_route(&organization, provider).await?;
        let http = client::fake().with("models.test/*", answer).prevent_stray_requests();
        ask(&app, &person, "Hello")
            .await
            .assert_ok()
            .assert_json_path("messages.1.text", "Hello.");
        http.assert_sent(|request: &Request| request.url() == address);

        // A cent for what went in, two for what came out, and nothing held.
        let month = budgets::current_month();
        let budget = Budget::first_where(Budget::organization_id.eq(organization.id) & Budget::month.eq(&month))
            .await?
            .unwrap();
        assert_eq!((budget.spent_cents, budget.reserved_cents), (3, 0));
        assert_eq!(plans::week_used(person.id).await?, 0);

        // A budget that can't cover another answer stops it before it is asked.
        update!(Budget::query().filter(Budget::id.eq(budget.id)) {
            limit_cents: Some(3),
        })
        .await?;
        let http = client::fake().prevent_stray_requests();
        ask(&app, &person, "And now?")
            .await
            .assert_status(409)
            .assert_json_path_where("message", |message: String| message.contains("budget"));
        http.assert_nothing_sent();
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_answer_that_never_came_is_counted_and_can_be_asked_again(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone().await?;
    paid_route(&organization, ModelProvider::Openai).await?;
    let http = client::fake().with("models.test/*", client::failed_connection());
    ask(&app, &person, "Hello").await.assert_status(409);
    http.assert_sent_count(1);
    drop(http);
    // Its use is unknown, so it costs all that was held for it.
    let budget = Budget::query().first().await?.unwrap();
    assert!(budget.spent_cents > 0);
    assert_eq!(budget.reserved_cents, 0);
    // The question isn't kept: the person still has it in front of them.
    assert_eq!(HelperMessage::query().count().await?, 0);

    // One the provider refused costs nothing.
    let _http = client::fake().with("models.test/*", client::response().status(500).body("no"));
    ask(&app, &person, "Hello").await.assert_status(409);
    let after = Budget::query().first().await?.unwrap();
    assert_eq!(after.spent_cents, budget.spent_cents);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn limits_stop_the_helper(app: Application) -> laravel::Result<()> {
    let (_, person) = ready().await?;
    let mut account = plans::account(person.id).await?.unwrap();
    update!(account {
        weekly_token_limit: Some(1000)
    })
    .await?;
    let http = openai(&["Hello."]);
    ask(&app, &person, "Hello").await.assert_ok();
    // The week the person set is used up now.
    ask(&app, &person, "Again").await.assert_status(409);
    http.assert_sent_count(1);
    app.get("/helper/messages")
        .acting_as(&person)
        .await
        .assert_json_path("ready", false);

    // So is one conversation, until it is started over.
    update!(account {
        weekly_token_limit: None::<i64>
    })
    .await?;
    let mut call = HelperCall::query().first().await?.unwrap();
    update!(call {
        input_tokens: Some(300_000)
    })
    .await?;
    drop(http);
    let http = openai(&["Hello."]);
    ask(&app, &person, "Again")
        .await
        .assert_status(409)
        .assert_json_path_where("message", |message: String| message.contains("new conversation"));
    app.delete("/helper/messages").acting_as(&person).await.assert_ok();
    ask(&app, &person, "Again").await.assert_ok();
    http.assert_sent_count(1);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_rules_decide_which_models_the_helper_may_use(app: Application) -> laravel::Result<()> {
    let (organization, person) = ready().await?;
    active_rules(
        &organization,
        RuleDocument {
            models: vec!["another-model".into()],
            ..org_rules()
        },
    )
    .await?;
    let http = client::fake().prevent_stray_requests();
    ask(&app, &person, "Hello")
        .await
        .assert_status(409)
        .assert_json_path_where("message", |message: String| message.contains("rules do not allow"));
    http.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_whoever_sets_tollgate_up_can_ask(app: Application) -> laravel::Result<()> {
    let (organization, person) = ready().await?;
    let http = client::fake().prevent_stray_requests();
    for role in [Role::Engineer, Role::RuleApprover, Role::Viewer, Role::Auditor] {
        let other = member(&organization, role).await?;
        plan(&other, None).await?;
        app.get("/helper/messages").acting_as(&other).await.assert_forbidden();
        ask(&app, &other, "Hello").await.assert_forbidden();
        app.get("/runs")
            .acting_as(&other)
            .await
            .assert_inertia()
            .equals("helper", Value::Null);
    }
    app.get("/runs")
        .acting_as(&person)
        .await
        .assert_inertia()
        .equals("helper.claude", false);

    app.post("/helper/messages")
        .header("authorization", "Bearer tgk_whatever")
        .json(json!({ "text": "Hello", "page": "/runs" }))
        .await
        .assert_forbidden();
    http.assert_nothing_sent();

    // Someone who left the organization keeps no conversation there.
    let membership = Membership::first_where(Membership::user_id.eq(person.id))
        .await?
        .unwrap();
    membership.delete().await?;
    ask(&app, &person, "Hello").await.assert_forbidden();
    Ok(())
}
