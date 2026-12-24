use laravel::prelude::*;

use crate::actions::restorations;
use crate::models::{Restoration, RestorationPolicy, User};

/// Lets a Tollgate that was put back from a backup do things by itself again.
pub async fn update(Authenticated(user): Authenticated<User>, restoration: Restoration) -> laravel::Result<Redirect> {
    user.authorize(RestorationPolicy::go_on, &restoration).await?;
    restorations::go_on(&restoration, &user).await?;
    Ok(Redirect::back().with("status", "Tollgate goes on by itself from here."))
}
