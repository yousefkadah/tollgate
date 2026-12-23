use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::json;
use tollgate_core::model_key::Refusal;
use tollgate_core::plan;
use tollgate_core::rules::DataClass;

use crate::actions::budgets::current_month;
use crate::models::{
    Budget, Membership, ModelProvider, ModelRoute, ModelRoutePolicy, Organization, User, key_in, model_keys,
};

#[laravel::input]
#[validate(authenticated)]
pub struct SaveRoute {
    #[validate(required)]
    organization_id: u64,
    #[validate(required, max_length(64))]
    name: String,
    #[validate(required)]
    provider: ModelProvider,
    #[validate(required, max_length(128))]
    model: String,
    /// Not asked for on a route people's own plans pay for: those only reach OpenAI.
    #[validate(max_length(2048))]
    base_url: Option<String>,
    /// Dollars per million tokens, as providers publish them.
    input_dollars: Option<f64>,
    output_dollars: Option<f64>,
    #[validate(required, max_length(16))]
    max_data_class: String,
    /// `env:` and a variable, or `plan:chatgpt` for people's own plans.
    #[validate(required, max_length(128))]
    credential: String,
    /// The most a run may use of a person's own plan, in millions of tokens.
    run_millions: Option<f64>,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let mut organizations = Vec::new();
    let mut routes = Vec::new();
    let mut budgets = Vec::new();
    let month = current_month();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        if !user.can(ModelRoutePolicy::manage, &organization).await? {
            continue;
        }
        routes.extend(
            ModelRoute::query()
                .filter(ModelRoute::organization_id.eq(organization.id))
                .order_by(ModelRoute::name.asc())
                .get()
                .await?
                .into_iter()
                .map(|route| {
                    let configured = route.on_own_plan() || route.api_key().is_ok();
                    let refused = route.key_refused().map(|why| why.to_string());
                    json!({ "route": route, "credential_set": configured, "key_refused": refused })
                }),
        );
        let budget =
            Budget::first_where(Budget::organization_id.eq(organization.id) & Budget::month.eq(&month)).await?;
        budgets.push(json!({
            "organization_id": organization.id,
            "month": month,
            "limit_cents": organization.monthly_budget_cents,
            "reserved_cents": budget.as_ref().map_or(0, |b| b.reserved_cents),
            "spent_cents": budget.as_ref().map_or(0, |b| b.spent_cents),
        }));
        organizations.push(organization);
    }
    let keys = if organizations.is_empty() { Vec::new() } else { keys() };
    Ok(inertia::render(
        "Routes/Index",
        props! { organizations, routes, budgets, keys },
    ))
}

/// The keys a route may use on this server.
#[derive(Serialize)]
struct Key {
    name: String,
    /// The only servers it goes to.
    hosts: Vec<String>,
    set: bool,
}

fn keys() -> Vec<Key> {
    let mut keys: Vec<Key> = Vec::new();
    for (name, host) in model_keys().pairs() {
        match keys.iter_mut().find(|key| key.name == *name) {
            Some(key) => key.hosts.push(host.clone()),
            None => keys.push(Key {
                name: name.clone(),
                hosts: vec![host.clone()],
                set: key_in(name).is_some(),
            }),
        }
    }
    keys
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveRoute>,
) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(form.organization_id).await?;
    user.authorize(ModelRoutePolicy::manage, &organization).await?;
    let own_plan = form.credential == ModelRoute::OWN_PLAN;
    if own_plan && form.provider != ModelProvider::Openai {
        invalid!(credential => "Only OpenAI lets people use their own plan in a tool like Tollgate.");
    }
    let base_url = if own_plan {
        plan::UPSTREAM.to_string()
    } else {
        form.base_url.clone().unwrap_or_default()
    };
    if DataClass::parse(&form.max_data_class).is_none() {
        invalid!(max_data_class => "Use public, internal, confidential or restricted.");
    }
    if !form.provider.api().accepts_model(&form.model) {
        invalid!(model => "Use the model's ID as the provider names it, like gemini-2.5-pro.");
    }
    if !own_plan && let Err(refusal) = model_keys().variable(&form.credential, &base_url) {
        match refusal {
            Refusal::NotAnAddress | Refusal::OtherHost { .. } => invalid!(base_url => refusal.to_string()),
            _ => invalid!(credential => refusal.to_string()),
        }
    }
    let millionths = |amount: Option<f64>| {
        amount
            .filter(|amount| amount.is_finite() && *amount >= 0.0)
            .map(|amount| (amount * 1_000_000.0).round() as i64)
    };
    // A plan has no price per call, so tokens limit it instead.
    let run_token_limit = own_plan.then(|| millionths(form.run_millions)).flatten();
    if own_plan && run_token_limit.is_none_or(|limit| limit == 0) {
        invalid!(run_millions => "Set the most tokens one run may use, in millions.");
    }
    let (input_dollars, output_dollars) = if own_plan {
        (Some(0.0), Some(0.0))
    } else {
        (form.input_dollars, form.output_dollars)
    };
    let (Some(input_price), Some(output_price)) = (millionths(input_dollars), millionths(output_dollars)) else {
        invalid!(input_dollars => "Prices are dollars per million tokens, zero or more.");
    };

    let existing =
        ModelRoute::first_where(ModelRoute::organization_id.eq(organization.id) & ModelRoute::name.eq(&form.name))
            .await?;
    match existing {
        Some(mut route) => {
            update!(route {
                provider: form.provider,
                model: &form.model,
                base_url: &base_url,
                input_price,
                output_price,
                max_data_class: &form.max_data_class,
                credential: &form.credential,
                run_token_limit,
            })
            .await?;
        }
        None => {
            create!(ModelRoute {
                organization_id: organization.id,
                name: &form.name,
                provider: form.provider,
                model: &form.model,
                base_url: &base_url,
                input_price,
                output_price,
                max_data_class: &form.max_data_class,
                credential: &form.credential,
                run_token_limit,
            })
            .await?;
        }
    }
    Ok(Redirect::back().with("status", "Route saved."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, model_route: ModelRoute) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(model_route.organization_id).await?;
    user.authorize(ModelRoutePolicy::manage, &organization).await?;
    model_route.delete().await?;
    Ok(Redirect::back().with(
        "status",
        "Route removed. Runs already routed to it can't reach a model.",
    ))
}
