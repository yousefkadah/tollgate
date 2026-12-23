use laravel::prelude::*;

use crate::models::{Organization, OrganizationPolicy, ProjectSuggestion, User};

/// Turns down a project someone's own Claude Code prepared.
pub async fn destroy(user: Authenticated<User>, suggestion: ProjectSuggestion) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(suggestion.organization_id).await?;
    user.authorize(OrganizationPolicy::add_projects, &organization).await?;
    // One that became a project is what its links to others are known by.
    if suggestion.project_id.is_some() {
        return Err(laravel::abort_with(409, "It is a project already."));
    }
    let name = suggestion.name.clone();
    suggestion.delete().await?;
    Ok(Redirect::to("/projects").with("status", format!("{name} is not added.")))
}
