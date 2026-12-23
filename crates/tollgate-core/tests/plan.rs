//! A person's own ChatGPT plan: what a sign-in must prove, whose runs may use it, and
//! where its limits stop it.

use tollgate_core::gateway::{self, Api, Refusal};
use tollgate_core::plan::{self, Allowance, Exhausted, Identity, SignIn, SignInRefused, Standing};
use tollgate_core::routing::{self, Allowed, Challenge, Need, Passed, Payer, Refused, Route, Usage};
use tollgate_core::rules::DataClass;

const GRANTED: &str = "openid email offline_access resource.invoke chatgpt.tokens.use.direct";

fn identity() -> Identity {
    Identity {
        issuer: plan::ISSUER.into(),
        audience: vec!["oaiapp_1".into()],
        subject: "user-1".into(),
        nonce: Some("the-nonce".into()),
        expires_at: 1_000,
    }
}

fn attempt() -> SignIn<'static> {
    SignIn {
        client_id: "oaiapp_1",
        nonce: "the-nonce",
        subject: None,
        now: 900,
    }
}

#[test]
fn a_sign_in_must_prove_who_it_is_for_and_that_the_plan_was_granted() {
    assert_eq!(plan::accept(&identity(), &attempt(), GRANTED), Ok(()));

    let refused = |change: &dyn Fn(&mut Identity)| {
        let mut identity = identity();
        change(&mut identity);
        plan::accept(&identity, &attempt(), GRANTED).unwrap_err()
    };
    assert_eq!(
        refused(&|i| i.issuer = "https://auth.openai.com.evil.test".into()),
        SignInRefused::OtherIssuer
    );
    assert_eq!(refused(&|i| i.audience.clear()), SignInRefused::OtherApp);
    assert_eq!(
        refused(&|i| i.audience = vec!["oaiapp_2".into()]),
        SignInRefused::OtherApp
    );
    // A token issued to several apps isn't this one's alone.
    assert_eq!(
        refused(&|i| i.audience = vec!["oaiapp_1".into(), "oaiapp_2".into()]),
        SignInRefused::OtherApp
    );
    assert_eq!(refused(&|i| i.nonce = None), SignInRefused::OtherAttempt);
    assert_eq!(
        refused(&|i| i.nonce = Some("another".into())),
        SignInRefused::OtherAttempt
    );
    assert_eq!(refused(&|i| i.expires_at = 900), SignInRefused::Expired);
    assert_eq!(refused(&|i| i.subject = String::new()), SignInRefused::NoAccount);

    // Signing in is not the same as letting Tollgate use the plan.
    for scopes in ["", "openid email", "openid chatgpt.tokens.use.directly"] {
        assert_eq!(
            plan::accept(&identity(), &attempt(), scopes),
            Err(SignInRefused::PlanNotGranted),
            "{scopes:?}"
        );
    }
}

#[test]
fn signing_in_again_must_be_the_same_account() {
    let again = SignIn {
        subject: Some("user-1"),
        ..attempt()
    };
    assert_eq!(plan::accept(&identity(), &again, GRANTED), Ok(()));
    let other = SignIn {
        subject: Some("user-2"),
        ..attempt()
    };
    assert_eq!(
        plan::accept(&identity(), &other, GRANTED),
        Err(SignInRefused::OtherAccount)
    );
}

#[test]
fn an_empty_nonce_or_client_never_matches_an_empty_claim() {
    let mut blank = identity();
    blank.nonce = Some(String::new());
    blank.audience = vec![String::new()];
    let attempt = SignIn {
        client_id: "",
        nonce: "",
        ..attempt()
    };
    assert!(plan::accept(&blank, &attempt, GRANTED).is_err());
}

#[test]
fn the_runs_limit_and_the_persons_week_each_stop_the_next_call() {
    let allowance = Allowance {
        run_used: 99,
        run_limit: 100,
        week_used: 499,
        week_limit: Some(500),
    };
    assert_eq!(allowance.exhausted(), None);
    assert_eq!(
        Allowance {
            run_used: 100,
            ..allowance
        }
        .exhausted(),
        Some(Exhausted::Run { limit: 100 })
    );
    assert_eq!(
        Allowance {
            week_used: 500,
            ..allowance
        }
        .exhausted(),
        Some(Exhausted::Week { limit: 500 })
    );
    // No weekly limit set: only the run's holds.
    let unlimited = Allowance {
        week_used: u64::MAX,
        week_limit: None,
        ..allowance
    };
    assert_eq!(unlimited.exhausted(), None);
    // A limit of nothing lets nothing through.
    let none = Allowance {
        run_used: 0,
        run_limit: 0,
        week_used: 0,
        week_limit: Some(0),
    };
    assert_eq!(none.exhausted(), Some(Exhausted::Run { limit: 0 }));
}

