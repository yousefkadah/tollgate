use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;
use tollgate_core::people::LONGEST_TOKEN_DAYS;

use crate::actions::tokens;
use crate::http::handlers::you;
use crate::models::{ApiToken, ApiTokenPolicy, Scope, User};

#[laravel::input]
#[validate(authenticated)]
pub struct MakeToken {
    #[validate(required, max_length(100))]
    name: String,
    /// Whether it starts runs too. Every token may read them.
    #[serde(default)]
    starts_runs: bool,
    #[validate(required)]
    days: u64,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<MakeToken>,
) -> laravel::Result<Redirect> {
    if form.days == 0 || form.days > LONGEST_TOKEN_DAYS {
        invalid!(days => format!("Between 1 and {LONGEST_TOKEN_DAYS} days."));
    }
    let mut scopes = vec![Scope::ReadRuns];
    if form.starts_runs {
        scopes.push(Scope::SubmitRuns);
    }
    let (token, plain) = tokens::issue(&user, form.name.trim(), scopes, form.days).await?;
    Ok(redirect!(you::index).with(
        "new_token",
        json!({ "id": token.id, "name": token.name, "token": plain, "until": token.expires_at }),
    ))
}

/// Cancels a token at once: one's own, or one of someone whose organization one manages.
pub async fn destroy(Authenticated(user): Authenticated<User>, api_token: ApiToken) -> laravel::Result<Redirect> {
    user.authorize(ApiTokenPolicy::cancel, &api_token).await?;
    let name = api_token.name.clone();
    tokens::cancel(api_token, &user).await?;
    Ok(Redirect::back().with("status", format!("The token {name} is cancelled. It stopped working.")))
}
