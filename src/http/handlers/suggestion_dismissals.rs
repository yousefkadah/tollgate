use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::studies;
use crate::models::{StudyKind, Suggestion, SuggestionPolicy, User};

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
    let (kind, status) = match suggestion.point {
        None => (StudyKind::Structure, "Turned down. The next study is told."),
        Some(_) => (StudyKind::Security, "Set aside. The next check-up is told."),
    };
    studies::turn_down(suggestion, (!reason.is_empty()).then(|| reason.to_string()), &user).await?;
    Ok(Redirect::to(studies::page(kind).1).with("status", status))
}
