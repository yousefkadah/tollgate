use laravel::prelude::*;

use crate::actions::projects;
use crate::models::{Project, ProjectPolicy, User};

/// Brings a removed project back as it was.
pub async fn store(user: Authenticated<User>, mut project: Project) -> laravel::Result<Redirect> {
    user.authorize(ProjectPolicy::remove, &project).await?;
    projects::restore(&mut project, Some(&user)).await?;
    Ok(Redirect::to("/projects").with("status", format!("{} is back.", project.name)))
}
