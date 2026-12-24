use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::actions::activity::{self, About};
use crate::actions::journal;
use crate::actions::project_choice::Choice;
use crate::models::{Membership, Organization, OrganizationPolicy, Project, User};

#[laravel::query]
pub struct Look {
    organization: Option<u64>,
    about: Option<About>,
    before: Option<Timestamp>,
}

/// Who did what in an organization, for whoever may read its journal.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(look): Query<Look>,
    request: Request,
) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let mut organizations = Vec::new();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        if user.can(OrganizationPolicy::read_activity, &organization).await? {
            organizations.push(organization);
        }
    }
    let wanted = choice
        .project
        .as_ref()
        .map(|project| project.organization_id)
        .or(look.organization);
    let chosen = match wanted {
        Some(id) => organizations.iter().find(|organization| organization.id == id),
        None => organizations.first(),
    };
    let Some(organization) = chosen else {
        return Ok(inertia::render(
            "Activity/Index",
            props! { organizations => Vec::<Value>::new(), organization => None::<u64>, about => look.about, activity => None::<()>, check => None::<()> },
        ));
    };
    let mut projects = Project::all_of(&user).await?;
    projects.retain(|project| project.organization_id == organization.id);
    let id = organization.id;
    let activity = activity::of(id, &projects, choice.id(), look.about, look.before).await?;
    let named: Vec<Value> = organizations
        .iter()
        .map(|one| json!({ "id": one.id, "name": one.name }))
        .collect();
    Ok(inertia::render(
        "Activity/Index",
        props! {
            organizations => named,
            organization => id,
            about => look.about,
            older => look.before.is_some(),
            activity,
            // Reads the whole journal, so the page doesn't wait for it.
            check => inertia::defer(async move || checked(id).await),
        },
    ))
}

/// Whether the organization's journal is still the chain it was written as.
async fn checked(organization_id: u64) -> laravel::Result<Value> {
    Ok(match journal::verify_organization(organization_id).await {
        Ok(head) => json!({ "whole": true, "head": head }),
        Err(error) => json!({ "whole": false, "problem": error.to_string() }),
    })
}
