use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::Limit;

use crate::actions::setup;
use crate::http::handlers::dashboard;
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
    let sso = laravel::config().section::<crate::config::sso::Sso>().enabled();
    let fresh = setup::fresh().await?;
    // Anyone can see this page, so it never says where Tollgate is installed.
    let program = program_here().map_or("tollgate".into(), |program| program.display().to_string());
    Ok(inertia::render("auth/Login", props! { sso, fresh, program }))
}

pub async fn store(auth: Auth<User>, form: Valid<Login>) -> laravel::Result<Redirect> {
    auth.attempt(&form.email, &form.password)
        .throttle(Limit::per_minute(5))
        .await?;

    Ok(Redirect::intended(dashboard::index, ()))
}

pub async fn destroy(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();

    Ok(Redirect::to("/login"))
}
