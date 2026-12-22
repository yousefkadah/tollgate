use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::studies;
use crate::models::{Suggestion, SuggestionPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct TurnDown {
    #[validate(max_length(200))]
    reason: Option<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    suggestion: Suggestion,
    Valid(form): Valid<TurnDown>,
) -> laravel::Result<Redirect> {
    user.authorize(SuggestionPolicy::decide, &suggestion).await?;
    // The next study is told it as it is, so it may hold nothing a reader wouldn't see.
    let reason = tollgate_core::ticket::inspect(form.reason.as_deref().unwrap_or_default());
    if reason.has_hidden() || reason.visible.chars().any(char::is_control) {
        invalid!(reason => "Write it in plain words, on one line.");
    }
    let reason = reason.visible.trim();
    studies::turn_down(suggestion, (!reason.is_empty()).then(|| reason.to_string()), &user).await?;
    Ok(Redirect::to("/structure").with("status", "Turned down. The next study is told."))
}
