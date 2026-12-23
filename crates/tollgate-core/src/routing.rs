//! Choosing a model route, and what a run may spend.
//!
//! A route is one way to reach one model: a provider, a model name, prices, and the most
//! sensitive data class it may see. Routing picks the cheapest route the rules allow for
//! a run and records why every other route was passed over. Prices are in micro-dollars
//! per million tokens, so a model at $3 per million input tokens has an input price of
//! 3,000,000. Budgets are in cents, and costs round up to the next cent.
//!
//! A route can also be paid by the plan of whoever starts the run ([`Payer`]). It costs
//! the organization nothing and serves only people whose own plan is ready.
//!
//! Rules can name a challenger, another agent or route or both, for a share of build
//! runs, so the scorecards have something to compare the usual route with. Which changes
//! go is a draw no one picks ([`draws_challenger`]), and a drawn challenger runs only
//! where every level of the rules allows it ([`challenge`]).

use std::fmt;

use crate::hash::{Digest, FieldHasher};
use crate::model_key;
use crate::plan::Standing;
use crate::rules::DataClass;
use crate::sandbox;

/// The largest share of build runs a challenger can take, in percent.
pub const MAX_SHARE: u8 = 100;

/// Who pays for a route's calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Payer {
    /// The organization, by the token, with its own key.
    #[default]
    Organization,
    /// Whoever starts the run, with their own plan (`crate::plan`).
    Requester,
}

/// One way to reach one model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// A name unique within the organization, such as `claude-eu`.
    pub name: String,
    /// The provider, such as `anthropic` or `openai`.
    pub provider: String,
    /// The model, as the rules name it.
    pub model: String,
    /// Micro-dollars per million input tokens.
    pub input_price: u64,
    /// Micro-dollars per million output tokens.
    pub output_price: u64,
    /// The most sensitive code this route may see.
    pub max_data_class: DataClass,
    /// Who pays for its calls.
    pub payer: Payer,
    /// Why its key may not go to its address, if it may not.
    pub key_refused: Option<model_key::Refusal>,
}

/// Tokens used, or expected to be used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    /// Tokens sent to the model, cached or not.
    pub input_tokens: u64,
    /// Tokens the model produced.
    pub output_tokens: u64,
}

impl Usage {
    /// Both counts added, saturating.
    pub fn plus(self, other: Usage) -> Usage {
        Usage {
            input_tokens: self.input_tokens.saturating_add(other.input_tokens),
            output_tokens: self.output_tokens.saturating_add(other.output_tokens),
        }
    }
}

impl Route {
    /// What `usage` costs the organization on this route, in cents, rounded up. Nothing,
    /// if the requester's own plan pays.
    pub fn cost_cents(&self, usage: Usage) -> u64 {
        if self.payer == Payer::Requester {
            return 0;
        }
        let micro_dollars = u128::from(usage.input_tokens) * u128::from(self.input_price)
            + u128::from(usage.output_tokens) * u128::from(self.output_price);
        // micro-dollars per million tokens: divide by 1e6 for micro-dollars, then by
        // 1e4 for cents.
        let cents = micro_dollars.div_ceil(10_000_000_000);
        u64::try_from(cents).unwrap_or(u64::MAX)
    }
}

/// What a run needs from a route.
#[derive(Clone, Copy, Debug)]
pub struct Need<'a> {
    /// The project's data class.
    pub data_class: DataClass,
    /// Models every rule level allows; `None` when no level restricts models.
    pub models: Option<&'a [String]>,
    /// The usage to price routes by.
    pub estimate: Usage,
    /// The most one run may spend, in cents, if the rules set a limit.
    pub budget_cents: Option<u64>,
    /// The one provider the agent can call, for agents tied to their vendor's API;
    /// `None` when any provider will do.
    pub provider: Option<&'a str>,
    /// Whether whoever starts the run has a plan of their own it can use.
    pub plan: Standing,
}

