//! Model routes and spend. The decisions (which route, whether to forward, what to
//! charge) are the trust core's; this module keeps the books.

use laravel::db;
use laravel::model::update;
use laravel::time::Dates;
use serde_json::json;
use tollgate_core::routing::{self, Allowed, Challenge, Decision, Need, Usage};
use tollgate_core::rules::DataClass;

use crate::actions::journal;
use crate::actions::rules::Rules;
use crate::config::tollgate::Tollgate;
use crate::models::{
    AgentRun, Budget, GatewayRequest, ModelRoute, Organization, Project, ReviewerRun, RouteConsidered,
};

/// A run's route and the budget it holds.
pub struct Reservation {
    pub route: String,
    pub cents: u64,
    pub month: String,
    pub considered: Vec<RouteConsidered>,
}

/// The month budgets are kept by, in UTC.
pub fn current_month() -> String {
    laravel::now().format("%Y-%m")
}

/// Chooses the cheapest route the rules allow for a run on `project` and reserves its
/// budget. `provider` is the one provider the agent can call, if it is tied to one.
/// `Ok(None)` when the organization has no routes and the agent needs none: it then runs
/// with no network at all.
pub async fn route_and_reserve(
    project: &Project,
    rules: &Rules,
    provider: Option<&str>,
) -> laravel::Result<Option<Reservation>> {
    // A project whose class can't be read is treated as the most sensitive.
    let data_class = DataClass::parse(&project.data_class).unwrap_or(DataClass::Restricted);
    if !data_class.within(rules.max_data_class) {
        let most = rules.max_data_class.map(|class| class.to_string()).unwrap_or_default();
        return Err(laravel::abort_with(
            422,
            format!("The rules allow runs on {most} code at most, and this project is {data_class}."),
        ));
    }

    let routes = ModelRoute::query()
        .filter(ModelRoute::organization_id.eq(project.organization_id))
        .order_by(ModelRoute::name.asc())
        .get()
        .await?;
    if routes.is_empty() {
        return match provider {
            Some(provider) => Err(laravel::abort_with(
                422,
                format!("This agent calls {provider} models, and the organization has no model route."),
            )),
            None => Ok(None),
        };
    }

    let config = laravel::config().section::<Tollgate>().clone();
    let core: Vec<_> = routes.iter().map(ModelRoute::core).collect();
    let decision = routing::choose(&core, &need(data_class, rules, provider, &config));
    let considered = considered(&decision);
    let Some(route) = decision.chosen else {
        let reasons: Vec<String> = considered
            .iter()
            .map(|c| format!("{}: {}", c.route, c.passed.as_deref().unwrap_or_default()))
            .collect();
        return Err(laravel::abort_with(
            422,
            format!("No model route is allowed for this run ({}).", reasons.join("; ")),
        ));
    };

    let cents = rules.budget_cents.unwrap_or(config.run_reservation_cents);
    let month = current_month();
    reserve(project.organization_id, &month, cents).await?;
    Ok(Some(Reservation {
        route,
        cents,
        month,
        considered,
    }))
}

/// The route a challenger drawn for a run on `project` runs on, with how every route
/// fared, or why it can't run. `provider` is the one provider the challenger's agent
/// calls, if it is tied to one, and `sandbox` the run's, unless a worker's is checked as
/// it takes the job. The run's budget was reserved already, and is the same either way.
pub async fn challenger_route(
    project: &Project,
    rules: &Rules,
    challenge: &Challenge<'_>,
    provider: Option<&str>,
    sandbox: Option<&str>,
) -> laravel::Result<Result<(Option<String>, Vec<RouteConsidered>), String>> {
    let data_class = DataClass::parse(&project.data_class).unwrap_or(DataClass::Restricted);
    let routes = ModelRoute::query()
        .filter(ModelRoute::organization_id.eq(project.organization_id))
        .order_by(ModelRoute::name.asc())
        .get()
        .await?;
    let core: Vec<_> = routes.iter().map(ModelRoute::core).collect();
    let config = laravel::config().section::<Tollgate>().clone();
    let allowed = Allowed {
        agents: rules.agents.as_deref(),
        sandbox,
        sandboxes: rules.sandboxes.as_deref(),
    };
    Ok(
        match routing::challenge(challenge, &core, &need(data_class, rules, provider, &config), &allowed) {
            Ok(decision) => Ok((decision.chosen.clone(), considered(&decision))),
            Err(refused) => Err(refused.to_string()),
        },
    )
}

