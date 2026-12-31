use laravel::prelude::*;

use crate::actions::microsoft::{self, Start};
use crate::http::handlers::second_steps::WithPassword;
use crate::models::{Membership, Organization, OrganizationPolicy, User};

#[laravel::query]
pub struct From {
    from: Option<Start>,
}

/// Sends someone who is signed in to Microsoft, to show which account there is theirs. Someone
/// in charge finds out this way whether it works, before anyone else sees it.
pub async fn create(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Query(query): Query<From>,
) -> laravel::Result<Redirect> {
    let start = match query.from {
        Some(Start::Setup) => Start::Setup,
        _ => Start::You,
    };
    let setup = match start {
        Start::Setup => microsoft::setup().await?,
        _ => microsoft::on().await?,
    }
    .or_abort(404)?;
    if start == Start::Setup {
        let organization = Organization::find_or_fail(setup.organization_id).await?;
        user.authorize(OrganizationPolicy::manage_people, &organization).await?;
    } else {
        Membership::role_of(setup.organization_id, user.id)
            .await?
            .or_abort(404)?;
    }
    Ok(Redirect::to(microsoft::begin(
        &session,
        &setup,
        start,
        Some(&user),
        true,
    )?))
}

/// Makes the account they just showed their way in from now on. It asks for the password, so
/// nobody does it at a computer someone left open.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(_form): Valid<WithPassword>,
) -> laravel::Result<Redirect> {
    let setup = microsoft::on().await?.or_abort(404)?;
    Ok(match microsoft::connect(&session, &setup, &user).await? {
        Ok(who) => Redirect::back().with(
            "status",
            format!("From now on you sign in with Microsoft, as {}.", who.email),
        ),
        Err(problem) => Redirect::back().with("problem", problem),
    })
}
