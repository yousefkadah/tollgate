use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::doors::{self, Setup};
use crate::config::sso::Sso;
use crate::http::handlers::door_sessions::setup_page;
use crate::http::handlers::people;
use crate::models::{Door, Membership, Organization, OrganizationPolicy, SignInApp, User};

/// Turns off signing in at the service an app is at.
pub async fn destroy(Authenticated(user): Authenticated<User>, sign_in_app: SignInApp) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(sign_in_app.organization_id).await?;
    user.authorize(OrganizationPolicy::manage_people, &organization).await?;
    sign_in_app.in_force.then_some(()).or_abort(404)?;
    let page = setup_page(sign_in_app.door)?;
    let name = sign_in_app.door.label();
    Ok(match doors::turn_off(&sign_in_app, &user).await? {
        Ok(()) => page.with(
            "status",
            format!("Turned off. Nobody signs in with {name} anymore. You can delete the app there now."),
        ),
        Err(refused) => page.with("problem", refused.to_string()),
    })
}

/// What the page that sets `door` up shows of it, whichever it is, for the organization whose
/// people `user` manages.
pub async fn shown(door: Door, user: &User, session: &Session) -> laravel::Result<(Organization, Setup, Value)> {
    let there = doors::there(door).await?;
    let organization = managed(user, there.organization_id()).await?.or_abort(403)?;
    let ours = there.seen_by(organization.id);
    let elsewhere = ours.is_none();
    let setup = ours.unwrap_or_default();
    let names = |users: &[User]| users.iter().map(|user| user.name.clone()).collect::<Vec<_>>();
    let on = match &setup.in_force {
        Some(app) => {
            let way = doors::who_comes_in(app).await?;
            Some(json!({
                "id": app.id,
                "named": app.named,
                "app_id": app.client_id,
                "page": app.page_url,
                "comes_in": { "back_to_password": names(&way.back_to_password), "out": names(&way.out) },
            }))
        }
        None => None,
    };
    let refused = match setup.in_force.as_ref().or(setup.asked.as_ref()) {
        Some(app) if !user.vouched_for() => doors::may_connect(app, user, None).await?.err(),
        _ => None,
    };
    let asked = match &setup.asked {
        Some(app) => Some(people::asked_app(app, user).await?),
        None => None,
    };
    let config = laravel::config().section::<Sso>().clone();
    let shown = json!({
        "door": door,
        "organization": { "id": organization.id, "name": organization.name },
        // What lets people in now, and what is to take its place.
        "on": on,
        "asked": asked,
        "second_person": !organization.people().await?.alone(),
        "in_settings": config.enabled(),
        "elsewhere": elsewhere,
        "hours": config.holds_for(),
        "account": {
            "yours": user.door() == Some(door),
            "proven": doors::proven(session, user, door).map(|who| who.shown()),
            "refused": refused.map(|refused| refused.to_string()),
        },
    });
    Ok((organization, setup, shown))
}

/// The organization whose people `user` manages. With several, the one that has it already.
async fn managed(user: &User, there: Option<u64>) -> laravel::Result<Option<Organization>> {
    let mut managed: Vec<u64> = Membership::of(user)
        .await?
        .into_iter()
        .filter(|membership| membership.role.manages_people())
        .map(|membership| membership.organization_id)
        .collect();
    managed.sort_by_key(|id| (there != Some(*id), *id));
    match managed.first() {
        Some(id) => Organization::find(*id).await,
        None => Ok(None),
    }
}
