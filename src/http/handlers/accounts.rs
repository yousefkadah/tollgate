use laravel::cache;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::plan::{Standing, WEEK_DAYS};

use crate::actions::plans;
use crate::http::handlers::chatgpt_sign_ins;
use crate::integrations::chatgpt;
use crate::models::{ChatgptAccount, GatewayRequest, Membership, ModelRoute, ModelRoutePolicy, Organization, User};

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
        let routes = ModelRoute::query()
            .filter(ModelRoute::organization_id.eq(organization.id) & ModelRoute::credential.eq(ModelRoute::OWN_PLAN))
            .order_by(ModelRoute::name.asc())
            .get()
            .await?;
        places.push(json!({
            "id": organization.id,
            "name": organization.name,
            "routes": routes,
            "can_add": user.can(ModelRoutePolicy::manage, &organization).await?,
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
    Ok(inertia::render(
        "Accounts/Index",
        props! { chatgpt, sign_in, days, models, organizations => places },
    ))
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
        let tokens: Option<i64> = GatewayRequest::query()
            .filter(
                GatewayRequest::plan_user_id.eq(user_id)
                    & GatewayRequest::created_at.gt(since)
                    & GatewayRequest::created_at.le(until.clone()),
            )
            .sum(GatewayRequest::plan_tokens)
            .await?;
        days.push(json!({ "day": until.format("%Y-%m-%d"), "tokens": tokens.unwrap_or(0) }));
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
