use laravel::prelude::*;

use crate::actions::doors;
use crate::models::{SignInApp, SignInAppPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct Agree {
    /// Which app they read about, as the page got it.
    #[validate(required, max_length(150))]
    stamp: String,
}

/// A second person agrees to the app that lets people in.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    sign_in_app: SignInApp,
    Valid(form): Valid<Agree>,
) -> laravel::Result<Redirect> {
    user.authorize(SignInAppPolicy::approve, &sign_in_app).await?;
    let agreed = format!(
        "Agreed. People sign in with {} through this app now.",
        sign_in_app.door.label()
    );
    Ok(match doors::agree(&sign_in_app, &form.stamp, &user).await? {
        Ok(()) => Redirect::back().with("status", agreed),
        Err(problem) => Redirect::back().with("problem", problem),
    })
}

/// Turns the app down, or takes back what one asked for oneself.
pub async fn destroy(Authenticated(user): Authenticated<User>, sign_in_app: SignInApp) -> laravel::Result<Redirect> {
    user.authorize(SignInAppPolicy::decline, &sign_in_app).await?;
    doors::decline(&sign_in_app, &user).await?;
    Ok(Redirect::back().with("status", "Turned down. Nothing changed."))
}
