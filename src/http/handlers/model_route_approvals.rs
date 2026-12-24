use laravel::prelude::*;

use crate::actions::model_routes;
use crate::models::{ModelRoute, ModelRoutePolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct Agree {
    /// The values they read, as the page got them.
    #[validate(required, max_length(64))]
    stamp: String,
}

/// A second person agrees to where a route sends code.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    model_route: ModelRoute,
    Valid(form): Valid<Agree>,
) -> laravel::Result<Redirect> {
    user.authorize(ModelRoutePolicy::approve, &model_route).await?;
    Ok(match model_routes::approve(&model_route, &form.stamp, &user).await? {
        Ok(()) => Redirect::back().with("status", format!("Approved. {} is in force.", model_route.name)),
        Err(problem) => Redirect::back().with("problem", problem),
    })
}

/// Turns down what was asked, or takes back what one asked for oneself.
pub async fn destroy(Authenticated(user): Authenticated<User>, model_route: ModelRoute) -> laravel::Result<Redirect> {
    user.authorize(ModelRoutePolicy::decline, &model_route).await?;
    model_routes::decline(&model_route, &user).await?;
    Ok(Redirect::back().with("status", "Turned down. Nothing changed."))
}
