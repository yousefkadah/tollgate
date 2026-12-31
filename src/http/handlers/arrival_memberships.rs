use laravel::prelude::*;

use crate::actions::arrivals;
use crate::actions::people::Asked;
use crate::http::handlers::people as page;
use crate::models::{Arrival, ArrivalPolicy, Role, User};

#[laravel::input]
#[validate(authenticated)]
pub struct GiveRole {
    #[validate(required)]
    role: Role,
}

/// Gives someone who signed in at Microsoft or GitHub their first role, or asks a second person to
/// agree.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    arrival: Arrival,
    Valid(form): Valid<GiveRole>,
) -> laravel::Result<Redirect> {
    user.authorize(ArrivalPolicy::decide, &arrival).await?;
    let page = redirect!(page::index);
    Ok(match arrivals::give_role(&arrival, form.role, &user).await? {
        Err(problem) => page.with("problem", problem),
        Ok(Asked::Waits(_)) => page.with(
            "status",
            "Someone else who approves rules has to agree first. It waits on their dashboard.",
        ),
        Ok(_) => page.with(
            "status",
            format!("{} is in. The page where they wait shows them the way.", arrival.name),
        ),
    })
}
