//! Challenger routes: which build runs go to a challenger, decided by a draw nobody
//! picks, and whether a drawn challenger may run at all under every level's rules.

use tollgate_core::hash::{Digest, sha256};
use tollgate_core::plan::Standing;
use tollgate_core::routing::{
    Allowed, Challenge, Need, Passed, Payer, Refused, Route, Usage, challenge, draws_challenger,
};
use tollgate_core::rules::DataClass;

fn fingerprint(text: &str) -> Digest {
    sha256(text.as_bytes())
}

fn route(name: &str, provider: &str, model: &str, (input, output): (u64, u64), class: DataClass) -> Route {
    Route {
        name: name.into(),
        provider: provider.into(),
        model: model.into(),
        input_price: input * 1_000_000,
        output_price: output * 1_000_000,
        max_data_class: class,
        payer: Payer::Organization,
        key_refused: None,
    }
}

fn routes() -> Vec<Route> {
    vec![
        route("gpt", "openai", "gpt-x", (1, 2), DataClass::Public),
        route("opus", "anthropic", "claude-opus", (15, 75), DataClass::Confidential),
        route("sonnet", "anthropic", "claude-sonnet", (3, 15), DataClass::Confidential),
    ]
}

fn need() -> Need<'static> {
    Need {
        data_class: DataClass::Internal,
        models: None,
        estimate: Usage {
            input_tokens: 100_000,
            output_tokens: 10_000,
        },
        budget_cents: None,
        provider: None,
        plan: Standing::NotConnected,
    }
}

fn anyone() -> Allowed<'static> {
    Allowed {
        agents: None,
        sandbox: None,
        sandboxes: None,
    }
}

fn refusal(result: Result<tollgate_core::routing::Decision, Refused>) -> Refused {
    result.expect_err("the challenger is refused")
}

#[test]
fn the_same_change_always_draws_the_same_way() {
    let rules = fingerprint("rules");
    let first: Vec<bool> = (1..=2_000).map(|change| draws_challenger(change, &rules, 25)).collect();
    let again: Vec<bool> = (1..=2_000).map(|change| draws_challenger(change, &rules, 25)).collect();
    assert_eq!(first, again);

    let other: Vec<bool> = (1..=2_000)
        .map(|change| draws_challenger(change, &fingerprint("other rules"), 25))
        .collect();
    assert_ne!(first, other, "the draw depends on the rules too");
}

#[test]
fn the_draw_sends_close_to_the_share_and_a_larger_share_only_adds_changes() {
    let rules = fingerprint("rules");
    let drawn = |share: u8| -> Vec<u64> {
        (1..=10_000)
            .filter(|change| draws_challenger(*change, &rules, share))
            .collect()
    };
    assert!(drawn(0).is_empty(), "a share of 0 sends nothing");
    assert_eq!(drawn(100).len(), 10_000, "a share of 100 sends everything");
    for share in [5_u8, 20, 50] {
        let count = drawn(share).len() as f64;
        let expected = 100.0 * f64::from(share);
        assert!(
            (count - expected).abs() <= expected * 0.12,
            "{share}% of 10,000 changes drew {count}"
        );
    }
    let ten = drawn(10);
    let thirty = drawn(30);
    assert!(
        ten.iter().all(|change| thirty.contains(change)),
        "raising the share keeps every change already drawn"
    );
}

#[test]
fn a_challenger_that_names_a_route_takes_it_and_one_that_names_an_agent_takes_its_cheapest() {
    let routes = routes();
    let named = challenge(
        &Challenge {
            agent: "command",
            route: Some("opus"),
        },
        &routes,
        &need(),
        &anyone(),
    )
    .expect("the challenger may run");
    assert_eq!(named.chosen.as_deref(), Some("opus"), "named, so taken though dearer");

    let anthropic = Need {
        provider: Some("anthropic"),
        ..need()
    };
    let agent = challenge(
        &Challenge {
            agent: "claude-code",
            route: None,
        },
        &routes,
        &anthropic,
        &anyone(),
    )
    .expect("the challenger may run");
    assert_eq!(agent.chosen.as_deref(), Some("sonnet"));

    let none = challenge(
        &Challenge {
            agent: "command",
            route: None,
        },
        &[],
        &need(),
        &anyone(),
    )
    .expect("an agent that calls no model needs no route");
    assert_eq!(none.chosen, None);
}