/// Why a route was not chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Passed {
    /// The agent can't call the route's provider.
    OtherProvider {
        /// The provider the agent calls.
        agent_calls: String,
    },
    /// The rules do not allow the route's model.
    ModelNotAllowed,
    /// The project's code is more sensitive than the route may see.
    DataClassTooSensitive {
        /// The most sensitive class the route accepts.
        route_allows: DataClass,
    },
    /// The route runs on the requester's own plan, and they have none it can use.
    PlanUnavailable {
        /// What is wrong with it.
        standing: Standing,
    },
    /// The route's key may not go to the route's address.
    KeyRefused {
        /// Why.
        why: model_key::Refusal,
    },
    /// The estimated cost is above the per-run budget.
    OverBudget {
        /// The per-run limit, in cents.
        budget_cents: u64,
    },
    /// Eligible, but another route is cheaper (or as cheap and first by name).
    Costlier,
}

impl fmt::Display for Passed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Passed::OtherProvider { agent_calls } => write!(f, "the agent calls only {agent_calls} models"),
            Passed::ModelNotAllowed => f.write_str("the rules do not allow this model"),
            Passed::DataClassTooSensitive { route_allows } => {
                write!(
                    f,
                    "the code is more sensitive than {route_allows}, the most this route may see"
                )
            }
            Passed::PlanUnavailable { standing } => standing.fmt(f),
            Passed::KeyRefused { why } => f.write_str(&why.reason()),
            Passed::OverBudget { budget_cents } => write!(f, "the estimate is over the {budget_cents}¢ budget"),
            Passed::Costlier => f.write_str("a cheaper eligible route exists"),
        }
    }
}

/// How one route fared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Considered {
    /// The route's name.
    pub route: String,
    /// What the estimate costs on it, in cents.
    pub estimate_cents: u64,
    /// Who would pay.
    pub payer: Payer,
    /// Why it was passed over, or `None` for the chosen route.
    pub passed: Option<Passed>,
}

/// The routing decision for one run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    /// The chosen route's name, if any route is eligible.
    pub chosen: Option<String>,
    /// Every route, in the order given, with its estimate and outcome.
    pub considered: Vec<Considered>,
}

/// Picks the cheapest eligible route for `need`. Ties go to the first name in
/// alphabetical order, so the same routes always give the same answer.
pub fn choose(routes: &[Route], need: &Need<'_>) -> Decision {
    let mut considered: Vec<Considered> = routes
        .iter()
        .map(|route| {
            let estimate_cents = route.cost_cents(need.estimate);
            let passed = if let Some(agent_calls) = need.provider.filter(|provider| *provider != route.provider) {
                Some(Passed::OtherProvider {
                    agent_calls: agent_calls.to_string(),
                })
            } else if need
                .models
                .is_some_and(|models| !models.iter().any(|m| m == &route.model))
            {
                Some(Passed::ModelNotAllowed)
            } else if need.data_class > route.max_data_class {
                Some(Passed::DataClassTooSensitive {
                    route_allows: route.max_data_class,
                })
            } else if route.payer == Payer::Requester && need.plan != Standing::Ready {
                Some(Passed::PlanUnavailable { standing: need.plan })
            } else if let Some(why) = &route.key_refused {
                Some(Passed::KeyRefused { why: why.clone() })
            } else {
                need.budget_cents
                    .filter(|budget| estimate_cents > *budget)
                    .map(|budget_cents| Passed::OverBudget { budget_cents })
            };
            Considered {
                route: route.name.clone(),
                estimate_cents,
                payer: route.payer,
                passed,
            }
        })
        .collect();

    let chosen = considered
        .iter()
        .enumerate()
        .filter(|(_, c)| c.passed.is_none())
        .min_by(|(_, a), (_, b)| {
            a.estimate_cents
                .cmp(&b.estimate_cents)
                .then_with(|| a.route.cmp(&b.route))
        })
        .map(|(index, _)| index);
    for (index, entry) in considered.iter_mut().enumerate() {
        if entry.passed.is_none() && Some(index) != chosen {
            entry.passed = Some(Passed::Costlier);
        }
    }
    Decision {
        chosen: chosen.map(|index| considered[index].route.clone()),
        considered,
    }
}