#[test]
fn a_call_whose_usage_is_unknown_takes_what_the_run_has_left() {
    let usage = |input_tokens, output_tokens| Usage {
        input_tokens,
        output_tokens,
    };
    assert_eq!(plan::charge(Some(usage(70, 5)), 10, 100), 75);
    assert_eq!(plan::charge(None, 10, 100), 90);
    assert_eq!(plan::charge(None, 100, 100), 0);
    assert_eq!(plan::charge(None, 130, 100), 0);
    assert_eq!(plan::charge(Some(usage(u64::MAX, 1)), 0, 100), u64::MAX);
}

fn route(name: &str, model: &str, payer: Payer, class: DataClass) -> Route {
    Route {
        name: name.into(),
        provider: "openai".into(),
        model: model.into(),
        input_price: 1_000_000,
        output_price: 4_000_000,
        max_data_class: class,
        payer,
        key_refused: None,
    }
}

fn need(plan: Standing) -> Need<'static> {
    Need {
        data_class: DataClass::Internal,
        models: None,
        estimate: Usage {
            input_tokens: 1_000_000,
            output_tokens: 50_000,
        },
        budget_cents: None,
        provider: Some("openai"),
        plan,
    }
}

#[test]
fn a_plan_route_serves_only_a_requester_whose_plan_is_ready() {
    let routes = [
        route("api", "gpt", Payer::Organization, DataClass::Restricted),
        route("mine", "gpt", Payer::Requester, DataClass::Internal),
    ];

    // It costs the organization nothing, so it is the cheapest once it can be used.
    let ready = routing::choose(&routes, &need(Standing::Ready));
    assert_eq!(ready.chosen.as_deref(), Some("mine"));
    assert_eq!(ready.considered[1].estimate_cents, 0);
    assert_eq!(ready.considered[1].payer, Payer::Requester);

    for standing in [Standing::NotConnected, Standing::SignInExpired, Standing::WeekUsed] {
        let decision = routing::choose(&routes, &need(standing));
        assert_eq!(decision.chosen.as_deref(), Some("api"), "{standing:?}");
        assert_eq!(
            decision.considered[1].passed,
            Some(Passed::PlanUnavailable { standing })
        );
        // With nothing else to run on, the run doesn't start.
        assert_eq!(routing::choose(&routes[1..], &need(standing)).chosen, None);
    }
}

#[test]
fn a_plan_route_answers_to_the_same_rules_as_any_other() {
    let routes = [route("mine", "gpt", Payer::Requester, DataClass::Public)];
    let decision = routing::choose(&routes, &need(Standing::Ready));
    assert_eq!(
        decision.considered[0].passed,
        Some(Passed::DataClassTooSensitive {
            route_allows: DataClass::Public
        })
    );

    let routes = [route("mine", "gpt", Payer::Requester, DataClass::Restricted)];
    let others = ["other".to_string()];
    let decision = routing::choose(
        &routes,
        &Need {
            models: Some(&others),
            ..need(Standing::Ready)
        },
    );
    assert_eq!(decision.considered[0].passed, Some(Passed::ModelNotAllowed));

    let named = Challenge {
        agent: "codex",
        route: Some("mine"),
    };
    let open = Allowed {
        agents: None,
        sandbox: None,
        sandboxes: None,
    };
    assert_eq!(
        routing::challenge(&named, &routes, &need(Standing::NotConnected), &open),
        Err(Refused::Route {
            route: "mine".into(),
            passed: Passed::PlanUnavailable {
                standing: Standing::NotConnected
            },
        })
    );
}

#[test]
fn a_plan_call_goes_only_to_responses_and_is_never_stored() {
    let check = |path: &str, body: &str| gateway::check(Api::ChatgptPlan, "POST", path, None, body.as_bytes(), "gpt");
    let body = r#"{"model":"gpt","input":[],"store":false,"stream":true}"#;
    assert_eq!(check("/v1/responses", body).unwrap().upstream, "/v1/responses");
    for path in [
        "/v1/chat/completions",
        "/v1/models",
        "/v1/files",
        "/v1/responses/compact",
    ] {
        assert_eq!(check(path, body), Err(Refusal::NotAnEndpoint), "{path}");
    }
    for body in [
        r#"{"model":"gpt","input":[]}"#,
        r#"{"model":"gpt","input":[],"store":true}"#,
        r#"{"model":"gpt","input":[],"store":null}"#,
        r#"{"model":"gpt","input":[],"store":"false"}"#,
    ] {
        assert_eq!(check("/v1/responses", body), Err(Refusal::Stored), "{body}");
    }
    // And everything an OpenAI call is refused for.
    assert!(matches!(
        check("/v1/responses", r#"{"model":"other","store":false}"#),
        Err(Refusal::OtherModel { .. })
    ));
    assert_eq!(
        check(
            "/v1/responses",
            r#"{"model":"gpt","store":false,"tools":[{"type":"web_search"}]}"#
        ),
        Err(Refusal::ProviderTool {
            kind: "web_search".into()
        })
    );
    assert_eq!(Api::ChatgptPlan.as_str(), "openai");
    assert!(plan::UPSTREAM.starts_with("https://api.openai.com"));
}
