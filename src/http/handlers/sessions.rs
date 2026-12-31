use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit, TooManyAttempts};
use laravel::validation::{ValidRequest, invalid};

use crate::actions::{doors, people, second_step, setup};
use crate::config::sso::Sso;
use crate::http::handlers::single_sign_on::VOUCHED_AT;
use crate::http::handlers::{dashboard, session_codes};
use crate::models::{Door, User};
use crate::support::program;

/// How often one account's password may be tried in an hour, from wherever.
const TRIES_AN_HOUR: u32 = 400;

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
    let sso = laravel::config().section::<Sso>().enabled();
    let doors: Vec<Door> = doors::all_open().await?.into_iter().map(|app| app.door).collect();
    let passwords = doors::asks_for_passwords().await?;
    let fresh = setup::fresh().await?;
    // Anyone can see this page, so it never says where Tollgate is installed.
    Ok(inertia::render(
        "auth/Login",
        props! { sso, doors, passwords, fresh, program => program() },
    ))
}

/// Signs someone in by their password. Whoever comes in through the identity provider,
/// Microsoft or GitHub can't, and whoever turned the second step on still owes a code.
pub async fn store(auth: Auth<User>, session: Session, form: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let tries = format!("login:{}|{}", form.email, form.request().ip());
    // The second holds whoever tries from many addresses. One address alone never gets there,
    // so nobody can lock someone else out with it.
    for (tries, limit) in [
        (&tries, Limit::per_minute(5)),
        (&format!("login:{}", form.email), Limit::per_hour(TRIES_AN_HOUR)),
    ] {
        if let Err(limited) = rate_limit::attempt(tries, limit).await? {
            invalid!(email => too_many(&limited));
        }
    }
    let Some(user) = auth.validate(&form.email, &form.password).await? else {
        invalid!(email => "These credentials do not match our records.");
    };
    if !doors::password_opens(&user) {
        let single_sign_on = laravel::config().section::<Sso>().enabled();
        invalid!(email => match user.door().filter(|_| !single_sign_on) {
            None => "Log in with single sign-on. Your password isn't used while it is on.".to_string(),
            Some(door) if doors::open(door).await?.is_some() => {
                format!("Sign in with {}. Your password isn't used while that is on.", door.label())
            }
            Some(door) => format!(
                "Signing in with {} is off now. Whoever runs Tollgate can give you a new password.",
                door.label()
            ),
        });
    }
    rate_limit::clear(&tries).await?;
    if second_step::on(&user) {
        session_codes::ask(&session, &user);
        return Ok(redirect!(session_codes::create));
    }
    session.forget(VOUCHED_AT);
    auth.login(&user).await?;
    people::signed_in(&user, "password", laravel::now().timestamp()).await?;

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
