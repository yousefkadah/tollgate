use laravel::prelude::*;

use crate::actions::connections::Question;
use crate::http::handlers::integrations;
use crate::models::{IntegrationPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct Chosen {
    /// The Jira site's address, or the organization's slug at Sentry.
    #[validate(required, max_length(2048))]
    choice: String,
}

/// Connects the one of several places the person chose.
pub async fn store(Authenticated(user): Authenticated<User>, Valid(form): Valid<Chosen>) -> laravel::Result<Redirect> {
    let back = Redirect::route(integrations::index, ());
    let Some((question, organization)) = Question::open(&user).await? else {
        return Ok(back.with("problem", "That question isn't open any more. Connect it again."));
    };
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    Ok(match question.answer(&user, &organization, &form.choice).await? {
        Ok(said) => back.with("status", said),
        // It stays open: another one may do.
        Err(problem) => back.with("problem", problem),
    })
}

/// Chooses none. What is connected stays as it is.
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    Question::forget(&user).await?;
    Ok(Redirect::route(integrations::index, ()))
}
