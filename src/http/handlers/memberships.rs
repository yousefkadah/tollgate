use laravel::prelude::*;

use crate::actions::people::{self, Asked};
use crate::models::{Membership, Organization, OrganizationPolicy, Role, User};

#[laravel::input]
#[validate(authenticated)]
pub struct ChangeRole {
    #[validate(required)]
    role: Role,
}

/// Gives a member another role, or asks a second person to agree to one with more of a say.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    membership: Membership,
    Valid(form): Valid<ChangeRole>,
) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(membership.organization_id).await?;
    user.authorize(OrganizationPolicy::manage_people, &organization).await?;
    Ok(match people::change_role(&membership, form.role, &user).await? {
        Err(refusal) => Redirect::back().with("problem", refusal.to_string()),
        Ok(Asked::Waits(_)) => Redirect::back().with(
            "status",
            "Someone else who approves rules has to agree first. Until then they keep the role they have.",
        ),
        Ok(_) => Redirect::back().with("status", "Role saved."),
    })
}

/// Removes someone at once. Their runs and approvals stay on record.
pub async fn destroy(Authenticated(user): Authenticated<User>, membership: Membership) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(membership.organization_id).await?;
    user.authorize(OrganizationPolicy::manage_people, &organization).await?;
    let own = membership.user_id == user.id;
    let name = User::find_or_fail(membership.user_id).await?.name;
    Ok(match people::remove(&membership, &user).await? {
        Err(refusal) => Redirect::back().with("problem", refusal.to_string()),
        Ok(()) if own => Redirect::to("/dashboard").with("status", format!("You left {}.", organization.name)),
        Ok(()) => Redirect::back().with("status", format!("{name} is removed. What they did stays on record.")),
    })
}
