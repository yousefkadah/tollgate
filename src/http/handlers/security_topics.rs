use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::{Value, json};
use tollgate_core::security::found_in_task;

use crate::actions::runs::LONGEST_TASK;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct Text {
    text: Option<String>,
}

/// The security lists a task touches by its words, while a person writes it. It arrives as a
/// body, since addresses end up in logs.
pub async fn store(_: Authenticated<User>, Valid(form): Valid<Text>) -> laravel::Result<Json<Value>> {
    let text = form.text.unwrap_or_default();
    if text.chars().count() > LONGEST_TASK {
        invalid!(text => "This text is longer than a task may be.");
    }
    let topics: Vec<Value> = found_in_task(&text)
        .into_iter()
        .map(|found| json!({ "key": found.topic, "word": found.word }))
        .collect();
    Ok(Json(json!({ "topics": topics })))
}
