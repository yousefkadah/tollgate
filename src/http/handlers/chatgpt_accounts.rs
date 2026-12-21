use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::plans;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct SaveLimit {
    /// Millions of tokens Tollgate may use in seven days; empty for no limit.
    weekly_millions: Option<f64>,
}

/// Sets how much of their plan a person lets Tollgate use in a week.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveLimit>,
) -> laravel::Result<Redirect> {
    let mut account = plans::account(user.id).await?.or_abort(404)?;
    let limit = match form.weekly_millions {
        None => None,
        Some(millions) if millions.is_finite() && (0.0..=1_000_000.0).contains(&millions) => {
            Some((millions * 1_000_000.0).round() as i64)
        }
        Some(_) => invalid!(weekly_millions => "Use millions of tokens, zero or more. Leave it empty for no limit."),
    };
    update!(account {
        weekly_token_limit: limit
    })
    .await?;
    Ok(Redirect::back().with("status", "Weekly limit saved."))
}

/// Disconnects the person's plan and deletes its tokens.
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    let account = plans::account(user.id).await?.or_abort(404)?;
    let status = if plans::disconnect(account).await? {
        "ChatGPT is disconnected and its tokens are deleted."
    } else {
        "Tollgate deleted its tokens, but OpenAI did not confirm the sign-in ended. Remove Tollgate in ChatGPT's settings to be sure."
    };
    Ok(Redirect::back().with("status", status))
}
