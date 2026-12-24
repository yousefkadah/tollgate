use laravel::prelude::*;

use crate::actions::people;
use crate::http::handlers::invitations::with_link;
use crate::http::handlers::people as page;
use crate::models::{Invitation, InvitationPolicy, User};

/// Makes a new link for an open invitation. The one before it stops working.
pub async fn store(Authenticated(user): Authenticated<User>, invitation: Invitation) -> laravel::Result<Redirect> {
    user.authorize(InvitationPolicy::share, &invitation).await?;
    Ok(match people::new_link(&invitation, &user).await? {
        Some(link) => with_link(redirect!(page::index), &invitation, &link),
        None => redirect!(page::index).with("problem", "This invitation isn't open anymore."),
    })
}
