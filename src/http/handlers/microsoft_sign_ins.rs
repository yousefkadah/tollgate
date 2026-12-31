use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::doors;
use crate::actions::microsoft::{self, NotSetUp};
use crate::http::handlers::sign_in_apps;
use crate::models::{Door, Organization, OrganizationPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct SetUp {
    /// Someone's work address, or the domain in it.
    #[validate(required, max_length(255))]
    company: String,
    #[validate(required, max_length(100))]
    app_id: String,
}

/// Where someone in charge connects the company's Microsoft, step by step.
pub async fn edit(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let (_, _, way) = sign_in_apps::shown(Door::Microsoft, &user, &session).await?;
    let address = doors::return_address(Door::Microsoft);
    Ok(inertia::render(
        "People/Microsoft",
        props! {
            way,
            // Microsoft sends people only to an encrypted address, or to their own computer.
            reachable => address.starts_with("https://") || address.starts_with("http://localhost"),
            address,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<SetUp>,
) -> laravel::Result<Redirect> {
    user.authorize(OrganizationPolicy::manage_people, &organization).await?;
    match microsoft::set_up(&organization, &form.company, &form.app_id, &user).await? {
        Ok(()) => Ok(redirect!(edit)),
        Err(NotSetUp::Company(problem)) => invalid!(company => problem),
        Err(NotSetUp::App(problem)) => invalid!(app_id => problem),
    }
}
