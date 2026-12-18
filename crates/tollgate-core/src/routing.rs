//! Choosing a model route, and what a run may spend.
//!
//! A route is one way to reach one model: a provider, a model name, prices, and the most
//! sensitive data class it may see. Routing picks the cheapest route the rules allow for
//! a run and records why every other route was passed over. Prices are in micro-dollars
//! per million tokens, so a model at $3 per million input tokens has an input price of
//! 3,000,000. Budgets are in cents, and costs round up to the next cent.

use std::fmt;

use crate::rules::DataClass;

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
    /// What `usage` costs on this route, in cents, rounded up.
    pub fn cost_cents(&self, usage: Usage) -> u64 {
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
            } else {
                need.budget_cents
                    .filter(|budget| estimate_cents > *budget)
                    .map(|budget_cents| Passed::OverBudget { budget_cents })
            };
            Considered {
                route: route.name.clone(),
                estimate_cents,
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
