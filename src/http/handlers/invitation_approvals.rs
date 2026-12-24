use laravel::prelude::*;

use crate::actions::people;
use crate::http::handlers::invitations::with_code;
use crate::http::handlers::people as page;
use crate::models::{Invitation, InvitationPolicy, User};

/// A second person agrees that someone joins, or gets a role with more of a say. They get a
/// code to tell that person, without which nothing changes.
pub async fn store(Authenticated(user): Authenticated<User>, invitation: Invitation) -> laravel::Result<Redirect> {
    user.authorize(InvitationPolicy::approve, &invitation).await?;
    Ok(match people::approve(&invitation, &user).await? {
        Ok(code) => with_code(redirect!(page::index), &invitation, &code).await?,
        Err(problem) => redirect!(page::index).with("problem", problem),
    })
}
