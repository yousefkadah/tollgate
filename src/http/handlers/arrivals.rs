use laravel::prelude::*;

use crate::actions::arrivals;
use crate::models::{Arrival, ArrivalPolicy, User};

/// Turns away someone who signed in at Microsoft or GitHub and has no role.
pub async fn destroy(Authenticated(user): Authenticated<User>, arrival: Arrival) -> laravel::Result<Redirect> {
    user.authorize(ArrivalPolicy::decide, &arrival).await?;
    arrivals::turn_away(&arrival, &user).await?;
    Ok(Redirect::back().with(
        "status",
        format!("{} is turned away. They see nothing here.", arrival.name),
    ))
}
