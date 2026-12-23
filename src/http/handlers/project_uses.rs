use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::models::{Organization, OrganizationPolicy, Project, ProjectUse, ProjectUsePolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct LinkProjects {
    /// The project that uses the other.
    #[validate(required)]
    project_id: u64,
    #[validate(required)]
    used_project_id: u64,
    #[validate(max_length(200))]
    how: Option<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<LinkProjects>,
) -> laravel::Result<Redirect> {
    let project = Project::find_or_fail(form.project_id).await?;
    let organization = Organization::find_or_fail(project.organization_id).await?;
    user.authorize(OrganizationPolicy::propose_rules, &organization).await?;
    let used = Project::find(form.used_project_id)
        .await?
        .filter(|used| used.organization_id == organization.id && used.removed_at.is_none());
    let Some(used) = used.filter(|used| used.id != project.id) else {
        invalid!(used_project_id => "Pick another project.");
    };
    // It is told to agents as it is, so it may hold nothing a reader wouldn't see.
    let how = tollgate_core::ticket::inspect(form.how.as_deref().unwrap_or_default());
    if how.has_hidden() || how.visible.chars().any(char::is_control) {
        invalid!(how => "Write it in plain words, on one line.");
    }
    let linked = ProjectUse::query()
        .filter(ProjectUse::project_id.eq(project.id) & ProjectUse::used_project_id.eq(used.id))
        .exists()
        .await?;
    if linked {
        invalid!(used_project_id => format!("{} already uses {}.", project.name, used.name));
    }
    let how = how.visible.trim();
    create!(ProjectUse {
        project_id: project.id,
        used_project_id: used.id,
        how: (!how.is_empty()).then(|| how.to_string()),
    })
    .await?;
    Ok(Redirect::to("/projects").with("status", format!("Linked: {} uses {}.", project.name, used.name)))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, project_use: ProjectUse) -> laravel::Result<Redirect> {
    user.authorize(ProjectUsePolicy::remove, &project_use).await?;
    project_use.delete().await?;
    Ok(Redirect::to("/projects").with("status", "The link is gone."))
}
