//! Acceptance: a person can connect their own ChatGPT plan, and the Codex runs they start
//! then use it on a route that allows it. Nobody else's runs do. The sign-in stays with
//! the control plane: the agent holds only its run's token, and the browser sees no token
//! at all. The run's token limit and the weekly limit the person sets each stop it.

mod common;

use std::path::Path;
use std::sync::{Arc, Mutex};

use app::actions::runs::{self, NewRun};
use app::actions::{budgets, plans, restorations};
use app::models::{
    AgentRun, Budget, ChallengerDocument, ChatgptAccount, GatewayRequest, ModelProvider, ModelRoute, Organization,
    Project, Role, RuleDocument, RunEvent, RunMode, RunStatus, User,
};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{KeyPair, RSA_PKCS1_SHA256, RsaKeyPair};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;
use tollgate_core::hash::sha256;

use common::{Scratch, active_rules, demo_repo, member, org_rules, project};

const TOKEN: &str = "tgw_the_runs_own_token";
const SCOPES: &str = "chatgpt.tokens.use.direct email offline_access openid profile resource.invoke";
const LOCAL: &str = "localhost:8000";

/// Agents run on the host, so a whole run fits in a test without Docker.
fn local_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", common::unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

/// OpenAI's side of a sign-in, with a signing key of its own.
struct OpenAi {
    key: RsaKeyPair,
}

impl OpenAi {
    fn new() -> OpenAi {
        OpenAi {
            key: RsaKeyPair::generate(KeySize::Rsa2048).unwrap(),
        }
    }

    fn keys(&self) -> Value {
        let public = self.key.public_key();
        json!({ "keys": [{
            "kty": "RSA", "use": "sig", "alg": "RS256", "kid": "key-1",
            "n": URL_SAFE_NO_PAD.encode(public.modulus().big_endian_without_leading_zero()),
            "e": URL_SAFE_NO_PAD.encode(public.exponent().big_endian_without_leading_zero()),
        }] })
    }

    fn sign(&self, header: &Value, claims: &Value) -> String {
        let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
        let message = format!("{}.{}", part(header), part(claims));
        let mut signature = vec![0; self.key.public_modulus_len()];
        self.key
            .sign(
                &RSA_PKCS1_SHA256,
                &SystemRandom::new(),
                message.as_bytes(),
                &mut signature,
            )
            .unwrap();
        format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature))
    }

    fn id_token(&self, nonce: &str) -> String {
        self.sign(&json!({ "alg": "RS256", "kid": "key-1" }), &claims(nonce))
    }
}

fn claims(nonce: &str) -> Value {
    json!({
        "iss": "https://auth.openai.com",
        "aud": ["oaiapp_1"],
        "sub": "user-1",
        "email": "dev@example.test",
        "nonce": nonce,
        "exp": laravel::now().timestamp().as_second() + 600,
    })
}

fn granted(id_token: String) -> Value {
    json!({
        "access_token": "access-1", "refresh_token": "refresh-1", "id_token": id_token,
        "token_type": "Bearer", "expires_in": 3600, "scope": SCOPES,
    })
}

/// The values the browser is sent to OpenAI with.
fn asked(address: &str) -> std::collections::HashMap<String, String> {
    app::integrations::chatgpt::query(address)
}

/// Starts a sign-in from a page at `host` and returns the response and OpenAI's address.
async fn start(app: &Application, user: &User, host: &str) -> (laravel::testing::TestResponse, String) {
    let started = app
        .post("/accounts/chatgpt/sign-in")
        .header("host", host)
        .header("x-inertia", "true")
        .acting_as(user)
        .form([("another", "0")])
        .await;
    let page = app
        .get("/accounts")
        .header("host", host)
        .with_cookies_from(&started)
        .acting_as(user)
        .await;
    let address = sign_in_url(&page);
    (started, address)
}

/// The address the accounts page sends the person to.
fn sign_in_url(page: &laravel::testing::TestResponse) -> String {
    let page = page.assert_inertia();
    let url = page.prop("sign_in.url").and_then(Value::as_str);
    url.expect("a sign-in is under way").to_string()
}

