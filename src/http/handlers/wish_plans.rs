use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::runs;
use crate::actions::wishes::{self, Reply};
use crate::http::handlers::wishes::readable;
use crate::models::{Corrections, User, Wish, WishPolicy};

/// What a person corrects of a plan.
#[laravel::input]
#[validate(authorize(WishPolicy::decide, route))]
pub struct Corrected {
    /// Which plan they read, if there is one.
    #[validate(max_length(64))]
    plan: Option<String>,
    /// An answer to each question, empty where the agent's own holds.
    #[serde(default)]
    #[validate(max_items(5), each(max_length(300)))]
    answers: Vec<Option<String>>,
    /// The tasks they took out, and the pieces for later they want now, by number from 1.
    #[serde(default)]
    without: Vec<usize>,
    #[serde(default)]
    added: Vec<usize>,
    #[validate(max_length(4000))]
    note: Option<String>,
    /// What the agent misses, for a plan that is made again.
    #[serde(default)]
    files: Vec<UploadedFile>,
    /// Who writes the changes, once the tasks start.
    #[validate(max_length(64))]
    pub(super) agent: Option<String>,
}

impl Corrected {
    pub(super) fn reply(self) -> Option<Reply> {
        Some(Reply {
            plan: self.plan?,
            chosen: Corrections {
                answers: self.answers.into_iter().map(Option::unwrap_or_default).collect(),
                without: self.without,
                added: self.added,
                note: self.note.filter(|note| !note.trim().is_empty()),
            },
        })
    }
}

/// Has the plan made again with what a person corrects.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut wish: Wish,
    Valid(form): Valid<Corrected>,
) -> laravel::Result<Redirect> {
    let to = format!("/wishes/{}", wish.id);
    let files = readable(&form.files, &wish.files).await?;
    let reply = form.reply();
    let asked = runs::carry_out(async move { wishes::read(&mut wish, &user, reply, files).await });
    match asked.await {
        Err(error) if error.status().as_u16() == 409 => invalid!(plan => error.to_string()),
        asked => asked?,
    }
    Ok(Redirect::to(&to))
}

/// Stops the agent that makes the plan.
pub async fn destroy(Authenticated(user): Authenticated<User>, wish: Wish) -> laravel::Result<Redirect> {
    user.authorize(WishPolicy::decide, &wish).await?;
    wishes::stop(&wish, &user).await?;
    Ok(Redirect::to(format!("/wishes/{}", wish.id)))
}