/// What a run under `rules` needs from a route.
fn need<'a>(data_class: DataClass, rules: &'a Rules, provider: Option<&'a str>, config: &Tollgate) -> Need<'a> {
    Need {
        data_class,
        models: rules.models.as_deref(),
        estimate: Usage {
            input_tokens: config.route_estimate_input_tokens,
            output_tokens: config.route_estimate_output_tokens,
        },
        budget_cents: rules.budget_cents,
        provider,
    }
}

/// How each route fared, as the run page shows it.
fn considered(decision: &Decision) -> Vec<RouteConsidered> {
    decision
        .considered
        .iter()
        .map(|c| RouteConsidered {
            route: c.route.clone(),
            estimate_cents: c.estimate_cents,
            passed: c.passed.as_ref().map(ToString::to_string),
        })
        .collect()
}

/// Reserves `cents` from the organization's budget for `month`, in one conditional
/// `UPDATE`: the row changes only if spend plus reservations, this one included, stay
/// within the limit, so two runs can't both take the last of it.
pub async fn reserve(organization_id: u64, month: &str, cents: u64) -> laravel::Result<()> {
    let budget = budget_for(organization_id, month).await?;
    let amount = i64::try_from(cents).unwrap_or(i64::MAX);
    let reserved = update!(Budget::query().filter(
        Budget::id.eq(budget.id)
            & db::raw!("(limit_cents IS NULL OR spent_cents + reserved_cents + {amount} <= limit_cents)")
    ) {
        reserved_cents += amount,
    })
    .await?;
    if reserved == 0 {
        return Err(laravel::abort_with(
            422,
            "The organization's model budget for this month can't cover another run.",
        ));
    }
    Ok(())
}

/// Gives back a reservation that was never used.
pub async fn release(organization_id: u64, month: &str, cents: u64) -> laravel::Result<()> {
    let amount = i64::try_from(cents).unwrap_or(i64::MAX);
    update!(Budget::query().filter(Budget::organization_id.eq(organization_id) & Budget::month.eq(month)) {
        reserved_cents -= amount,
    })
    .await?;
    Ok(())
}

async fn budget_for(organization_id: u64, month: &str) -> laravel::Result<Budget> {
    let organization = Organization::find_or_fail(organization_id).await?;
    let now = laravel::now();
    // Concurrent runs may both open the month; the second insert is skipped.
    db::table("budgets")
        .insert_or_ignore([db::values! {
            organization_id: organization_id,
            month: month,
            limit_cents: organization.monthly_budget_cents,
            created_at: now.clone(),
            updated_at: now,
        }])
        .await?;
    Budget::first_where(Budget::organization_id.eq(organization_id) & Budget::month.eq(month))
        .await?
        .ok_or_else(|| laravel::Error::msg("the month's budget could not be opened"))
}

/// What the gateway has metered for a run's agent, to settle it: the sum of every
/// forwarded request's cost, or `None` if any one's usage is unknown, including a
/// request still in flight.
pub async fn metered_cents(run_id: u64) -> laravel::Result<Option<u64>> {
    Ok(total(&forwarded(run_id, None).await?))
}

/// What a run's agent, or the reviewer `reviewer`, has spent so far, to decide whether
/// the gateway forwards another request. Requests in flight aren't counted yet, so an
/// agent's parallel calls aren't refused for each other; `None` if a finished request's
/// usage is unknown.
pub async fn spent_cents(run_id: u64, reviewer: Option<u64>) -> laravel::Result<Option<u64>> {
    let finished: Vec<_> = forwarded(run_id, reviewer)
        .await?
        .into_iter()
        .filter(|request| request.status != GatewayRequest::IN_FLIGHT)
        .collect();
    Ok(total(&finished))
}

/// The requests forwarded for a run's agent, or for one of its reviewers.
async fn forwarded(run_id: u64, reviewer: Option<u64>) -> laravel::Result<Vec<GatewayRequest>> {
    let sent = GatewayRequest::agent_run_id.eq(run_id) & GatewayRequest::refused.is_null();
    let by = match reviewer {
        Some(id) => sent & GatewayRequest::reviewer_run_id.eq(id),
        None => sent & GatewayRequest::reviewer_run_id.is_null(),
    };
    GatewayRequest::query().filter(by).get().await
}

