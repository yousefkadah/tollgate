use laravel::hash::Password;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::second_step;
use crate::http::handlers::you;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct WithPassword {
    #[validate(required, current_password)]
    current_password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct WithCode {
    #[validate(required, max_length(32))]
    code: String,
}

/// Makes a key for the person's authenticator app. Nothing asks for its codes yet.
pub async fn store(
    Authenticated(mut user): Authenticated<User>,
    Valid(_form): Valid<WithPassword>,
) -> laravel::Result<Redirect> {
    if second_step::on(&user) {
        return Ok(redirect!(you::index).with("status", "It is on already."));
    }
    second_step::begin(&mut user).await?;
    Ok(redirect!(you::index))
}

/// Turns it on once the app made a right code.
pub async fn update(
    Authenticated(mut user): Authenticated<User>,
    Valid(form): Valid<WithCode>,
) -> laravel::Result<Redirect> {
    if second_step::on(&user) {
        return Ok(redirect!(you::index).with("status", "It is on already."));
    }
    let Some(spare) = second_step::turn_on(&mut user, &form.code).await? else {
        invalid!(code => "That isn't the code the app shows now. Try the next one.");
    };
    Ok(redirect!(you::index).with("spare_codes", spare))
}

pub async fn destroy(
    Authenticated(mut user): Authenticated<User>,
    Valid(_form): Valid<WithPassword>,
) -> laravel::Result<Redirect> {
    second_step::turn_off(&mut user).await?;
    Ok(redirect!(you::index).with("status", "Your password alone lets you in again."))
}
