use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::microsoft::{self, NotSetUp};
use crate::config::sso::Sso;
use crate::http::handlers::people;
use crate::models::{Membership, MicrosoftSignIn, Organization, OrganizationPolicy, User};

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
    let there = MicrosoftSignIn::query().first().await?;
    let organization = managed(&user, there.as_ref()).await?.or_abort(403)?;
    let elsewhere = there
        .as_ref()
        .is_some_and(|setup| setup.organization_id != organization.id);
    let setup = there.filter(|_| !elsewhere);
    let address = microsoft::return_address();
    let names = |users: &[User]| users.iter().map(|user| user.name.clone()).collect::<Vec<_>>();
    let comes_in = match &setup {
        Some(setup) => {
            let way = microsoft::who_comes_in(setup).await?;
            Some(json!({ "back_to_password": names(&way.back_to_password), "out": names(&way.out) }))
        }
        None => None,
    };
    let refused = match &setup {
        Some(setup) => microsoft::may_connect(setup, &user, None).await?.err(),
        None => None,
    };
    let asked = match &setup {
        Some(setup) => people::asked_app(setup, &user).await?,
        None => None,
    };
    let config = laravel::config().section::<Sso>().clone();
    Ok(inertia::render(
        "People/Microsoft",
        props! {
            organization => json!({ "id": organization.id, "name": organization.name }),
            setup => setup.as_ref().map(|setup| json!({
                "id": setup.id,
                "domain": setup.domain,
                "company": setup.tenant_id,
                // What lets people in now, and what is to take its place.
                "app_id": setup.client_id,
                "asked": asked,
            })),
            second_person => !organization.people().await?.alone(),
            // Microsoft sends people only to an encrypted address, or to their own computer.
            reachable => address.starts_with("https://") || address.starts_with("http://localhost"),
            address,
            in_settings => config.enabled(),
            elsewhere,
            hours => config.holds_for(),
            proven => microsoft::proven(&session, &user).map(|who| json!({ "name": who.name, "email": who.email })),
            connected => user.by_microsoft(),
            cannot_connect => refused.filter(|_| !user.vouched_for()).map(|refused| refused.to_string()),
            comes_in,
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

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    microsoft_sign_in: MicrosoftSignIn,
) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(microsoft_sign_in.organization_id).await?;
    user.authorize(OrganizationPolicy::manage_people, &organization).await?;
    Ok(match microsoft::turn_off(&microsoft_sign_in, &user).await? {
        Ok(()) => redirect!(edit).with("status", "Turned off. Nobody signs in with Microsoft anymore."),
        Err(refused) => redirect!(edit).with("problem", refused.to_string()),
    })
}

/// The organization whose people `user` manages. With several, the one that has it already.
async fn managed(user: &User, there: Option<&MicrosoftSignIn>) -> laravel::Result<Option<Organization>> {
    let mut managed: Vec<u64> = Membership::of(user)
        .await?
        .into_iter()
        .filter(|membership| membership.role.manages_people())
        .map(|membership| membership.organization_id)
        .collect();
    managed.sort_by_key(|id| (there.is_none_or(|setup| setup.organization_id != *id), *id));
    match managed.first() {
        Some(id) => Organization::find(*id).await,
        None => Ok(None),
    }
}
