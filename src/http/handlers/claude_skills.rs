use laravel::prelude::*;
use tollgate_core::solo::Source;

use crate::actions::project_suggestions;
use crate::models::{Membership, Organization, OrganizationPolicy, User};

/// Gives the Claude Code of whoever runs Tollgate on their own computer the skill that
/// prepares their projects.
pub async fn store(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    let mut may = false;
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        may |= user.can(OrganizationPolicy::add_projects, &organization).await?
            && organization.may_add_project(Source::Folder).await?.is_ok();
    }
    if !may {
        return Err(laravel::abort_with(
            403,
            "Only someone who runs Tollgate alone can add the skill.",
        ));
    }
    let file = project_suggestions::give_skill()?;
    Ok(Redirect::to("/projects").with("status", format!("Your Claude Code has the skill now, in {file}.")))
}
