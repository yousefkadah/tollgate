use laravel::prelude::*;

use crate::actions::microsoft;
use crate::models::{MicrosoftSignIn, MicrosoftSignInPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct Agree {
    /// Which app they read about, as the page got it.
    #[validate(required, max_length(100))]
    stamp: String,
}

/// A second person agrees to the app at Microsoft that lets people in.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    microsoft_sign_in: MicrosoftSignIn,
    Valid(form): Valid<Agree>,
) -> laravel::Result<Redirect> {
    user.authorize(MicrosoftSignInPolicy::approve, &microsoft_sign_in)
        .await?;
    Ok(match microsoft::agree(&microsoft_sign_in, &form.stamp, &user).await? {
        Ok(()) => Redirect::back().with("status", "Agreed. People sign in with Microsoft through this app now."),
        Err(problem) => Redirect::back().with("problem", problem),
    })
}

/// Turns the app down, or takes back what one asked for oneself.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    microsoft_sign_in: MicrosoftSignIn,
) -> laravel::Result<Redirect> {
    user.authorize(MicrosoftSignInPolicy::decline, &microsoft_sign_in)
        .await?;
    microsoft::decline(&microsoft_sign_in, &user).await?;
    Ok(Redirect::back().with("status", "Turned down. Nothing changed."))
}
