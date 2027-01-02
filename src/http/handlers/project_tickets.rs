use laravel::prelude::*;

use crate::actions::trackers::{self, Open};
use crate::models::{Project, ProjectPolicy, Provider, User};

#[laravel::query]
pub struct At {
    #[validate(required)]
    provider: Provider,
    /// What a list of the organization's own system is called, such as `desk-tickets`.
    #[validate(max_length(100))]
    list: Option<String>,
}

/// The open tickets a run on this project, or a wish, can start from.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    project: Project,
    Query(At { provider, list }): Query<At>,
) -> laravel::Result<Json<Open>> {
    user.authorize(ProjectPolicy::start_run, &project).await?;
    Ok(Json(trackers::open(&user, &project, provider, list.as_deref()).await?))
}
