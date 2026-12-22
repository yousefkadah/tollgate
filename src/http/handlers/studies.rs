use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;
use tollgate_core::structure::MAX_PROJECTS;

use crate::actions::{own_computer, studies};
use crate::models::{Membership, Organization, OrganizationPolicy, Project, Study, User};

#[laravel::input]
#[validate(authenticated)]
pub struct AskForStudy {
    #[validate(required)]
    organization_id: u64,
    /// The projects to read together. All that may be read, if none are named.
    #[serde(default)]
    projects: Vec<u64>,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let mut organizations = Vec::new();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        let projects = Project::query()
            .filter(Project::organization_id.eq(organization.id))
            .order_by(Project::name.asc())
            .get()
            .await?;
        let readable: Vec<u64> = studies::readable(&organization).await?.iter().map(|p| p.id).collect();
        // The command names folders on this machine, so only whoever runs it sees it.
        let waiting = match studies::waiting(organization.id, &user).await? {
            Some(study) => Some(json!({
                "id": study.id,
                "projects": study.projects.iter().map(|one| one.id).collect::<Vec<_>>(),
                "command": own_computer::typed_for("tollgate:study", study.id)?,
                "refusal": studies::refusal(&study).await?,
            })),
            None => None,
        };
        let last = Study::query()
            .filter(
                Study::organization_id.eq(organization.id)
                    & Study::requested_by_id.eq(user.id)
                    & Study::finished_at.is_not_null(),
            )
            .latest(Study::id)
            .first()
            .await?;
        organizations.push(json!({
            "id": organization.id,
            "name": organization.name,
            "suggestions": studies::suggestions(&projects).await?,
            "projects": projects,
            "readable": readable,
            "study": studies::latest(&organization).await?,
            "waiting": waiting,
            "failed": last.and_then(|study| study.failure),
            "may_study": user.can(OrganizationPolicy::study, &organization).await?,
        }));
    }
    Ok(inertia::render(
        "Structure/Index",
        props! { organizations, mostProjects => MAX_PROJECTS },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<AskForStudy>,
) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(form.organization_id).await?;
    user.authorize(OrganizationPolicy::study, &organization).await?;
    let mut projects = studies::readable(&organization).await?;
    if form.projects.is_empty() {
        projects.truncate(MAX_PROJECTS);
    } else {
        let asked = form.projects.len();
        projects.retain(|project| form.projects.contains(&project.id));
        if projects.len() != asked {
            invalid!(projects => "Pick only projects whose rules let Claude Code on your computer read them.");
        }
    }
    if projects.is_empty() || projects.len() > MAX_PROJECTS {
        invalid!(projects => format!("Pick between 1 and {MAX_PROJECTS} projects."));
    }
    studies::ask_for(&organization, &user, &projects).await?;
    Ok(Redirect::to("/structure"))
}
