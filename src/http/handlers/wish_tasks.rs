use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{runs, wishes};
use crate::models::{User, Wish, WishPolicy, WishTask};

/// Has a task that didn't start try again.
pub async fn update(Authenticated(user): Authenticated<User>, wish_task: WishTask) -> laravel::Result<Redirect> {
    let wish = Wish::find_or_fail(wish_task.wish_id).await?;
    user.authorize(WishPolicy::decide, &wish).await?;
    let to = format!("/wishes/{}", wish.id);
    let started = runs::carry_out(async move { wishes::start_again(&wish, wish_task.number).await });
    match started.await {
        Err(error) if error.status().as_u16() == 409 => invalid!(task => error.to_string()),
        started => started?,
    }
    Ok(Redirect::to(&to))
}

/// Goes on without a task.
pub async fn destroy(Authenticated(user): Authenticated<User>, wish_task: WishTask) -> laravel::Result<Redirect> {
    let wish = Wish::find_or_fail(wish_task.wish_id).await?;
    user.authorize(WishPolicy::decide, &wish).await?;
    let to = format!("/wishes/{}", wish.id);
    let left_out = runs::carry_out(async move { wishes::leave_out(&wish, Some(wish_task.number)).await });
    match left_out.await {
        Err(error) if error.status().as_u16() == 409 => invalid!(task => error.to_string()),
        left_out => left_out?,
    }
    Ok(Redirect::to(&to))
}