/// The tokens a run's agent's forwarded requests used, as far as they were reported.
pub async fn usage(run_id: u64) -> laravel::Result<(u64, u64)> {
    let count = |n: Option<i64>| n.and_then(|n| u64::try_from(n).ok()).unwrap_or(0);
    Ok(forwarded(run_id, None)
        .await?
        .iter()
        .fold((0, 0), |(input, output), request| {
            (
                input + count(request.input_tokens),
                output + count(request.output_tokens),
            )
        }))
}

fn total(requests: &[GatewayRequest]) -> Option<u64> {
    requests.iter().try_fold(0u64, |total, request| {
        let cost = u64::try_from(request.cost_cents?).ok()?;
        Some(total.saturating_add(cost))
    })
}

/// Settles a run's reservation once: charges what the gateway metered, or all of it if
/// usage is missing, and releases the rest. Revokes the run's gateway token first, so
/// nothing more can be spent. Safe to call more than once.
pub async fn settle(run: &AgentRun) -> laravel::Result<()> {
    let claimed = update!(AgentRun::query().filter(AgentRun::id.eq(run.id) & AgentRun::settled_at.is_null()) {
        settled_at: laravel::now(),
        gateway_token_hash: None::<String>,
    })
    .await?;
    let Some(month) = &run.budget_month else { return Ok(()) };
    if claimed == 0 {
        return Ok(());
    }
    let reserved = u64::try_from(run.budget_reserved_cents).unwrap_or_default();
    let metered = metered_cents(run.id).await?;
    let charged = routing::settlement(reserved, metered);
    let project = Project::find_or_fail(run.project_id).await?;
    let (reserved_i, charged_i) = (
        i64::try_from(reserved).unwrap_or(i64::MAX),
        i64::try_from(charged).unwrap_or(i64::MAX),
    );
    update!(Budget::query().filter(Budget::organization_id.eq(project.organization_id) & Budget::month.eq(month)) {
        reserved_cents -= reserved_i,
        spent_cents += charged_i,
    })
    .await?;
    update!(AgentRun::query().filter(AgentRun::id.eq(run.id)) {
        budget_spent_cents: charged_i,
    })
    .await?;
    journal::record(
        run,
        "budget.settled",
        json!({ "reserved_cents": reserved, "charged_cents": charged, "metered": metered.is_some() }),
    )
    .await?;
    Ok(())
}

/// Settles a reviewer's reservation once, as [`settle`] does a run's agent's. Revokes its
/// gateway token first. Safe to call more than once.
pub async fn settle_reviewer(run: &AgentRun, reviewer: &ReviewerRun) -> laravel::Result<()> {
    let claimed =
        update!(ReviewerRun::query().filter(ReviewerRun::id.eq(reviewer.id) & ReviewerRun::settled_at.is_null()) {
            settled_at: laravel::now(),
            gateway_token_hash: None::<String>,
        })
        .await?;
    let Some(month) = &reviewer.budget_month else {
        return Ok(());
    };
    if claimed == 0 {
        return Ok(());
    }
    let reserved = u64::try_from(reviewer.budget_reserved_cents).unwrap_or_default();
    let metered = total(&forwarded(run.id, Some(reviewer.id)).await?);
    let charged = routing::settlement(reserved, metered);
    let project = Project::find_or_fail(run.project_id).await?;
    let (reserved_i, charged_i) = (
        i64::try_from(reserved).unwrap_or(i64::MAX),
        i64::try_from(charged).unwrap_or(i64::MAX),
    );
    update!(Budget::query().filter(Budget::organization_id.eq(project.organization_id) & Budget::month.eq(month)) {
        reserved_cents -= reserved_i,
        spent_cents += charged_i,
    })
    .await?;
    update!(ReviewerRun::query().filter(ReviewerRun::id.eq(reviewer.id)) {
        budget_spent_cents: charged_i,
    })
    .await?;
    journal::record(
        run,
        "budget.settled",
        json!({
            "reviewer": reviewer.name,
            "reserved_cents": reserved,
            "charged_cents": charged,
            "metered": metered.is_some(),
        }),
    )
    .await?;
    Ok(())
}

/// Settles every reviewer of `run` not settled yet, so a run that ends holds nothing.
pub async fn settle_reviewers(run: &AgentRun) -> laravel::Result<()> {
    let open = ReviewerRun::query()
        .filter(ReviewerRun::agent_run_id.eq(run.id) & ReviewerRun::settled_at.is_null())
        .get()
        .await?;
    for reviewer in open {
        settle_reviewer(run, &reviewer).await?;
    }
    Ok(())
}