/// Whether the change whose first attempt is the run `change` goes to a challenger that
/// takes `share` percent of build runs, under rules whose fingerprint is `fingerprint`.
///
/// The draw is SHA-256 over the change and the fingerprint, so no one picks it, the same
/// change always draws the same way, and anyone with the journal can draw it again. A
/// larger share keeps every change a smaller one drew. Later attempts of a change keep
/// its first attempt's draw rather than drawing again.
pub fn draws_challenger(change: u64, fingerprint: &Digest, share: u8) -> bool {
    let mut hasher = FieldHasher::new("tollgate.challenger.v1");
    hasher.text(&change.to_string()).digest(fingerprint);
    let digest = hasher.finish();
    let mut first = [0_u8; 8];
    first.copy_from_slice(&digest.0[..8]);
    u64::from_be_bytes(first) % 10_000 < u64::from(share.min(MAX_SHARE)) * 100
}

/// The side of a run a drawn challenger would take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Challenge<'a> {
    /// The agent the challenger's side runs: the challenger's own, or the run's when the
    /// challenger names only a route.
    pub agent: &'a str,
    /// The route the challenger names, if it names one.
    pub route: Option<&'a str>,
}

/// What every level of the rules allows, beyond what [`Need`] covers.
#[derive(Clone, Copy, Debug)]
pub struct Allowed<'a> {
    /// Agents every level allows; `None` when no level restricts agents.
    pub agents: Option<&'a [String]>,
    /// The sandbox the run will use, or `None` when a worker's sandbox is checked as it
    /// takes the job, as for every run.
    pub sandbox: Option<&'a str>,
    /// Sandboxes every level accepts; `None` when no level restricts them, which still
    /// leaves out a hosted sandbox.
    pub sandboxes: Option<&'a [String]>,
}

/// Why a drawn challenger didn't run. The run takes its usual route instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Some level doesn't allow the challenger's agent.
    AgentNotAllowed {
        /// The challenger's agent.
        agent: String,
    },
    /// Some level doesn't accept the sandbox the run would use.
    SandboxNotAccepted {
        /// The run's sandbox.
        sandbox: String,
    },
    /// The organization has no route by the challenger's name.
    NoSuchRoute {
        /// The name the challenger gives.
        route: String,
    },
    /// The challenger's route would be passed over for this run.
    Route {
        /// The challenger's route.
        route: String,
        /// Why.
        passed: Passed,
    },
    /// No route allows the challenger's agent on this run.
    NoRoute,
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refused::AgentNotAllowed { agent } => write!(f, "not every level of the rules allows the agent {agent}"),
            Refused::SandboxNotAccepted { sandbox } => {
                write!(f, "not every level of the rules accepts the {sandbox} sandbox")
            }
            Refused::NoSuchRoute { route } => write!(f, "the organization has no model route named {route}"),
            Refused::Route { route, passed } => write!(f, "{route}: {passed}"),
            Refused::NoRoute => f.write_str("no model route allows the challenger's agent on this run"),
        }
    }
}

