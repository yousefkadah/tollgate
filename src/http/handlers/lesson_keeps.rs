use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::lessons;
use crate::models::{Lesson, LessonPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct KeepLesson {
    /// What agents are told, if it isn't what the lesson says now.
    #[validate(max_length(1000))]
    text: Option<String>,
    #[validate(max_length(1000))]
    path: Option<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    lesson: Lesson,
    Valid(form): Valid<KeepLesson>,
) -> laravel::Result<Redirect> {
    user.authorize(LessonPolicy::decide, &lesson).await?;
    let (text, path) = match &form.text {
        Some(text) => (text.as_str(), form.path.as_deref()),
        None => (lesson.text.as_str(), lesson.path.as_deref()),
    };
    match lessons::keep(&lesson, &user, text, path).await {
        Err(error) if error.status().as_u16() == 422 => invalid!(text => error.to_string()),
        kept => kept?,
    }
    Ok(Redirect::back().with("status", "Kept. The next run is told."))
}
