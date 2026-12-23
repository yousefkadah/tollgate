use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::metrics;
use crate::actions::project_choice::Choice;
use crate::models::{Membership, Organization, OrganizationPolicy, User};

#[laravel::query]
pub struct Window {
    #[validate(between(1, 365))]
    days: Option<i64>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(window): Query<Window>,
    request: Request,
) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let days = window.days.unwrap_or(30);
    let mut organizations = Vec::new();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        let only = choice.project.as_ref();
        if only.is_some_and(|project| project.organization_id != organization.id) {
            continue;
        }
        if user.can(OrganizationPolicy::view_metrics, &organization).await? {
            let metrics = metrics::for_organization(&organization, days, only).await?;
            organizations.push(json!({ "organization": organization, "metrics": metrics }));
        }
    }
    Ok(inertia::render("Metrics/Index", props! { organizations, days }))
}
