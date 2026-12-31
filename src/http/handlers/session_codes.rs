use laravel::auth::Auth;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::invalid;
use tollgate_core::second_step::waits;

use crate::actions::{people, second_step};
use crate::http::handlers::dashboard;
use crate::http::handlers::sessions::too_many;
use crate::http::handlers::single_sign_on::VOUCHED_AT;
use crate::models::User;

/// Who gave the right password in this session and still owes a code, and when that was.
const OWES: &str = "owes_code";

#[laravel::input]
#[validate(anyone)]
pub struct GiveCode {
    #[validate(required, max_length(32))]
    code: String,
}

/// Remembers that `user` gave their password. They aren't signed in yet.
pub fn ask(session: &Session, user: &User) {
    session.put(OWES, (user.id, laravel::now().timestamp().as_second()));
}

async fn who(session: &Session) -> laravel::Result<Option<User>> {
    let Some((id, at)) = session.get::<(u64, i64)>(OWES) else {
        return Ok(None);
    };
    let now = laravel::now().timestamp().as_second();
    if !waits(u64::try_from(at).unwrap_or(0), u64::try_from(now)?) {
        session.forget(OWES);
        return Ok(None);
    }
    User::find(id).await
}

pub async fn create(session: Session) -> laravel::Result<Response> {
    if who(&session).await?.is_none() {
        return Ok(Redirect::to("/login").into_response());
    }
    let page: Page = inertia::render("auth/Code", props! {});
    Ok(page.into_response())
}

pub async fn store(auth: Auth<User>, session: Session, Valid(form): Valid<GiveCode>) -> laravel::Result<Redirect> {
    let Some(user) = who(&session).await? else {
        return Ok(Redirect::to("/login").with("status", "That took too long. Log in again."));
    };
    let tries = format!("second-step:{}", user.id);
    // Whoever tries has the password already, so guessing is held back for longer too.
    for (tries, limit) in [
        (&tries, Limit::per_minute(5)),
        (&format!("{tries}:long"), Limit::per_hour(20)),
    ] {
        if let Err(limited) = rate_limit::attempt(tries, limit).await? {
            invalid!(code => too_many(&limited));
        }
    }
    if !second_step::lets_in(&user, &form.code).await? {
        invalid!(code => "That code doesn't open. Use the one the app shows now, or one you put away.");
    }
    rate_limit::clear(&tries).await?;
    session.forget(OWES);
    session.forget(VOUCHED_AT);
    auth.login(&user).await?;
    people::signed_in(&user, "password_and_code", laravel::now().timestamp()).await?;
    Ok(Redirect::intended(dashboard::index, ()))
}