#[test]
fn a_challenger_any_level_refuses_never_runs_and_says_why() {
    let routes = routes();
    let opus = Challenge {
        agent: "command",
        route: Some("opus"),
    };

    let agents = vec!["command".to_string()];
    let refused = refusal(challenge(
        &Challenge {
            agent: "codex",
            route: None,
        },
        &routes,
        &Need {
            provider: Some("openai"),
            ..need()
        },
        &Allowed {
            agents: Some(&agents),
            ..anyone()
        },
    ));
    assert_eq!(refused, Refused::AgentNotAllowed { agent: "codex".into() });
    assert_eq!(
        refused.to_string(),
        "not every level of the rules allows the agent codex"
    );

    let models = vec!["claude-sonnet".to_string()];
    let refused = refusal(challenge(
        &opus,
        &routes,
        &Need {
            models: Some(&models),
            ..need()
        },
        &anyone(),
    ));
    assert_eq!(
        refused,
        Refused::Route {
            route: "opus".into(),
            passed: Passed::ModelNotAllowed
        }
    );
    assert_eq!(refused.to_string(), "opus: the rules do not allow this model");

    let refused = refusal(challenge(
        &Challenge {
            agent: "command",
            route: Some("gpt"),
        },
        &routes,
        &need(),
        &anyone(),
    ));
    assert!(matches!(
        refused,
        Refused::Route {
            passed: Passed::DataClassTooSensitive { .. },
            ..
        }
    ));

    let refused = refusal(challenge(
        &Challenge {
            agent: "claude-code",
            route: Some("gpt"),
        },
        &routes,
        &Need {
            provider: Some("anthropic"),
            data_class: DataClass::Public,
            ..need()
        },
        &anyone(),
    ));
    assert!(matches!(
        refused,
        Refused::Route {
            passed: Passed::OtherProvider { .. },
            ..
        }
    ));

    let refused = refusal(challenge(
        &opus,
        &routes,
        &Need {
            budget_cents: Some(100),
            ..need()
        },
        &anyone(),
    ));
    assert!(matches!(
        refused,
        Refused::Route {
            passed: Passed::OverBudget { budget_cents: 100 },
            ..
        }
    ));

    let refused = refusal(challenge(
        &Challenge {
            agent: "command",
            route: Some("haiku"),
        },
        &routes,
        &need(),
        &anyone(),
    ));
    assert_eq!(refused, Refused::NoSuchRoute { route: "haiku".into() });

    let refused = refusal(challenge(
        &Challenge {
            agent: "gemini",
            route: None,
        },
        &routes,
        &Need {
            provider: Some("google"),
            ..need()
        },
        &anyone(),
    ));
    assert_eq!(refused, Refused::NoRoute);

    let refused = refusal(challenge(
        &opus,
        &routes,
        &need(),
        &Allowed {
            sandbox: Some("e2b"),
            ..anyone()
        },
    ));
    assert_eq!(
        refused,
        Refused::SandboxNotAccepted { sandbox: "e2b".into() },
        "a hosted sandbox must be named"
    );
    let docker = vec!["docker".to_string()];
    let refused = refusal(challenge(
        &opus,
        &routes,
        &need(),
        &Allowed {
            sandbox: Some("gvisor"),
            sandboxes: Some(&docker),
            ..anyone()
        },
    ));
    assert!(matches!(refused, Refused::SandboxNotAccepted { .. }));
    let e2b = vec!["e2b".to_string()];
    assert!(
        challenge(
            &opus,
            &routes,
            &need(),
            &Allowed {
                sandbox: Some("e2b"),
                sandboxes: Some(&e2b),
                ..anyone()
            }
        )
        .is_ok()
    );
}

/// Every combination of what levels allow: whenever a challenger runs, it runs on an
/// agent, a model, a data class and a sandbox every level allows.
#[test]
fn a_challenger_that_runs_is_one_every_level_allows() {
    let routes = routes();
    let agent_lists = [
        None,
        Some(vec!["command".to_string()]),
        Some(vec!["claude-code".to_string()]),
    ];
    let model_lists = [
        None,
        Some(vec!["claude-sonnet".to_string()]),
        Some(vec!["claude-opus".to_string(), "gpt-x".to_string()]),
        Some(Vec::new()),
    ];
    let sandbox_lists = [None, Some(vec!["docker".to_string()]), Some(vec!["e2b".to_string()])];
    let challengers = [
        ("command", Some("opus"), None),
        ("command", Some("gpt"), None),
        ("command", None, None),
        ("claude-code", None, Some("anthropic")),
        ("claude-code", Some("gpt"), Some("anthropic")),
        ("codex", Some("gpt"), Some("openai")),
    ];
    let mut ran = 0;
    for agents in &agent_lists {
        for models in &model_lists {
            for sandboxes in &sandbox_lists {
                for sandbox in [None, Some("docker"), Some("e2b")] {
                    for class in [DataClass::Public, DataClass::Internal, DataClass::Restricted] {
                        for (agent, named, provider) in challengers {
                            let need = Need {
                                data_class: class,
                                models: models.as_deref(),
                                provider,
                                ..need()
                            };
                            let allowed = Allowed {
                                agents: agents.as_deref(),
                                sandbox,
                                sandboxes: sandboxes.as_deref(),
                            };
                            let Ok(decision) = challenge(&Challenge { agent, route: named }, &routes, &need, &allowed)
                            else {
                                continue;
                            };
                            ran += 1;
                            assert!(agents.as_ref().is_none_or(|list| list.iter().any(|a| a == agent)));
                            if let Some(sandbox) = sandbox {
                                match sandboxes {
                                    None => assert_ne!(sandbox, "e2b"),
                                    Some(list) => assert!(list.iter().any(|s| s == sandbox)),
                                }
                            }
                            let chosen = decision.chosen.expect("every challenger here needs a route");
                            if let Some(named) = named {
                                assert_eq!(chosen, named);
                            }
                            let route = routes.iter().find(|r| r.name == chosen).unwrap();
                            assert!(models.as_ref().is_none_or(|list| list.contains(&route.model)));
                            assert!(class <= route.max_data_class);
                            assert!(provider.is_none_or(|provider| provider == route.provider));
                        }
                    }
                }
            }
        }
    }
    assert!(
        ran > 50,
        "enough combinations allow a challenger to test something ({ran})"
    );
}
