use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;
use tollgate_core::hash::sha256;

use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct NewPassword {
    #[validate(required, password, confirmed)]
    password: Password,
}

/// What a reset link carries about the password it replaces, so it opens once: a new
/// password has another hash.
pub fn stamp(user: &User) -> String {
    let now = user.password.as_ref().map(|hash| hash.as_str()).unwrap_or_default();
    sha256(format!("tollgate:reset:{}:{now}", user.id).as_bytes()).to_hex()[..32].to_string()
}

/// The form for a new password. Its route takes only the signed link
/// `tollgate:reset-password` prints.
pub async fn create(Params((id, given)): Params<(u64, String)>) -> laravel::Result<Page> {
    let user = User::find(id)
        .await?
        .filter(|user| stamp(user) == given)
        .or_abort(404)?;
    Ok(inertia::render("auth/Reset", props! { email => user.email }))
}

pub async fn store(
    Params((id, given)): Params<(u64, String)>,
    Valid(form): Valid<NewPassword>,
) -> laravel::Result<Redirect> {
    let Some(mut user) = User::find(id).await?.filter(|user| stamp(user) == given) else {
        invalid!(password => "This link was used already.");
    };
    update!(user {
        password: &form.password
    })
    .await?;
    Ok(Redirect::to("/login").with("status", "Password saved. Log in with it."))
}
