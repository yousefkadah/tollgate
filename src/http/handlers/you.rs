use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::people::LONGEST_TOKEN_DAYS;

use crate::actions::tokens::{self, USUAL_DAYS};
use crate::actions::{microsoft, second_step};
use crate::models::{ApiToken, Membership, Organization, User};

/// What someone keeps for themselves: how they sign in, and their API tokens.
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let session = request.session()?;
    let mut belongs = Vec::new();
    let mut starts_runs = false;
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        starts_runs |= membership.role.starts_runs();
        belongs.push(json!({ "id": organization.id, "name": organization.name, "role": membership.role }));
    }
    let mine: Vec<Value> = ApiToken::query()
        .filter(ApiToken::user_id.eq(user.id))
        .latest(ApiToken::id)
        .get()
        .await?
        .into_iter()
        .map(|token| json!({ "token": token, "works": tokens::holds(&token, &user) }))
        .collect();
    let company = match microsoft::on().await? {
        Some(setup) if belongs.iter().any(|one| one["id"] == setup.organization_id) => Some(json!({
            "yours": user.by_microsoft(),
            // Who they showed themselves to be there a moment ago, to say that it is them.
            "proven": microsoft::proven(session, &user)
                .filter(|_| !user.vouched_for())
                .map(|who| json!({ "name": who.name, "email": who.email })),
            "refused": microsoft::may_connect(&setup, &user, None)
                .await?
                .err()
                .filter(|_| !user.vouched_for())
                .map(|refused| refused.to_string()),
        })),
        _ => None,
    };
    // The app to pair, between asking for a key and proving that the app has it.
    let pairing = match (&user.second_step_key, second_step::on(&user)) {
        (Some(key), false) => Some(json!({ "key": **key, "address": second_step::address(&user, key) })),
        _ => None,
    };
    Ok(inertia::render(
        "You/Index",
        props! {
            belongs,
            tokens => mine,
            startsRuns => starts_runs,
            // Both are shown on the one page after they were made.
            newToken => session.get::<Value>("new_token"),
            spareCodes => session.get::<Vec<String>>("spare_codes"),
            pairing,
            twoSteps => second_step::on(&user).then(|| json!({
                "since": user.second_step_at,
                "spare": user.spare_codes.as_ref().map_or(0, |codes| codes.0.len()),
            })),
            signsInElsewhere => user.vouched_for(),
            microsoft => company,
            hasPassword => user.password.is_some(),
            usualDays => USUAL_DAYS,
            longestDays => LONGEST_TOKEN_DAYS,
        },
    ))
}