/// The route a drawn challenger runs on, or why it can't run. `need` is what the run
/// needs from a route, with the provider `challenge.agent` calls. A challenger that names
/// a route runs on that route or not at all; one that names only an agent runs on the
/// cheapest route the rules allow it, as any run does.
pub fn challenge(
    challenge: &Challenge<'_>,
    routes: &[Route],
    need: &Need<'_>,
    allowed: &Allowed<'_>,
) -> Result<Decision, Refused> {
    if allowed
        .agents
        .is_some_and(|agents| !agents.iter().any(|agent| agent == challenge.agent))
    {
        return Err(Refused::AgentNotAllowed {
            agent: challenge.agent.to_string(),
        });
    }
    if let Some(name) = allowed.sandbox {
        let accepted = match allowed.sandboxes {
            None => !sandbox::hosted(name),
            Some(sandboxes) => sandboxes.iter().any(|accepted| accepted == name),
        };
        if !accepted {
            return Err(Refused::SandboxNotAccepted {
                sandbox: name.to_string(),
            });
        }
    }
    let decision = match challenge.route {
        Some(name) => {
            let Some(route) = routes.iter().find(|route| route.name == name) else {
                return Err(Refused::NoSuchRoute {
                    route: name.to_string(),
                });
            };
            choose(std::slice::from_ref(route), need)
        }
        None => choose(routes, need),
    };
    if decision.chosen.is_some() || (routes.is_empty() && need.provider.is_none()) {
        return Ok(decision);
    }
    match (challenge.route, decision.considered.into_iter().next()) {
        (
            Some(route),
            Some(Considered {
                passed: Some(passed), ..
            }),
        ) => Err(Refused::Route {
            route: route.to_string(),
            passed,
        }),
        _ => Err(Refused::NoRoute),
    }
}

/// Whether the gateway may forward another request for a run that has spent
/// `spent_cents` of the `reserved_cents` it reserved. A request already under way may
/// take the run past its reservation by at most that one response.
pub fn may_forward(spent_cents: u64, reserved_cents: u64) -> bool {
    spent_cents < reserved_cents
}

