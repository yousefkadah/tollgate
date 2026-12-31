use laravel::prelude::*;

use crate::actions::own_tasks::{self, Open};
use crate::models::{Project, ProjectPolicy, User};

#[laravel::query]
pub struct OfList {
    /// What the list is called, such as `desk-tickets`.
    #[validate(required, max_length(100))]
    list: String,
}

/// The open tasks a run on this project can start from, in the organization's own system.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    project: Project,
    Query(OfList { list }): Query<OfList>,
) -> laravel::Result<Json<Open>> {
    user.authorize(ProjectPolicy::start_run, &project).await?;
    Ok(Json(own_tasks::open(&user, &project, &list).await?))
}
