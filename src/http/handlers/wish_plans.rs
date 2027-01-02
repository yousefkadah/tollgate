use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::runs;
use crate::actions::wishes::{self, NewFile, Reply};
use crate::http::handlers::wishes::{FromTicket, read_ticket, readable, startable_in};
use crate::models::{Corrections, Provider, User, Wish, WishFile, WishPolicy};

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
    /// A ticket that belongs to the wish too, and what it said when its person read it.
    ticket_project_id: Option<u64>,
    ticket_provider: Option<Provider>,
    #[validate(max_length(255))]
    ticket_reference: Option<String>,
    #[validate(max_length(64))]
    ticket_digest: Option<String>,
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
    let ticket = added(&form, &wish, &user).await?;
    let mut there = wish.files.to_vec();
    there.extend(ticket.iter().map(|ticket| WishFile {
        name: ticket.name.clone(),
        bytes: ticket.content.len() as u64,
        ticket: None,
    }));
    let mut files = readable(&form.files, &there).await?;
    files.extend(ticket);
    let reply = form.reply();
    let asked = runs::carry_out(async move { wishes::read(&mut wish, &user, reply, files).await });
    match asked.await {
        Err(error) if error.status().as_u16() == 409 => invalid!(plan => error.to_string()),
        asked => asked?,
    }
    Ok(Redirect::to(&to))
}

/// The ticket `user` adds to `wish`, if they do, read again so that nothing goes along they haven't
/// seen.
async fn added(form: &Corrected, wish: &Wish, user: &User) -> laravel::Result<Option<NewFile>> {
    let from = FromTicket {
        project_id: form.ticket_project_id,
        provider: form.ticket_provider,
        reference: form.ticket_reference.clone(),
    };
    let projects = startable_in(wish.organization_id, user).await?;
    match read_ticket(&from, &projects).await? {
        None => Ok(None),
        Some(Err(why)) => invalid!(ticket_reference => why),
        Some(Ok((source, _))) if form.ticket_digest.as_ref() != Some(&source.digest) => {
            invalid!(ticket_reference => "The ticket changed since you looked at it. Read it again, then plan with it.")
        }
        Some(Ok((source, text))) => Ok(Some(NewFile::of(source, &text))),
    }
}

/// Stops the agent that makes the plan.
pub async fn destroy(Authenticated(user): Authenticated<User>, wish: Wish) -> laravel::Result<Redirect> {
    user.authorize(WishPolicy::decide, &wish).await?;
    wishes::stop(&wish, &user).await?;
    Ok(Redirect::to(format!("/wishes/{}", wish.id)))
}
