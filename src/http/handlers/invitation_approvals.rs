use laravel::prelude::*;

use crate::actions::people;
use crate::models::{Invitation, InvitationPolicy, User};

/// A second person agrees that someone joins, or gets a role with more of a say.
pub async fn store(Authenticated(user): Authenticated<User>, invitation: Invitation) -> laravel::Result<Redirect> {
    user.authorize(InvitationPolicy::approve, &invitation).await?;
    let done = match invitation.user_id {
        Some(_) => "Approved. They have their new role.",
        None => "Approved. Whoever is in charge can make the link now.",
    };
    Ok(match people::approve(&invitation, &user).await? {
        Ok(()) => Redirect::back().with("status", done),
        Err(problem) => Redirect::back().with("problem", problem),
    })
}