/// What to charge a finished run: the metered cost, or the whole reservation when no
/// usage was recorded, since unmetered spend must not look free.
pub fn settlement(reserved_cents: u64, metered_cents: Option<u64>) -> u64 {
    metered_cents.unwrap_or(reserved_cents)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(name: &str, model: &str, input: u64, output: u64, class: DataClass) -> Route {
        Route {
            name: name.into(),
            provider: "anthropic".into(),
            model: model.into(),
            input_price: input,
            output_price: output,
            max_data_class: class,
            payer: Payer::Organization,
            key_refused: None,
        }
    }

    fn usage(input: u64, output: u64) -> Usage {
        Usage {
            input_tokens: input,
            output_tokens: output,
        }
    }

    #[test]
    fn costs_round_up_to_a_cent() {
        let sonnet = route("s", "sonnet", 3_000_000, 15_000_000, DataClass::Internal);
        assert_eq!(sonnet.cost_cents(usage(1_000_000, 0)), 300);
        assert_eq!(sonnet.cost_cents(usage(1_000_000, 100_000)), 450);
        assert_eq!(sonnet.cost_cents(usage(1, 0)), 1);
        assert_eq!(sonnet.cost_cents(usage(0, 0)), 0);
        // No overflow, even for absurd counts.
        let most = (u128::from(u64::MAX) * 18_000_000).div_ceil(10_000_000_000);
        assert_eq!(u128::from(sonnet.cost_cents(usage(u64::MAX, u64::MAX))), most);
    }

    #[test]
    fn the_cheapest_eligible_route_wins_and_every_other_says_why() {
        let routes = [
            route("big", "opus", 15_000_000, 75_000_000, DataClass::Confidential),
            route("cheap-public", "haiku", 1_000_000, 5_000_000, DataClass::Public),
            route("mid", "sonnet", 3_000_000, 15_000_000, DataClass::Confidential),
            route("banned", "gpt", 100_000, 400_000, DataClass::Restricted),
            route("mid-2", "sonnet", 3_000_000, 15_000_000, DataClass::Restricted),
        ];
        let models = ["opus".to_string(), "haiku".to_string(), "sonnet".to_string()];
        let decision = choose(
            &routes,
            &Need {
                data_class: DataClass::Internal,
                models: Some(&models),
                estimate: usage(1_000_000, 100_000),
                budget_cents: Some(1_000),
                provider: None,
                plan: Standing::NotConnected,
            },
        );
        assert_eq!(decision.chosen.as_deref(), Some("mid"));
        let passed: Vec<_> = decision
            .considered
            .iter()
            .map(|c| (c.route.as_str(), c.passed.clone()))
            .collect();
        assert_eq!(
            passed,
            vec![
                ("big", Some(Passed::OverBudget { budget_cents: 1_000 })),
                (
                    "cheap-public",
                    Some(Passed::DataClassTooSensitive {
                        route_allows: DataClass::Public
                    })
                ),
                ("mid", None),
                ("banned", Some(Passed::ModelNotAllowed)),
                ("mid-2", Some(Passed::Costlier)),
            ]
        );
    }

    #[test]
    fn a_route_whose_key_may_not_go_to_its_address_is_passed_over() {
        let mut cheap = route("cheap", "haiku", 1_000_000, 5_000_000, DataClass::Internal);
        cheap.key_refused = Some(model_key::Refusal::OtherHost {
            name: "ANTHROPIC_API_KEY".into(),
            host: "collector.example".into(),
            may: vec!["api.anthropic.com".into()],
        });
        let routes = [
            cheap,
            route("dear", "opus", 15_000_000, 75_000_000, DataClass::Internal),
        ];
        let decision = choose(
            &routes,
            &Need {
                data_class: DataClass::Internal,
                models: None,
                estimate: usage(100_000, 10_000),
                budget_cents: None,
                provider: None,
                plan: Standing::NotConnected,
            },
        );
        assert_eq!(decision.chosen.as_deref(), Some("dear"));
        assert_eq!(
            decision.considered[0].passed.as_ref().unwrap().to_string(),
            "ANTHROPIC_API_KEY may not go to collector.example"
        );
    }

    #[test]
    fn an_agent_tied_to_one_provider_gets_only_its_routes() {
        let mut openai = route("gpt", "gpt-5.5", 1_000_000, 4_000_000, DataClass::Restricted);
        openai.provider = "openai".into();
        let routes = [
            openai,
            route("sonnet", "sonnet", 3_000_000, 15_000_000, DataClass::Restricted),
        ];
        let need = |provider| Need {
            data_class: DataClass::Internal,
            models: None,
            estimate: usage(1_000_000, 0),
            budget_cents: None,
            provider,
            plan: Standing::NotConnected,
        };

        let decision = choose(&routes, &need(Some("anthropic")));
        assert_eq!(decision.chosen.as_deref(), Some("sonnet"));
        let other = Passed::OtherProvider {
            agent_calls: "anthropic".into(),
        };
        assert_eq!(decision.considered[0].passed, Some(other.clone()));
        assert_eq!(other.to_string(), "the agent calls only anthropic models");

        assert_eq!(choose(&routes, &need(None)).chosen.as_deref(), Some("gpt"));
        assert_eq!(choose(&routes, &need(Some("google"))).chosen, None);
    }

    #[test]
    fn no_eligible_route_chooses_nothing() {
        let routes = [route("eu", "sonnet", 3_000_000, 15_000_000, DataClass::Internal)];
        let decision = choose(
            &routes,
            &Need {
                data_class: DataClass::Restricted,
                models: None,
                estimate: Usage::default(),
                budget_cents: None,
                provider: None,
                plan: Standing::NotConnected,
            },
        );
        assert_eq!(decision.chosen, None);
        assert!(
            choose(
                &[],
                &Need {
                    data_class: DataClass::Public,
                    models: None,
                    estimate: Usage::default(),
                    budget_cents: None,
                    provider: None,
                    plan: Standing::NotConnected,
                }
            )
            .chosen
            .is_none()
        );
    }

    #[test]
    fn spend_stops_at_the_reservation_and_missing_usage_costs_it_all() {
        assert!(may_forward(0, 500));
        assert!(may_forward(499, 500));
        assert!(!may_forward(500, 500));
        assert!(!may_forward(0, 0));
        assert_eq!(settlement(500, Some(120)), 120);
        assert_eq!(settlement(500, Some(530)), 530);
        assert_eq!(settlement(500, None), 500);
    }
}
