use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;

use crate::actions::{doors, microsoft};
use crate::http::handlers::door_sessions;
use crate::integrations::microsoft as service;
use crate::models::{Door, User};

/// The longest answer read. Microsoft's own are a few thousand characters.
const LONGEST_ANSWER: usize = 20_000;

/// How many answers one address may bring in a minute. A whole office can share one.
const ANSWERS_A_MINUTE: u32 = 120;

/// What Microsoft's page posts.
#[laravel::input]
#[validate(anyone)]
pub struct Posted {
    id_token: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// Takes Microsoft's answer. It comes from another site, so this request has no session and says
/// nothing about whose browser it is. The page it leads to finds out.
pub async fn store(form: ValidRequest<Posted>) -> laravel::Result<Redirect> {
    // `Throttle` asks who is logged in, which nobody can say here.
    let from = format!("microsoft:{}", form.request().ip());
    if rate_limit::attempt(&from, Limit::per_minute(ANSWERS_A_MINUTE))
        .await?
        .is_err()
    {
        return Err(laravel::abort(429));
    }
    let company = doors::setup(Door::Microsoft).await?.company().or_abort(404)?;
    let said = match (&form.id_token, &form.error) {
        (Some(token), None) if token.len() <= LONGEST_ANSWER => match service::read(&company, token).await {
            Ok(Some(said)) => Ok(said),
            Ok(None) => Err("That answer wasn't signed by your company's Microsoft.".to_string()),
            Err(error) => {
                tracing::warn!(%error, "Microsoft's keys could not be read");
                Err("Microsoft didn't answer when its signature was checked. Try again.".to_string())
            }
        },
        (_, error) => Err(service::problem(
            error.as_deref().unwrap_or_default(),
            form.error_description.as_deref().unwrap_or_default(),
        )),
    };
    let state: String = form.state.clone().unwrap_or_default().chars().take(100).collect();
    let key = microsoft::put_away(&state, said).await?;
    Ok(redirect!(show, &key))
}

/// Finishes the sign-in this browser began, with the answer that was put away for it.
pub async fn show(auth: Auth<User>, session: Session, Params(key): Params<String>) -> laravel::Result<Redirect> {
    let answered = microsoft::take(&key).await?;
    let Some(attempt) = doors::attempt(&session, Door::Microsoft) else {
        return door_sessions::nothing_under_way();
    };
    let app = doors::app_of(&attempt).await?;
    let came = match (&app, answered) {
        (Some(app), Some(answered)) => microsoft::accept(app, &attempt, answered),
        _ => Err("Microsoft's answer was used already. Start again.".to_string()),
    };
    door_sessions::finish(&auth, &session, &attempt, app, came).await
}
