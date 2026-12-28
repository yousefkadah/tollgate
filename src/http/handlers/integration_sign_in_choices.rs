use laravel::prelude::*;

use crate::http::handlers::integration_sign_ins::{SESSION_KEY, asking};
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
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(form): Valid<Chosen>,
) -> laravel::Result<Redirect> {
    let back = Redirect::route(integrations::index, ());
    let Some((attempt, organization)) = asking(&session, &user).await? else {
        return Ok(back.with("problem", "That question isn't open any more. Connect it again."));
    };
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    Ok(match attempt.choose(&user, &organization, &form.choice).await? {
        Ok(said) => {
            session.forget(SESSION_KEY);
            back.with("status", said)
        }
        // It stays open: another one may do.
        Err(problem) => back.with("problem", problem),
    })
}
