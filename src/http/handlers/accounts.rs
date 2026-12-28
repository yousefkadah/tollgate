use laravel::cache;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::own_computer::{PlanUse, Window};
use tollgate_core::plan::{Standing, WEEK_DAYS};

use crate::actions::{claude_sessions, model_routes, own_computer, plans, rules};
use crate::http::handlers::chatgpt_sign_ins;
use crate::integrations::chatgpt;
use crate::models::{
    ChatgptAccount, Membership, ModelRoute, ModelRoutePolicy, Organization, Project, RuleLevel, RuleSet, RuleSetPolicy,
    User,
};

/// The person's own accounts at model providers: what each has used and may use.
pub async fn index(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let account = plans::account(user.id).await?;
    let week_used = plans::week_used(user.id).await?;
    let standing = account
        .as_ref()
        .map_or(Standing::NotConnected, |account| account.standing(week_used));
    let sign_in = chatgpt_sign_ins::under_way(&session, &user)
        .map(|attempt| json!({ "url": attempt.url(), "returns_here": attempt.returns_here() }));

    let mut places = Vec::new();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        let routes = model_routes::in_force(organization.id)
            .filter(ModelRoute::credential.eq(ModelRoute::OWN_PLAN))
            .order_by(ModelRoute::name.asc())
            .get()
            .await?;
        places.push(json!({
            "id": organization.id,
            "name": organization.name,
            "routes": routes,
            "can_add": user.can(ModelRoutePolicy::manage, &organization).await?,
            "own_computer": own_computer_rule(&organization, &user).await?,
        }));
    }
    let offers_a_route = places
        .iter()
        .any(|place| place["can_add"] == true && place["routes"].as_array().is_some_and(Vec::is_empty));
    let models = if standing == Standing::Ready && offers_a_route {
        models(user.id).await?
    } else {
        Vec::new()
    };

    let days = days(user.id).await?;
    let chatgpt = account.as_ref().map(|account| shown(account, standing, week_used));
    let claude = own_computer::account(user.id).await?.map(|account| {
        let (week, hours) = (account.used(Window::Week), account.used(Window::FiveHours));
        json!({
            "week_limit_percent": account.week_limit_percent,
            "week_used_percent": week.map(PlanUse::percent),
            "week_resets_at": week.and(account.week_resets_at),
            "five_hour_limit_percent": account.five_hour_limit_percent,
            "five_hour_used_percent": hours.map(PlanUse::percent),
            "five_hour_resets_at": hours.and(account.five_hour_resets_at),
            "reported_at": account.reported_at,
            "stopped": account.stopped(),
            "reached": account.reached().map(|reached| match reached.used.window() {
                Window::FiveHours => "five_hours",
                Window::Week => "week",
            }),
        })
    });
    // Where the rules allow it, a run can be started without the browser.
    let terminal = match places.iter().any(|place| place["own_computer"]["allowed"] == true) {
        true => Some(own_computer::typed_by(&user).await?),
        false => None,
    };
    let alone = claude_sessions::why_not(true, &user).await?.is_none();
    Ok(inertia::render(
        "Accounts/Index",
        props! { chatgpt, claude, alone, terminal, sign_in, days, models, organizations => places },
    ))
}

/// Whether some project's rules let people run Claude Code on their own computer, and the
/// organization's own rules, where a person who may propose them can allow it.
async fn own_computer_rule(organization: &Organization, user: &User) -> laravel::Result<Value> {
    let mut projects = Project::kept_of(user).await?;
    projects.retain(|project| project.organization_id == organization.id);
    let mut allowed = false;
    for project in &projects {
        let levels = rules::in_force(project).await?;
        allowed = allowed || rules::combine(&levels).is_ok_and(|rules| rules.own_computer);
    }
    let set =
        RuleSet::first_where(RuleSet::organization_id.eq(organization.id) & RuleSet::level.eq(RuleLevel::Org)).await?;
    let mut rule_set = None;
    if let Some(set) = set
        && user.can(RuleSetPolicy::propose, &set).await?
    {
        rule_set = Some(set.id);
    }
    Ok(json!({ "allowed": allowed, "rule_set": rule_set }))
}

/// What a person sees of their own account. Never a token.
fn shown(account: &ChatgptAccount, standing: Standing, week_used: u64) -> Value {
    json!({
        "email": account.email,
        "standing": match standing {
            Standing::NotConnected => "not_connected",
            Standing::SignInExpired => "sign_in_expired",
            Standing::WeekUsed => "week_used",
            Standing::Ready => "ready",
        },
        "connected_at": account.connected_at,
        "notice": account.notice,
        "week_used": week_used,
        "weekly_token_limit": account.weekly_token_limit,
    })
}

/// The tokens used of the person's plan in each of the last seven days, oldest first. Each
/// day ends at this time of day, so together they are the week that counts.
async fn days(user_id: u64) -> laravel::Result<Vec<Value>> {
    let now = laravel::now();
    let mut days = Vec::new();
    for back in (0..i64::from(WEEK_DAYS)).rev() {
        let (since, until) = (now.clone() - (back + 1).days(), now.clone() - back.days());
        let day = until.format("%Y-%m-%d");
        let tokens = plans::used_between(user_id, since, until).await?;
        days.push(json!({ "day": day, "tokens": tokens }));
    }
    Ok(days)
}

/// The models the person's plan offers, asked at most once an hour. Empty if OpenAI
/// doesn't say, and the page then asks for the name.
async fn models(user_id: u64) -> laravel::Result<Vec<chatgpt::Model>> {
    let key = format!("chatgpt-models:{user_id}");
    if let Some(models) = cache::get::<Vec<chatgpt::Model>>(&key).await? {
        return Ok(models);
    }
    let Ok(token) = plans::access_token(user_id).await? else {
        return Ok(Vec::new());
    };
    let models = chatgpt::models(&token).await;
    if !models.is_empty() {
        cache::put(&key, &models, 1.hour()).await?;
    }
    Ok(models)
}
