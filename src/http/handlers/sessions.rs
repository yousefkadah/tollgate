use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit, TooManyAttempts};
use laravel::validation::{ValidRequest, invalid};
use tollgate_core::people::password_opens;

use crate::actions::{people, second_step, setup};
use crate::config::sso::Sso;
use crate::http::handlers::{dashboard, session_codes};
use crate::models::User;
use crate::support::program_here;

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
    #[validate(required)]
    password: Password,
}

#[laravel::auth::page(login)]
pub async fn create() -> laravel::Result<Page> {
    let config = laravel::config().section::<Sso>().clone();
    let sso = config.enabled();
    let passwords = password_opens(false, sso, config.passwords);
    let fresh = setup::fresh().await?;
    // Anyone can see this page, so it never says where Tollgate is installed.
    let program = program_here().map_or("tollgate".into(), |program| program.display().to_string());
    Ok(inertia::render("auth/Login", props! { sso, passwords, fresh, program }))
}

/// Signs someone in by their password. Whoever comes in through the identity provider can't,
/// and whoever turned the second step on still owes a code.
pub async fn store(auth: Auth<User>, session: Session, form: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let tries = format!("login:{}|{}", form.email, form.request().ip());
    if let Err(limited) = rate_limit::attempt(&tries, Limit::per_minute(5)).await? {
        invalid!(email => too_many(&limited));
    }
    let Some(user) = auth.validate(&form.email, &form.password).await? else {
        invalid!(email => "These credentials do not match our records.");
    };
    let sso = laravel::config().section::<Sso>().clone();
    if !password_opens(user.provider.is_some(), sso.enabled(), sso.passwords) {
        invalid!(email => "Log in with single sign-on. Your password isn't used while it is on.");
    }
    rate_limit::clear(&tries).await?;
    if second_step::on(&user) {
        session_codes::ask(&session, &user);
        return Ok(redirect!(session_codes::create));
    }
    auth.login(&user).await?;
    people::signed_in(&user, "password").await?;

    Ok(Redirect::intended(dashboard::index, ()))
}

/// What to tell someone who tried too often.
pub fn too_many(limited: &TooManyAttempts) -> String {
    format!(
        "Too many tries. Wait {} seconds.",
        limited.retry_after().as_secs().max(1)
    )
}

pub async fn destroy(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();

    Ok(Redirect::to("/login"))
}
