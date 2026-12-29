//! Acceptance: on a server, in production and behind a proxy, agents reach the model gateway,
//! no other name is answered, and only a named proxy is believed about who is asking.

use app::models::User;
use laravel::rate_limit::{self, Limit};
use laravel::testing::prelude::*;
use serde_json::json;

const HOST: &str = "tollgate.example.com";

fn in_production() -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "production"),
            ("APP_DEBUG", "false"),
            ("APP_URL", "https://tollgate.example.com"),
            ("TOLLGATE_HOSTS", "tollgate.internal, 10.0.0.5:8000"),
            ("TOLLGATE_E2B_GATEWAY_URL", "https://agents.example.net/"),
        ])
        .create()
}

fn on_ones_own_computer() -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "production"),
            ("APP_DEBUG", "false"),
            ("APP_URL", "http://localhost:8000"),
        ])
        .create()
}

fn behind_a_proxy() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_TRUSTED_PROXIES", "10.0.0.0/8, 192.0.2.10")
        .create()
}

#[laravel::test(app = in_production)]
async fn an_agent_reaches_the_gateway_by_the_name_it_knows(app: Application) -> laravel::Result<()> {
    // Refused for want of a token, so it was answered.
    for host in [
        "tollgate-gateway:8080",
        HOST,
        "tollgate.internal:8000",
        "10.0.0.5:8000",
        "agents.example.net",
    ] {
        app.post("/api/gateway/v1/messages")
            .header("Host", host)
            .json(json!({}))
            .await
            .assert_status(401);
    }
    for host in [
        "elsewhere.example.org",
        "tollgate-gateway.example.org",
        "127.0.0.1:8000",
    ] {
        app.post("/api/gateway/v1/messages")
            .header("Host", host)
            .json(json!({}))
            .await
            .assert_status(400);
    }
    // What watches a server asks by its address.
    app.get("/up").header("Host", "127.0.0.1:8000").await.assert_ok();
    Ok(())
}

// OpenAI, Datadog and PagerDuty send people back to 127.0.0.1, whatever name they use.
#[laravel::test(app = on_ones_own_computer)]
async fn ones_own_computer_answers_by_its_number_too(app: Application) -> laravel::Result<()> {
    for of in ["", "/app.datadoghq.eu"] {
        app.get(format!("/integrations/back{of}?code=a&state=b"))
            .header("Host", "127.0.0.1:8000")
            .await
            .assert_redirect_to(format!(
                "http://localhost:8000/integrations/callback{of}?code=a&state=b"
            ));
    }
    for (host, status) in [("localhost:8000", 404), ("elsewhere.example.org", 400)] {
        app.get("/integrations/back")
            .header("Host", host)
            .await
            .assert_status(status);
    }
    Ok(())
}

/// How many of `tries` wrong passwords, each said to be from another address, are heard.
async fn heard(app: &Application, email: &str, from: [u8; 4], tries: u8) -> u8 {
    let mut heard = 0;
    for guess in 0..tries {
        let answer = app
            .post("/login")
            .with_ip(from)
            .header("X-Forwarded-For", format!("203.0.113.{guess}"))
            .form([("email", email), ("password", "a-wrong-guess")])
            .await;
        let errors = answer.session("errors").map(ToString::to_string).unwrap_or_default();
        heard += u8::from(errors.contains("do not match our records"));
    }
    heard
}

#[laravel::test(app = behind_a_proxy)]
async fn only_a_named_proxy_says_who_is_asking(app: Application) -> laravel::Result<()> {
    let (one, other) = (User::factory().create().await?, User::factory().create().await?);
    assert_eq!(heard(&app, &one.email, [10, 0, 0, 7], 8).await, 8);
    assert_eq!(heard(&app, &other.email, [198, 51, 100, 7], 8).await, 5);
    Ok(())
}

#[laravel::test(app = behind_a_proxy)]
async fn one_account_is_tried_so_often_an_hour_from_wherever(app: Application) -> laravel::Result<()> {
    let (one, other) = (User::factory().create().await?, User::factory().create().await?);
    for _ in 0..397 {
        rate_limit::attempt(&format!("login:{}", one.email), Limit::per_hour(400))
            .await?
            .unwrap();
    }
    assert_eq!(heard(&app, &one.email, [10, 0, 0, 7], 8).await, 3);
    assert_eq!(heard(&app, &other.email, [10, 0, 0, 7], 8).await, 8);
    Ok(())
}

// One command makes everything `deploy/compose.yaml` asks for, with keys of its own each time.
#[laravel::test(app = in_production)]
async fn a_servers_settings_are_made_in_one_go(app: Application) -> laravel::Result<()> {
    let settings = async |args: &str| {
        let made = app.command(&format!("tollgate:server-settings {args}")).await;
        made.assert_successful();
        let lines = made.output();
        lines
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_once('='))
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let one = settings("Tollgate.Example.com --private-address=10.0.0.5").await;
    assert_eq!(one["APP_URL"], "https://tollgate.example.com");
    assert_eq!(one["TOLLGATE_HOSTS"], "10.0.0.5");
    assert_eq!(one["TOLLGATE_VERSION"], env!("CARGO_PKG_VERSION"));
    let compose = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/deploy/compose.yaml"))?;
    let needed = compose
        .split("${")
        .skip(1)
        .filter_map(|rest| rest.split([':', '}']).next());
    for name in needed.filter(|name| *name != "TOLLGATE_IMAGE") {
        assert!(one.contains_key(name), "compose.yaml needs {name}");
    }
    let other = settings("tollgate.example.com").await;
    for key in ["APP_KEY", "TOLLGATE_EVIDENCE_KEY", "POSTGRES_PASSWORD"] {
        assert_ne!(one[key], other[key]);
    }
    assert!(!other.contains_key("TOLLGATE_PRIVATE_ADDRESS"));

    for wrong in [
        "localhost",
        "https://tollgate.example.com",
        "10.0.0.5",
        "a.b{evil",
        "tollgate.example.com --private-address=8.8.8.8",
        "tollgate.example.com --private-address=0.0.0.0",
    ] {
        app.command(&format!("tollgate:server-settings {wrong}"))
            .await
            .assert_exit_code(2);
    }
    Ok(())
}
