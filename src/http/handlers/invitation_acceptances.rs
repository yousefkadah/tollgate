use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::people::{self, Entered};
use crate::http::handlers::people as page;
use crate::models::{Invitation, InvitationPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct Accept {
    #[validate(required, max_length(64))]
    code: String,
}

/// A member takes the role a second person agreed to, with the code that person told them.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    invitation: Invitation,
    Valid(form): Valid<Accept>,
) -> laravel::Result<Redirect> {
    user.authorize(InvitationPolicy::accept, &invitation).await?;
    Ok(match people::accept(&invitation, &user, &form.code).await? {
        Entered::In(_) => redirect!(page::index).with("status", "You have your new role."),
        Entered::Gone => redirect!(page::index).with("problem", "This role isn't offered anymore."),
        Entered::WrongCode(wrong) => invalid!(code => wrong),
    })
}
