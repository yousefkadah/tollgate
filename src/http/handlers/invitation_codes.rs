use laravel::prelude::*;

use crate::actions::people;
use crate::http::handlers::invitations::with_code;
use crate::http::handlers::people as page;
use crate::models::{Invitation, InvitationPolicy, User};

/// Another code for whoever agreed. The one before it stops working.
pub async fn store(Authenticated(user): Authenticated<User>, invitation: Invitation) -> laravel::Result<Redirect> {
    user.authorize(InvitationPolicy::make_code, &invitation).await?;
    Ok(match people::new_code(&invitation, &user).await? {
        Some(code) => with_code(redirect!(page::index), &invitation, &code).await?,
        None => redirect!(page::index).with("problem", "This invitation isn't open anymore."),
    })
}
