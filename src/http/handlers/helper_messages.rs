use std::collections::BTreeMap;

use laravel::prelude::*;
use laravel::task;
use laravel::validation::invalid;
use serde_json::{Value, json};
use tollgate_core::helper::{secret_in, without_secrets};

use crate::actions::helper::{self, Question};
use crate::actions::{claude_code, guide};
use crate::models::{HelperMessage, Organization, User};

/// The most a form's errors may add to a question: that many of them, each this long.
const ERRORS: usize = 12;
const ERROR_LENGTH: usize = 300;

#[laravel::input]
#[validate(authenticated)]
pub struct AskHelper {
    #[validate(required, max_length(4000))]
    text: String,
    /// The page the person is on, and what its form said when it was refused.
    #[validate(max_length(255))]
    page: Option<String>,
    errors: Option<BTreeMap<String, String>>,
}

/// The conversation so far, and why the helper can't answer now, if it can't.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Value>> {
    let organization = organization_of(&user).await?;
    state(&organization, &user).await.map(Json)
}

/// Asks the helper. Its answer is kept with the question, and changes nothing else.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<AskHelper>,
) -> laravel::Result<Json<Value>> {
    let organization = organization_of(&user).await?;
    if let Some(kind) = secret_in(&form.text) {
        invalid!(text => format!(
            "That looks like {kind}, so it wasn't sent. Paste it into the form that asks for it instead."
        ));
    }
    let shortened = |text: &str, length: usize| -> String { without_secrets(text).chars().take(length).collect() };
    let question = Question {
        text: form
            .text
            .trim()
            .chars()
            .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
            .collect(),
        page: shortened(form.page.as_deref().unwrap_or("/dashboard"), 255),
        errors: form
            .errors
            .unwrap_or_default()
            .iter()
            .take(ERRORS)
            .map(|(field, error)| (shortened(field, 60), shortened(error, ERROR_LENGTH)))
            .collect(),
    };
    // On its own task, so closing the page can't leave an answer that was paid for unsettled.
    let answered = task::spawn(async move { helper::ask(&organization, &user, question).await }).await??;
    match answered {
        Ok(messages) => Ok(Json(json!({ "messages": shown(&messages) }))),
        Err(why) => Err(laravel::abort_with(409, why)),
    }
}

/// Starts over with an empty conversation.
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Value>> {
    let organization = organization_of(&user).await?;
    helper::start_over(&organization, &user).await?;
    state(&organization, &user).await.map(Json)
}

async fn organization_of(user: &User) -> laravel::Result<Organization> {
    guide::set_up_by(user)
        .await?
        .ok_or_else(|| laravel::abort_with(403, "The helper is for whoever sets Tollgate up."))
}

async fn state(organization: &Organization, user: &User) -> laravel::Result<Value> {
    let problem = helper::unavailable(organization, user).await?;
    let messages = helper::conversation(organization, user).await?;
    // Someone alone can ask their own Claude Code as well, or instead.
    let claude = match claude_code::helps(organization).await? {
        true => Some(json!({ "skill": claude_code::skills()?, "reading": claude_code::reading(user).await? })),
        false => None,
    };
    Ok(json!({
        "ready": problem.is_none(),
        "problem": problem,
        "claude": claude,
        "messages": shown(&messages),
    }))
}

fn shown(messages: &[HelperMessage]) -> Vec<Value> {
    messages
        .iter()
        .map(|message| {
            json!({
                "id": message.id,
                "from_person": message.from_person,
                "by_claude_code": message.by_claude_code,
                "text": message.text,
                "draft": message.draft,
                "refused": message.refused,
            })
        })
        .collect()
}
