use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::project_suggestions;
use crate::models::{CodeHost, Organization, OrganizationPolicy, ProjectSuggestion, User};

#[laravel::input]
#[validate(authenticated)]
pub struct AddSuggested {
    /// Stands for what the page showed.
    #[validate(required, max_length(64))]
    seen: String,
    /// Where its changes go.
    #[validate(required)]
    host: CodeHost,
    /// The account there it goes through, where there are several.
    integration_id: Option<u64>,
}

/// Adds a project someone's own Claude Code prepared, as they read it.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut suggestion: ProjectSuggestion,
    Valid(form): Valid<AddSuggested>,
) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(suggestion.organization_id).await?;
    user.authorize(OrganizationPolicy::add_projects, &organization).await?;
    let project =
        match project_suggestions::add(&mut suggestion, &user, &form.seen, form.host, form.integration_id).await? {
            Ok(project) => project,
            Err(problem) => invalid!(seen => problem),
        };
    Ok(Redirect::to("/projects").with(
        "status",
        format!(
            "{} is ready. Give an agent its first task on the Runs page.",
            project.name
        ),
    ))
}
