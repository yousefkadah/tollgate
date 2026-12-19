use laravel::prelude::*;

use crate::actions::improvements;
use crate::http::handlers::improvements as proposals;
use crate::models::{Improvement, ImprovementPolicy, User};

pub async fn store(Authenticated(user): Authenticated<User>, improvement: Improvement) -> laravel::Result<Redirect> {
    user.authorize(ImprovementPolicy::decide, &improvement).await?;
    improvements::dismiss(&improvement, &user).await?;
    Ok(redirect!(proposals::show, &improvement).with("status", "Proposal dismissed."))
}
