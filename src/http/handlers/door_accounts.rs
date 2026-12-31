use laravel::prelude::*;

use crate::actions::doors::{self, Start};
use crate::http::handlers::door_sessions::{At, setup_page};
use crate::http::handlers::second_steps::WithPassword;
use crate::models::{Door, Membership, Organization, OrganizationPolicy, User};

#[laravel::query]
pub struct From {
    from: Option<Start>,
}

/// Sends someone who is signed in to the service, to show which account there is theirs. Someone
/// in charge finds out this way whether it works, before anyone else sees it.
pub async fn create(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Params(At { door }): Params<At>,
    Query(query): Query<From>,
) -> laravel::Result<Redirect> {
    let start = match query.from {
        Some(Start::Setup) => Start::Setup,
        _ => Start::You,
    };
    let Some(app) = doors::setup(door).await?.app_for(start) else {
        return match start {
            Start::Setup => setup_page(door),
            _ => Err(laravel::abort(404)),
        };
    };
    if start == Start::Setup {
        let organization = Organization::find_or_fail(app.organization_id).await?;
        user.authorize(OrganizationPolicy::manage_people, &organization).await?;
    } else {
        Membership::role_of(app.organization_id, user.id).await?.or_abort(404)?;
    }
    // Whoever tries the app at GitHub made it there a moment ago, with the account they mean.
    let choose = !(door == Door::Github && start == Start::Setup);
    Ok(Redirect::to(doors::begin(&session, &app, start, Some(&user), choose)))
}

/// Makes the account they just showed their way in from now on. It asks for the password, so
/// nobody does it at a computer someone left open.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Params(At { door }): Params<At>,
    Valid(_form): Valid<WithPassword>,
) -> laravel::Result<Redirect> {
    Ok(match doors::connect(&session, door, &user).await? {
        Ok(who) => Redirect::back().with(
            "status",
            format!("From now on you sign in with {}, as {}.", door.label(), who.account()),
        ),
        Err(problem) => Redirect::back().with("problem", problem),
    })
}
