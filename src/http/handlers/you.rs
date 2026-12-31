use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::people::LONGEST_TOKEN_DAYS;

use crate::actions::tokens::{self, USUAL_DAYS};
use crate::actions::{doors, second_step};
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
    let mut ways = Vec::new();
    for app in doors::all_open().await? {
        // Someone comes in one way only.
        let theirs = user.door().is_none_or(|door| door == app.door);
        if !theirs || !belongs.iter().any(|one| one["id"] == app.organization_id) {
            continue;
        }
        let refused = doors::may_connect(&app, &user, None).await?.err();
        ways.push(json!({
            "door": app.door,
            "yours": user.door().is_some(),
            // Who they showed themselves to be there a moment ago, to say that it is them.
            "proven": doors::proven(session, &user, app.door)
                .filter(|_| !user.vouched_for())
                .map(|who| who.shown()),
            "refused": refused.filter(|_| !user.vouched_for()).map(|refused| refused.to_string()),
        }));
    }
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
            doors => ways,
            hasPassword => user.password.is_some(),
            usualDays => USUAL_DAYS,
            longestDays => LONGEST_TOKEN_DAYS,
        },
    ))
}
