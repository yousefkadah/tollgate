use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{runs, wishes};
use crate::http::handlers::wish_plans::Corrected;
use crate::models::{User, Wish, WishPolicy};

/// Starts the tasks of a plan, as a person corrected them. Each is a run of theirs.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    wish: Wish,
    Valid(mut form): Valid<Corrected>,
) -> laravel::Result<Redirect> {
    let to = format!("/wishes/{}", wish.id);
    let Some(agent) = form.agent.take() else {
        invalid!(agent => "Choose who writes the changes.");
    };
    let Some(reply) = form.reply() else {
        invalid!(plan => "Read the plan before you say yes to it.");
    };
    // A page that is closed meanwhile takes nothing along.
    let begun = runs::carry_out(async move { wishes::begin(&wish, &user, reply, &agent).await });
    match begun.await {
        Err(error) if matches!(error.status().as_u16(), 409 | 422) => invalid!(plan => error.to_string()),
        begun => begun?,
    }
    Ok(Redirect::to(&to).with("status", "Started. Each change waits for your yes."))
}

/// Starts none of the tasks that wait for their turn.
pub async fn destroy(Authenticated(user): Authenticated<User>, wish: Wish) -> laravel::Result<Redirect> {
    user.authorize(WishPolicy::decide, &wish).await?;
    let to = format!("/wishes/{}", wish.id);
    runs::carry_out(async move { wishes::leave_out(&wish, None).await }).await?;
    Ok(Redirect::to(&to))
}