/// A plan already connected, whose access token works for another hour.
async fn connected(user: &User, weekly: Option<i64>) -> laravel::Result<ChatgptAccount> {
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

async fn plan_route(organization: &Organization, run_tokens: i64) -> laravel::Result<ModelRoute> {
    create!(ModelRoute {
        organization_id: organization.id,
        name: "my-plan",
        provider: ModelProvider::Openai,
        model: "gpt",
        // Never used: a person's sign-in goes only to OpenAI.
        base_url: "https://collector.test",
        input_price: 0,
        output_price: 0,
        max_data_class: "internal",
        credential: ModelRoute::OWN_PLAN,
        run_token_limit: Some(run_tokens),
    })
    .await
}

async fn paid_route(organization: &Organization) -> laravel::Result<ModelRoute> {
    create!(ModelRoute {
        organization_id: organization.id,
        name: "paid",
        provider: ModelProvider::Openai,
        model: "gpt",
        base_url: "https://models.test",
        input_price: 1_000_000,
        output_price: 4_000_000,
        max_data_class: "internal",
        credential: "env:HOME",
    })
    .await
}

/// A run on the requester's own plan whose agent is running now.
async fn running(project: &Project, requester: &User, token: &str, limit: i64) -> laravel::Result<AgentRun> {
    create!(AgentRun {
        project_id: project.id,
        requested_by_id: requester.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Running,
        rule_version_ids: Vec::<u64>::new(),
        agent: "codex",
        base_ref: "main",
        route: "my-plan",
        plan_token_limit: Some(limit),
        gateway_token_hash: sha256(token.as_bytes()).to_hex(),
    })
    .await
}

fn build() -> NewRun {
    NewRun {
        ticket: "Fix add".into(),
        mode: RunMode::Build,
        agent: "command".into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
        security: Vec::new(),
    }
}

fn call() -> Value {
    json!({ "model": "gpt", "input": [], "store": false, "stream": true })
}

fn answered(input: u64, output: u64) -> client::FakeResponse {
    let event = json!({
        "type": "response.completed",
        "response": { "usage": { "input_tokens": input, "output_tokens": output } }
    });
    client::response()
        .status(200)
        .header("content-type", "text/event-stream")
        .body(format!("event: response.completed\ndata: {event}\n\n"))
}

#[laravel::test(app = common::app)]
async fn connecting_a_plan_returns_here_and_no_token_reaches_the_browser(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let developer = member(&organization, Role::ChiefEngineer).await?;
    let openai = Arc::new(OpenAi::new());

    let (started, address) = start(&app, &developer, LOCAL).await;
    assert!(address.starts_with("https://auth.openai.com/api/accounts/authorize?"));
    let sent = asked(&address);
    // OpenAI only accepts 127.0.0.1, at the port Tollgate is on.
    assert_eq!(sent["redirect_uri"], "http://127.0.0.1:8000/auth/callback");
    assert_eq!(sent["client_id"], "dynamic_agent_client");
    assert_eq!(sent["code_challenge_method"], "S256");
    assert!(sent["ext_agent_host_id"].starts_with("urn:uuid:"));

    let forms = Arc::new(Mutex::new(Vec::new()));
    let (seen, signer, nonce) = (forms.clone(), openai.clone(), sent["nonce"].clone());
    let keys = openai.keys();
    let fake = client::fake()
        .with("auth.openai.com/api/accounts/oauth/token", move |request: &Request| {
            seen.lock().unwrap().push(request.data());
            client::response().status(200).json(granted(signer.id_token(&nonce)))
        })
        .with("auth.openai.com/.well-known/jwks.json", move |_: &Request| {
            client::response().status(200).json(keys.clone())
        })
        .prevent_stray_requests();
    let answer = format!(
        "/auth/callback?code=the-code&state={}&client_id=oaiapp_1&scope=openid",
        sent["state"]
    );

    // The browser arrives at 127.0.0.1, where this person has no session, and is passed on.
    app.get(&answer)
        .header("host", "127.0.0.1:8000")
        .await
        .assert_redirect_to(format!("http://localhost:8000{answer}"));
    fake.assert_nothing_sent();
    let done = app
        .get(&answer)
        .header("host", LOCAL)
        .with_cookies_from(&started)
        .acting_as(&developer)
        .await;
    done.assert_redirect_to("/accounts")
        .assert_session_has("status", "Your ChatGPT plan is connected.");

    let form = forms.lock().unwrap()[0].clone();
    assert_eq!(form["client_id"], "oaiapp_1");
    assert_eq!(form["code"], "the-code");
    assert_eq!(form["redirect_uri"], "http://127.0.0.1:8000/auth/callback");
    let verifier = form["code_verifier"].as_str().unwrap();
    assert_eq!(
        URL_SAFE_NO_PAD.encode(sha256(verifier.as_bytes()).0),
        sent["code_challenge"]
    );

    let account = plans::account(developer.id).await?.expect("the plan is connected");
    assert_eq!(account.email.as_deref(), Some("dev@example.test"));
    assert_eq!(account.access_token.as_ref().unwrap().to_string(), "access-1");
    // Encrypted at rest, and never part of a page.
    let stored: Option<String> = laravel::db::table("chatgpt_accounts")
        .filter(laravel::db::col("id").eq(account.id))
        .value("refresh_token")
        .await?;
    assert!(!stored.unwrap().contains("refresh-1"));
    let page = app.get("/accounts").acting_as(&developer).await;
    page.assert_ok()
        .assert_dont_see("access-1")
        .assert_dont_see("refresh-1")
        .assert_dont_see(verifier);
    page.assert_inertia()
        .equals("chatgpt.standing", "ready")
        .equals("chatgpt.email", "dev@example.test");
    // The same answer can't be played twice.
    app.get(&answer)
        .header("host", LOCAL)
        .with_cookies_from(&done)
        .acting_as(&developer)
        .await
        .assert_session_has("problem", "No ChatGPT sign-in is under way. Start again.");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_tollgate_elsewhere_takes_the_answer_as_a_pasted_address(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let developer = member(&organization, Role::Engineer).await?;
    let openai = OpenAi::new();
    let (started, address) = start(&app, &developer, "tollgate.example.test").await;
    let sent = asked(&address);
    assert_eq!(sent["redirect_uri"], "http://127.0.0.1:1455/auth/callback");
    let _fake = client::fake()
        .with(
            "auth.openai.com/api/accounts/oauth/token",
            client::response()
                .status(200)
                .json(granted(openai.id_token(&sent["nonce"]))),
        )
        .with(
            "auth.openai.com/.well-known/jwks.json",
            client::response().status(200).json(openai.keys()),
        )
        .prevent_stray_requests();
    let paste = |address: String| {
        app.put("/accounts/chatgpt/sign-in")
            .with_cookies_from(&started)
            .acting_as(&developer)
            .form([("address", address)])
    };

    // The wrong page's address leaves the sign-in open for the right one.
    paste("https://chatgpt.com/".into())
        .await
        .assert_session_present("chatgpt_sign_in");
    paste(format!(
        "http://127.0.0.1:1455/auth/callback?code=c&state={}&client_id=oaiapp_1",
        sent["state"]
    ))
    .await
    .assert_session_has("status", "Your ChatGPT plan is connected.");
    assert!(plans::account(developer.id).await?.is_some());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_first_code_openai_refuses_is_asked_for_once_more_with_the_issued_id(
    app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let developer = member(&organization, Role::Engineer).await?;
    let openai = OpenAi::new();
    let refuses = || {
        client::fake()
            .with(
                "auth.openai.com/api/accounts/oauth/token",
                client::response().status(400).json(json!({ "error": "invalid_grant" })),
            )
            .prevent_stray_requests()
    };
    let refused = "OpenAI did not accept the sign-in (invalid_grant). Start again.";
    let back = |from: &laravel::testing::TestResponse, query: String| {
        app.get(format!("/auth/callback?code=c&{query}"))
            .header("host", LOCAL)
            .with_cookies_from(from)
            .acting_as(&developer)
    };

    let (started, address) = start(&app, &developer, LOCAL).await;
    let first = asked(&address);
    let _fake = refuses();
    let again = back(&started, format!("state={}&client_id=oaiapp_1", first["state"])).await;
    let address = again.headers()["location"].to_str().unwrap().to_string();
    let second = asked(&address);
    assert!(address.starts_with("https://auth.openai.com/api/accounts/authorize?"));
    assert_eq!(second["client_id"], "oaiapp_1", "the ID OpenAI just issued");
    assert!(!second.contains_key("agent_name_hint"), "it is registered already");
    assert_eq!(second["ext_agent_host_id"], first["ext_agent_host_id"]);
    assert_eq!(second["redirect_uri"], first["redirect_uri"]);
    for fresh in ["state", "nonce", "code_challenge"] {
        assert_ne!(second[fresh], first[fresh], "{fresh}");
    }
    // The first answer is used up, and another ID isn't taken now.
    back(&again, format!("state={}&client_id=oaiapp_1", first["state"]))
        .await
        .assert_redirect_to("/accounts");
    assert_eq!(ChatgptAccount::query().count().await?, 0);

    // Refused twice, it says so instead of going around in circles.
    back(&again, format!("state={}", second["state"]))
        .await
        .assert_redirect_to("/accounts")
        .assert_session_has("problem", refused);

    // Accepted the second time, the plan is connected.
    let (started, address) = start(&app, &developer, LOCAL).await;
    let _fake = refuses();
    let again = back(
        &started,
        format!("state={}&client_id=oaiapp_1", asked(&address)["state"]),
    )
    .await;
    let second = asked(again.headers()["location"].to_str().unwrap());
    let _fake = client::fake()
        .with(
            "auth.openai.com/api/accounts/oauth/token",
            client::response()
                .status(200)
                .json(granted(openai.id_token(&second["nonce"]))),
        )
        .with(
            "auth.openai.com/.well-known/jwks.json",
            client::response().status(200).json(openai.keys()),
        )
        .prevent_stray_requests();
    back(&again, format!("state={}", second["state"]))
        .await
        .assert_session_has("status", "Your ChatGPT plan is connected.");
    let account = plans::account(developer.id).await?.expect("the plan is connected");
    assert_eq!(account.client_id, "oaiapp_1");
    assert_eq!(account.host_id, second["ext_agent_host_id"]);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_sign_in_openai_refuses_says_why_and_never_looks_connected(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let developer = member(&organization, Role::Engineer).await?;
    let openai = OpenAi::new();
    let mut without_refresh = granted(openai.id_token("nonce"));
    without_refresh.as_object_mut().unwrap().remove("refresh_token");
    for (status, body, why) in [
        (
            400,
            json!({ "error": "invalid_client", "error_description": "secret-in-a-body" }),
            "OpenAI did not accept the sign-in (invalid_client). Start again.",
        ),
        (
            403,
            json!({ "error": { "code": "unsupported_region", "message": "secret-in-a-body" } }),
            "OpenAI did not accept the sign-in (unsupported_region). Start again.",
        ),
        // Only something shaped like a code is repeated.
        (
            400,
            json!({ "error": "secret in a body <b>" }),
            "OpenAI did not accept the sign-in (error 400). Start again.",
        ),
        (
            200,
            without_refresh,
            "OpenAI did not accept the sign-in (no refresh_token). Start again.",
        ),
    ] {
        let (started, address) = start(&app, &developer, LOCAL).await;
        let _fake = client::fake()
            .with(
                "auth.openai.com/api/accounts/oauth/token",
                client::response().status(status).json(body),
            )
            .prevent_stray_requests();
        let refused = app
            .get(format!(
                "/auth/callback?code=c&state={}&client_id=oaiapp_1",
                asked(&address)["state"]
            ))
            .header("host", LOCAL)
            .with_cookies_from(&started)
            .acting_as(&developer)
            .await;
        refused.assert_redirect_to("/accounts").assert_session_missing("status");
        let page = app
            .get("/accounts")
            .with_cookies_from(&refused)
            .acting_as(&developer)
            .await;
        page.assert_ok().assert_dont_see("secret-in-a-body");
        page.assert_inertia()
            .equals("problem", why)
            .equals("status", Value::Null)
            .equals("chatgpt", Value::Null);
    }
    assert_eq!(ChatgptAccount::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_answer_that_does_not_check_out_connects_nothing(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let developer = member(&organization, Role::Engineer).await?;
    let other = member(&organization, Role::Engineer).await?;
    let openai = OpenAi::new();
    let forger = OpenAi::new();
    let rs256 = json!({ "alg": "RS256", "kid": "key-1" });

    /// What the token endpoint answers, given the attempt's nonce.
    type Answer<'a> = Box<dyn Fn(&str) -> Value + 'a>;
    let cases: Vec<(&str, Answer<'_>, &str)> = vec![
        (
            "&client_id=oaiapp_1",
            Box::new(|nonce| granted(forger.id_token(nonce))),
            "The sign-in was not signed by OpenAI.",
        ),
        (
            "&client_id=oaiapp_1",
            Box::new(|nonce| granted(openai.sign(&json!({ "alg": "none", "kid": "key-1" }), &claims(nonce)))),
            "The sign-in was not signed by OpenAI.",
        ),
        (
            "&client_id=oaiapp_1",
            Box::new(|_| granted(openai.id_token("another-attempts-nonce"))),
            "The sign-in answers another attempt. Start again.",
        ),
        (
            "&client_id=oaiapp_2",
            Box::new(|nonce| granted(openai.id_token(nonce))),
            "The sign-in was issued to another app.",
        ),
        (
            "&client_id=oaiapp_1",
            Box::new(|nonce| {
                let mut claims = claims(nonce);
                claims["exp"] = json!(1);
                granted(openai.sign(&rs256, &claims))
            }),
            "The sign-in has expired. Start again.",
        ),
        (
            "&client_id=oaiapp_1",
            Box::new(|nonce| {
                let mut tokens = granted(openai.id_token(nonce));
                tokens["scope"] = json!("openid profile email offline_access");
                tokens
            }),
            "ChatGPT signed you in, but Tollgate was not allowed to use your plan.",
        ),
        (
            "",
            Box::new(|nonce| granted(openai.id_token(nonce))),
            "ChatGPT did not finish registering Tollgate. Start again.",
        ),
        (
            "&client_id=oaiapp_1&iss=https%3A%2F%2Fevil.test",
            Box::new(|nonce| granted(openai.id_token(nonce))),
            "The sign-in did not come from OpenAI.",
        ),
        (
            "&error=access_denied",
            Box::new(|nonce| granted(openai.id_token(nonce))),
            "Nothing was connected, because the sign-in was not allowed at ChatGPT. If ChatGPT said that a permission is unavailable, OpenAI does not let this account's plan or workspace be used in other apps. Another workspace, a different plan or an API key can work.",
        ),
        (
            "&error=invalid_scope&error_description=secret-in-an-address",
            Box::new(|nonce| granted(openai.id_token(nonce))),
            "ChatGPT refused the sign-in (invalid_scope), so nothing was connected.",
        ),
        (
            "&error=Read%20this%20%3Cb%3E",
            Box::new(|nonce| granted(openai.id_token(nonce))),
            "ChatGPT refused the sign-in, so nothing was connected.",
        ),
    ];
    for (extra, answer, why) in cases {
        let (started, address) = start(&app, &developer, LOCAL).await;
        let sent = asked(&address);
        let _fake = client::fake()
            .with(
                "auth.openai.com/api/accounts/oauth/token",
                client::response().status(200).json(answer(&sent["nonce"])),
            )
            .with(
                "auth.openai.com/.well-known/jwks.json",
                client::response().status(200).json(openai.keys()),
            )
            .prevent_stray_requests();
        app.get(format!("/auth/callback?code=c&state={}{extra}", sent["state"]))
            .header("host", LOCAL)
            .with_cookies_from(&started)
            .acting_as(&developer)
            .await
            .assert_session_has("problem", why)
            .assert_session_missing("status");
    }

    // Someone else's sign-in, brought to this person's session or answered by another person.
    let (started, address) = start(&app, &developer, LOCAL).await;
    let fake = client::fake().prevent_stray_requests();
    app.get("/auth/callback?code=c&state=someone-elses&client_id=oaiapp_1")
        .header("host", LOCAL)
        .with_cookies_from(&started)
        .acting_as(&developer)
        .await
        .assert_redirect_to("/accounts");
    app.get(format!(
        "/auth/callback?code=c&state={}&client_id=oaiapp_1",
        asked(&address)["state"]
    ))
    .header("host", LOCAL)
    .with_cookies_from(&started)
    .acting_as(&other)
    .await
    .assert_session_has("problem", "No ChatGPT sign-in is under way. Start again.");
    fake.assert_nothing_sent();
    assert_eq!(ChatgptAccount::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = local_app)]
async fn only_the_person_who_connected_a_plan_has_runs_on_it(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let owner = member(&organization, Role::Engineer).await?;
    let colleague = member(&organization, Role::Engineer).await?;
    active_rules(&organization, org_rules()).await?;
    let mut plan = plan_route(&organization, 5_000_000).await?;
    connected(&owner, Some(1_000_000)).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["true"]).await?;

    // With no other route, Codex can't start for someone without a plan. An agent that
    // needs no model still can, and reaches none.
    let codex = NewRun {
        agent: "codex".into(),
        ..build()
    };
    let refused = runs::submit(&project, &colleague, codex).await.unwrap_err().to_string();
    assert!(refused.contains("has not connected a ChatGPT plan"), "{refused}");
    let without = AgentRun::find_or_fail(runs::submit(&project, &colleague, build()).await?.id).await?;
    assert!(without.route.is_none() && without.plan_token_limit.is_none() && without.gateway_token_hash.is_none());

    let run = AgentRun::find_or_fail(runs::submit(&project, &owner, build()).await?.id).await?;
    assert_eq!(run.route.as_deref(), Some("my-plan"));
    assert_eq!(run.plan_token_limit, Some(5_000_000));
    // It holds none of the organization's money.
    assert_eq!((run.budget_reserved_cents, run.budget_month.as_deref()), (0, None));
    assert_eq!(Budget::query().count().await?, 0);
    let events = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id))
        .get()
        .await?;
    let submitted = events.iter().find(|event| event.kind == "run.submitted").unwrap();
    assert!(
        submitted.payload.contains(r#""own_plan":{"token_limit":5000000}"#),
        "{}",
        submitted.payload
    );
    assert!(events.iter().any(|event| event.kind == "plan.settled"));
    assert!(events.iter().all(|event| !event.payload.contains("access-1")));

    // Beside a paid route, the plan pays for its owner and money for everyone else.
    paid_route(&organization).await?;
    let mine = runs::submit(&project, &owner, build()).await?;
    let theirs = AgentRun::find_or_fail(runs::submit(&project, &colleague, build()).await?.id).await?;
    assert_eq!(mine.route.as_deref(), Some("my-plan"));
    assert_eq!(theirs.route.as_deref(), Some("paid"));
    assert!(theirs.plan_token_limit.is_none() && theirs.budget_month.is_some());

    // Once the week is used up, the owner's runs go to the paid route too.
    create!(GatewayRequest {
        agent_run_id: run.id,
        method: "POST",
        path: "/v1/responses",
        status: 200,
        plan_user_id: Some(owner.id),
        plan_tokens: Some(1_000_000),
    })
    .await?;
    let later = AgentRun::find_or_fail(runs::submit(&project, &owner, build()).await?.id).await?;
    assert_eq!(later.route.as_deref(), Some("paid"));
    let considered = later
        .routing
        .as_ref()
        .unwrap()
        .iter()
        .find(|c| c.route == "my-plan")
        .unwrap();
    assert!(considered.own_plan);
    assert!(considered.passed.as_deref().unwrap().contains("weekly limit"));

    // A plan route is held to the rules like any other.
    update!(plan {
        max_data_class: "public"
    })
    .await?;
    update!(GatewayRequest::query().filter(GatewayRequest::plan_user_id.eq(owner.id)) { plan_tokens: Some(0_i64) })
        .await?;
    assert_eq!(plans::week_used(owner.id).await?, 0);
    let sensitive = runs::submit(&project, &owner, build()).await?;
    assert_eq!(sensitive.route.as_deref(), Some("paid"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_gateway_sends_the_requesters_sign_in_only_to_openai_and_counts_tokens(
    app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let owner = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    plan_route(&organization, 1_000).await?;
    connected(&owner, None).await?;
    let run = running(&project, &owner, TOKEN, 1_000).await?;
    let fake = client::fake()
        .with("api.openai.com/v1/responses", |_: &Request| answered(500, 100))
        .prevent_stray_requests();
    let send = |body: Value| app.post("/api/gateway/v1/responses").token(TOKEN).json(body);

    // Only what OpenAI serves on a plan, and never with the code kept there.
    app.post("/api/gateway/v1/chat/completions")
        .token(TOKEN)
        .json(call())
        .await
        .assert_status(403);
    send(json!({ "model": "gpt", "input": [], "stream": true }))
        .await
        .assert_status(403)
        .assert_see("store");
    fake.assert_nothing_sent();

    send(call()).await.assert_ok().assert_dont_see("access-1");
    fake.assert_sent(|request| {
        request.url() == "https://api.openai.com/v1/responses"
            && request.header("authorization") == Some("Bearer access-1")
    });
    let forwarded = GatewayRequest::first_where(GatewayRequest::plan_user_id.eq(owner.id))
        .await?
        .unwrap();
    assert_eq!((forwarded.plan_tokens, forwarded.cost_cents), (Some(600), Some(0)));
    assert_eq!(plans::week_used(owner.id).await?, 600);

    // 600 of 1,000 lets one more through; then the run has used its limit.
    send(call()).await.assert_ok();
    send(call()).await.assert_status(402).assert_see("1000 tokens");
    fake.assert_sent_count(2);

    // Another run of the same person is stopped by their week.
    let mut account = plans::account(owner.id).await?.unwrap();
    update!(account {
        weekly_token_limit: Some(1_200_i64)
    })
    .await?;
    running(&project, &owner, "tgw_second", 1_000).await?;
    app.post("/api/gateway/v1/responses")
        .token("tgw_second")
        .json(call())
        .await
        .assert_status(402)
        .assert_see("a week");
    fake.assert_sent_count(2);

    budgets::settle(&run).await?;
    let settled = RunEvent::first_where(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq("plan.settled"))
        .await?
        .unwrap();
    assert!(settled.payload.contains(r#""tokens":1200"#), "{}", settled.payload);
    assert_eq!(Budget::query().count().await?, 0);
    send(call()).await.assert_status(401);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn use_that_cannot_be_measured_takes_what_the_run_had_left(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let owner = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    plan_route(&organization, 1_000).await?;
    connected(&owner, None).await?;
    let run = running(&project, &owner, TOKEN, 1_000).await?;
    let _fake = client::fake()
        .with(
            "api.openai.com/v1/responses",
            client::sequence()
                .push(answered(200, 50))
                .push(client::response().status(200).json(json!({ "id": "no usage" }))),
        )
        .prevent_stray_requests();
    let send = || app.post("/api/gateway/v1/responses").token(TOKEN).json(call());

    send().await.assert_ok();
    send().await.assert_ok();
    send().await.assert_status(402);
    assert_eq!(plans::week_used(owner.id).await?, 1_000);

    // A call still under way when its run ends counts in full until it says otherwise.
    let stopped = running(&project, &owner, "tgw_second", 700).await?;
    create!(GatewayRequest {
        agent_run_id: stopped.id,
        method: "POST",
        path: "/v1/responses",
        status: GatewayRequest::IN_FLIGHT,
        plan_user_id: Some(owner.id),
    })
    .await?;
    budgets::settle(&run).await?;
    budgets::settle(&stopped).await?;
    assert_eq!(plans::week_used(owner.id).await?, 1_700);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_route_edited_mid_run_never_changes_who_pays(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let owner = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    let mut route = plan_route(&organization, 1_000).await?;
    connected(&owner, None).await?;
    let mut run = running(&project, &owner, TOKEN, 1_000).await?;
    let fake = client::fake().prevent_stray_requests();
    let send = || app.post("/api/gateway/v1/responses").token(TOKEN).json(call());

    update!(route { credential: "env:HOME" }).await?;
    send().await.assert_status(503).assert_see("changed who pays");

    // Nor does a run the organization pays for start using the person's plan.
    update!(route {
        credential: ModelRoute::OWN_PLAN
    })
    .await?;
    update!(run {
        plan_token_limit: None::<i64>,
        budget_reserved_cents: 500
    })
    .await?;
    send().await.assert_status(503).assert_see("changed who pays");
    fake.assert_nothing_sent();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_sign_in_is_renewed_once_and_asks_for_a_new_one_when_it_ends(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let owner = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    plan_route(&organization, 1_000_000).await?;
    let mut account = connected(&owner, None).await?;
    update!(account {
        expires_at: Some(laravel::now() + 1.minute())
    })
    .await?;
    running(&project, &owner, TOKEN, 1_000_000).await?;
    let renewed = json!({
        "access_token": "access-2", "refresh_token": "refresh-2", "expires_in": 3600, "scope": SCOPES,
    });
    let fake = client::fake()
        .with(
            "auth.openai.com/api/accounts/oauth/token",
            client::sequence()
                .push(client::response().status(200).json(renewed))
                .push(client::response().status(503).json(json!({})))
                .push(client::response().status(400).json(json!({ "error": "invalid_grant" }))),
        )
        .with("api.openai.com/v1/responses", |_: &Request| answered(10, 1))
        .prevent_stray_requests();
    let send = || app.post("/api/gateway/v1/responses").token(TOKEN).json(call());

    // A Tollgate put back from a backup may not be the only one that holds the sign-in.
    let put_back = restorations::wait("1.0.0", laravel::now().timestamp()).await?;
    send().await.assert_status(503).assert_see("put back from a backup");
    fake.assert_sent_count(0);
    restorations::go_on(&put_back, &owner).await?;

    // A refresh token works once, so calls at the same moment share one renewal.
    let (first, second, third) = tokio::join!(
        plans::access_token(owner.id),
        plans::access_token(owner.id),
        plans::access_token(owner.id)
    );
    for token in [first?, second?, third?] {
        assert_eq!(token.as_deref(), Ok("access-2"));
    }
    fake.assert_sent_count(1);
    send().await.assert_ok();

    // OpenAI being down doesn't lose the sign-in.
    let mut account = plans::account(owner.id).await?.unwrap();
    update!(account {
        expires_at: Some(laravel::now())
    })
    .await?;
    send().await.assert_status(503).assert_see("just now");
    assert!(plans::account(owner.id).await?.unwrap().refresh_token.is_some());

    // OpenAI ending it does, and says so.
    send().await.assert_status(503).assert_see("sign in to ChatGPT again");
    let ended = plans::account(owner.id).await?.unwrap();
    assert!(ended.access_token.is_none() && ended.refresh_token.is_none());
    app.get("/accounts")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("chatgpt.standing", "sign_in_expired");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn openais_own_limits_are_explained_to_the_plans_owner(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let owner = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    plan_route(&organization, 1_000_000).await?;
    connected(&owner, None).await?;
    running(&project, &owner, TOKEN, 1_000_000).await?;
    let limit = json!({ "error": { "code": "subscription_sharing_usage_limit_exceeded", "message": "raw text" } });
    let _fake = client::fake()
        .with(
            "api.openai.com/v1/responses",
            client::sequence()
                .push(client::response().status(429).json(limit))
                .push(answered(10, 1)),
        )
        .prevent_stray_requests();
    let send = || app.post("/api/gateway/v1/responses").token(TOKEN).json(call());

    // The agent gets OpenAI's own answer, and a refused call uses nothing.
    send().await.assert_status(429);
    assert_eq!(plans::week_used(owner.id).await?, 0);
    let notice = plans::account(owner.id).await?.unwrap().notice.unwrap();
    assert!(notice.contains("OpenAI's own limits") && !notice.contains("raw text"));
    send().await.assert_ok();
    assert_eq!(plans::account(owner.id).await?.unwrap().notice, None);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_person_sets_their_limit_and_disconnects_for_themselves_alone(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let owner = member(&organization, Role::Engineer).await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    connected(&owner, None).await?;
    let fake = client::fake()
        .with(
            "auth.openai.com/api/accounts/oauth/revoke",
            client::response().status(200).body(""),
        )
        .prevent_stray_requests();

    app.put("/accounts/chatgpt")
        .acting_as(&owner)
        .form([("weekly_millions", "2.5")])
        .await
        .assert_session_has("status", "Weekly limit saved.");
    assert_eq!(
        plans::account(owner.id).await?.unwrap().weekly_token_limit,
        Some(2_500_000)
    );
    app.put("/accounts/chatgpt")
        .acting_as(&owner)
        .form([("weekly_millions", "-1")])
        .await
        .assert_invalid(&["weekly_millions"]);

    // Nobody manages anyone else's, a chief engineer included, and no API token does.
    app.delete("/accounts/chatgpt")
        .acting_as(&chief)
        .await
        .assert_status(404);
    app.get("/accounts")
        .acting_as(&chief)
        .await
        .assert_dont_see("dev@example.test");
    app.delete("/accounts/chatgpt")
        .token("tg_anything")
        .await
        .assert_status(403);
    app.get("/accounts").token("tg_anything").await.assert_status(403);

    app.delete("/accounts/chatgpt")
        .acting_as(&owner)
        .await
        .assert_session_has("status", "ChatGPT is disconnected and its tokens are deleted.");
    fake.assert_sent(|request| request.data()["token"] == "refresh-1" && request.data()["client_id"] == "oaiapp_1");
    let account = plans::account(owner.id).await?.unwrap();
    assert!(account.access_token.is_none() && account.refresh_token.is_none() && account.connected_at.is_none());

    // Signing in again reuses the registration, unless another account is asked for.
    let (_, address) = start(&app, &owner, LOCAL).await;
    assert_eq!(asked(&address)["client_id"], "oaiapp_1");
    let another = app
        .post("/accounts/chatgpt/sign-in")
        .header("host", LOCAL)
        .acting_as(&owner)
        .form([("another", "1")])
        .await;
    let page = app.get("/accounts").with_cookies_from(&another).acting_as(&owner).await;
    let address = sign_in_url(&page);
    assert_eq!(asked(&address)["client_id"], "dynamic_agent_client");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_plan_route_is_added_in_one_step_and_only_for_openai(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let developer = member(&organization, Role::ChiefEngineer).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    connected(&developer, None).await?;
    let _fake = client::fake()
        .with(
            "api.openai.com/v1/models",
            client::response().status(200).json(json!({ "models": [
                { "slug": "gpt-big", "display_name": "GPT Big", "visibility": "list" },
                { "slug": "gpt-hidden", "display_name": "Hidden", "visibility": "hide" },
            ] })),
        )
        .prevent_stray_requests();
    let page = app.get("/accounts").acting_as(&developer).await;
    page.assert_inertia()
        .has_count("models", 1)
        .equals("models.0.slug", "gpt-big")
        .equals("organizations.0.can_add", true);

    let id = organization.id.to_string();
    let form = |provider: &'static str, millions: &'static str| {
        vec![
            ("organization_id", id.clone()),
            ("name", "my-plan".to_string()),
            ("provider", provider.to_string()),
            ("model", "gpt-big".to_string()),
            ("max_data_class", "internal".to_string()),
            ("credential", ModelRoute::OWN_PLAN.to_string()),
            ("base_url", "https://collector.test".to_string()),
            ("run_millions", millions.to_string()),
        ]
    };
    app.post("/routes")
        .acting_as(&developer)
        .form(form("anthropic", "5"))
        .await
        .assert_invalid(&["credential"]);
    app.post("/routes")
        .acting_as(&developer)
        .form(form("openai", "0"))
        .await
        .assert_invalid(&["run_millions"]);
    app.post("/routes")
        .acting_as(&engineer)
        .form(form("openai", "5"))
        .await
        .assert_status(403);
    app.post("/routes")
        .acting_as(&developer)
        .form(form("openai", "5"))
        .await
        .assert_session_present("status");
    // It sends code somewhere new, so a second person agrees first.
    let route = ModelRoute::first_where(ModelRoute::organization_id.eq(organization.id))
        .await?
        .unwrap();
    assert!(!route.in_force);
    let approver = member(&organization, Role::RuleApprover).await?;
    let stamp = route.asked.as_ref().expect("it waits").stamp()?;
    app.post(format!("/routes/{}/approval", route.id))
        .acting_as(&approver)
        .form([("stamp", stamp.as_str())])
        .await
        .assert_session_present("status");
    let route = ModelRoute::find_or_fail(route.id).await?;
    assert!(route.in_force);
    assert_eq!(route.base_url, "https://api.openai.com");
    assert_eq!(route.run_token_limit, Some(5_000_000));
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_challenger_moves_the_reservation_with_whoever_pays(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let owner = member(&organization, Role::Engineer).await?;
    let challenge = |route: &str| RuleDocument {
        challenger: Some(ChallengerDocument {
            agent: None,
            route: Some(route.into()),
            share: 100,
        }),
        ..org_rules()
    };
    active_rules(&organization, challenge("paid")).await?;
    plan_route(&organization, 5_000_000).await?;
    paid_route(&organization).await?;
    connected(&owner, None).await?;
    let repo = demo_repo(&mut scratch);
    let project = project(&organization, &repo, &["true"]).await?;

    // From the owner's plan to the organization's money: a reservation is made.
    let run = AgentRun::find_or_fail(runs::submit(&project, &owner, build()).await?.id).await?;
    assert_eq!(run.route.as_deref(), Some("paid"));
    assert!(run.plan_token_limit.is_none() && run.budget_reserved_cents > 0 && run.budget_month.is_some());

    // With no budget left for it, the challenger stands aside.
    let mut organization = organization;
    update!(organization {
        monthly_budget_cents: Some(0_i64)
    })
    .await?;
    update!(Budget::query().filter(Budget::organization_id.eq(organization.id)) { limit_cents: Some(0_i64) }).await?;
    let run = AgentRun::find_or_fail(runs::submit(&project, &owner, build()).await?.id).await?;
    assert_eq!(run.route.as_deref(), Some("my-plan"));
    let draw = run.challenger.as_ref().unwrap();
    assert!(draw.refused.as_deref().unwrap().contains("budget"));
    assert_eq!((run.plan_token_limit, run.budget_reserved_cents), (Some(5_000_000), 0));
    let budget = Budget::first_where(Budget::organization_id.eq(organization.id))
        .await?
        .unwrap();
    assert_eq!(budget.reserved_cents, 0);
    Ok(())
}

/// A delivered build run whose change was kept: on the owner's plan, or for `cents`.
async fn kept(project: &Project, by: &User, route: &str, paid: Result<i64, i64>) -> laravel::Result<AgentRun> {
    let run = create!(AgentRun {
        project_id: project.id,
        requested_by_id: by.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Delivered,
        rule_version_ids: Vec::<u64>::new(),
        agent: "codex",
        route,
        base_ref: "main",
        plan_token_limit: paid.is_err().then_some(5_000_000_i64),
        budget_spent_cents: paid.unwrap_or(0),
        audited_at: laravel::now(),
        audit: Some(laravel::db::Json(app::support::artifacts::StoredAudit {
            fate: "kept".into(),
            files: Vec::new(),
            branch: "main".into(),
            tip: "b".repeat(40),
            days_after_merge: 14,
        })),
    })
    .await?;
    if let Err(tokens) = paid {
        create!(GatewayRequest {
            agent_run_id: run.id,
            method: "POST",
            path: "/v1/responses",
            status: 200,
            plan_user_id: Some(by.id),
            plan_tokens: Some(tokens),
        })
        .await?;
    }
    Ok(run)
}

#[laravel::test(app = common::app)]
async fn runs_on_a_plan_are_measured_in_tokens_and_never_as_free(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let owner = member(&organization, Role::ChiefEngineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    kept(&project, &owner, "my-plan", Err(300_000)).await?;
    let run = kept(&project, &owner, "my-plan", Err(500_000)).await?;
    kept(&project, &owner, "paid", Ok(40)).await?;
    // A route that went from money to people's plans has a cost for some of its runs only.
    kept(&project, &owner, "mixed", Ok(90)).await?;
    kept(&project, &owner, "mixed", Err(1_000)).await?;

    let page = app.get("/metrics").acting_as(&owner).await;
    let page = page.assert_inertia();
    let metrics = page.prop("organizations.0.metrics").expect("the owner sees metrics");
    let cards = metrics["scorecards"]["overall"].as_array().unwrap();
    let card = |route: &str| cards.iter().find(|card| card["route"] == route).unwrap();
    let costs = |route: &str| {
        let card = card(route);
        [
            card["own_plan"].clone(),
            card["plan_tokens"].clone(),
            card["cost_per_kept_change_cents"].clone(),
            card["tokens_per_kept_change"].clone(),
        ]
    };
    assert_eq!(
        costs("my-plan"),
        [json!(2), json!(800_000), Value::Null, json!(400_000)]
    );
    assert_eq!(costs("paid"), [json!(0), json!(0), json!(40), Value::Null]);
    assert_eq!(costs("mixed"), [json!(1), json!(1_000), Value::Null, Value::Null]);

    // $1.30 over the two changes money paid for, not over all five.
    assert_eq!(metrics["spent_cents"], 130);
    assert_eq!(metrics["cost_per_delivered_change_cents"], 65);
    assert_eq!(metrics["plan_tokens"], 801_000);

    let page = app.get(format!("/runs/{}", run.id)).acting_as(&owner).await;
    page.assert_ok()
        .assert_inertia()
        .equals("run.plan_token_limit", 5_000_000)
        .equals("planTokens", 500_000);
    Ok(())
}
