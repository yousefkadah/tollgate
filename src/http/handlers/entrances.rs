use laravel::auth::Auth;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::arrivals::{self, Standing};
use crate::actions::microsoft::{self, Proven};
use crate::actions::people::Entered;
use crate::http::handlers::{dashboard, people as page, sessions};
use crate::models::{Membership, MicrosoftSignIn, Organization, Role, User};

#[laravel::input]
#[validate(anyone)]
pub struct Enter {
    #[validate(max_length(64))]
    code: Option<String>,
}

/// Where someone who came from Microsoft waits until a person gives them a role.
pub async fn show(auth: Auth<User>, session: Session) -> laravel::Result<Response> {
    if auth.user().await?.is_some() {
        return Ok(redirect!(dashboard::index).into_response());
    }
    let Some((setup, who)) = here(&session).await? else {
        return Ok(redirect!(sessions::create).into_response());
    };
    let organization = Organization::find_or_fail(setup.organization_id).await?;
    let (state, offered) = match arrivals::standing(organization.id, &who).await? {
        Standing::In(_) => ("in", None),
        Standing::Waits => ("waits", None),
        Standing::Code(invitation) => ("code", Some(invitation)),
        Standing::TurnedAway => ("turned_away", None),
        Standing::Unknown => {
            arrivals::forget(&session);
            return Ok(redirect!(sessions::create).into_response());
        }
    };
    let code_from = match offered.as_ref().and_then(|invitation| invitation.approved_by_id) {
        Some(id) => User::find(id).await?.map(|user| user.name),
        None => None,
    };
    Ok(inertia::render(
        "auth/Welcome",
        props! {
            state,
            organization => organization.name.clone(),
            person => json!({ "name": who.name, "email": who.email }),
            // Someone from another company isn't told who is in charge of this one.
            in_charge => if who.guest { Vec::new() } else { in_charge(organization.id).await? },
            code_from,
            may => offered.map_or(Value::Null, |invitation| page::may(invitation.role)),
        },
    )
    .into_response())
}

/// They are in: at once if they have a role, or with the code of whoever agreed to it.
pub async fn store(auth: Auth<User>, session: Session, Valid(form): Valid<Enter>) -> laravel::Result<Redirect> {
    let Some((setup, who)) = here(&session).await? else {
        return Ok(redirect!(sessions::create).with("problem", "Sign in with Microsoft again."));
    };
    let user = match arrivals::standing(setup.organization_id, &who).await? {
        Standing::In(user) => user,
        Standing::Code(_) => {
            let code = form.code.as_deref().unwrap_or_default();
            match arrivals::enter(setup.organization_id, &who, code).await? {
                Entered::In(user) => user,
                Entered::WrongCode(wrong) => invalid!(code => wrong),
                Entered::Gone => return Ok(redirect!(show)),
            }
        }
        _ => return Ok(redirect!(show)),
    };
    arrivals::forget(&session);
    microsoft::sign_in(&auth, &session, &user, &who).await?;
    let organization = Organization::find_or_fail(setup.organization_id).await?;
    Ok(redirect!(dashboard::index).with("status", format!("Welcome to {}.", organization.name)))
}

async fn here(session: &Session) -> laravel::Result<Option<(MicrosoftSignIn, Proven)>> {
    let Some(setup) = microsoft::on().await? else {
        return Ok(None);
    };
    Ok(arrivals::arrived(session, &setup).map(|who| (setup, who)))
}

async fn in_charge(organization_id: u64) -> laravel::Result<Vec<String>> {
    let ids = Membership::query()
        .filter(Membership::organization_id.eq(organization_id) & Membership::role.eq(Role::ChiefEngineer))
        .pluck(Membership::user_id)
        .await?;
    User::query()
        .filter(User::id.is_in(ids))
        .order_by(User::name.asc())
        .pluck(User::name)
        .await
}
