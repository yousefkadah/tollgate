use laravel::prelude::*;

use crate::actions::projects as actions;
use crate::http::handlers::projects;
use crate::models::{Project, ProjectPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct WhoSees {
    /// Whether only the people named here see it.
    #[serde(default)]
    limited: bool,
    /// The people's IDs.
    #[serde(default)]
    people: Vec<u64>,
}

/// Says who sees a project.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut project: Project,
    Valid(form): Valid<WhoSees>,
) -> laravel::Result<Redirect> {
    user.authorize(ProjectPolicy::limit, &project).await?;
    let changed = actions::limit(&mut project, form.limited, &form.people, &user).await?;
    let said = match (changed, project.limited) {
        (false, _) => "Nothing changed.".to_string(),
        (true, true) => format!("Only the people you named see {} now.", project.name),
        (true, false) => format!("Everyone in the organization sees {} now.", project.name),
    };
    Ok(redirect!(projects::edit, &project).with("status", said))
}
