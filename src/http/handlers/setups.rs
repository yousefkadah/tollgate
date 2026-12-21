use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, props};
use laravel::prelude::*;

use crate::actions::setup::{self, FirstPerson};
use crate::http::handlers::projects;
use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct SetUp {
    #[validate(required, max_length(255))]
    name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required, password, confirmed)]
    password: Password,
    #[validate(required, max_length(100))]
    organization: String,
    /// Whether they want to run their own Claude Code on this computer.
    #[serde(default)]
    own_computer: bool,
}

/// The first person's form. Its route takes only the signed link `tollgate:setup` prints.
pub async fn create() -> laravel::Result<Response> {
    if !setup::fresh().await? {
        return Ok(done().into_response());
    }
    Ok(inertia::render("auth/Setup", props! {}).into_response())
}

pub async fn store(auth: Auth<User>, Valid(form): Valid<SetUp>) -> laravel::Result<Redirect> {
    let first = FirstPerson {
        name: &form.name,
        email: &form.email,
        password: &form.password,
        organization: &form.organization,
        own_computer: form.own_computer,
    };
    let Some((user, organization)) = setup::run(first).await? else {
        return Ok(done());
    };
    auth.login(&user).await?;
    Ok(redirect!(projects::create, &organization).with("status", "Tollgate is ready. Add your first project."))
}

fn done() -> Redirect {
    Redirect::to("/login").with("status", "Tollgate already has an account. Log in to it.")
}
