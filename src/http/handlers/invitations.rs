use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::doors;
use crate::actions::people::{self, Asked, Who};
use crate::http::handlers::people as page;
use crate::models::{Arrival, Invitation, InvitationPolicy, Membership, Organization, OrganizationPolicy, Role, User};

#[laravel::input]
#[validate(authenticated)]
pub struct Invite {
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required)]
    role: Role,
}

/// Asks someone in. Where a second person has to agree, there is no link yet.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<Invite>,
) -> laravel::Result<Redirect> {
    user.authorize(OrganizationPolicy::manage_people, &organization).await?;
    let known = User::first_where(User::email.eq(&form.email)).await?;
    if let Some(known) = known
        && Membership::role_of(organization.id, known.id).await?.is_some()
    {
        invalid!(email => format!("{} belongs to {} already.", known.name, organization.name));
    }
    if !doors::gives_passwords().await? {
        let ways = match doors::names().await?.as_str() {
            "" => "through your identity provider".to_string(),
            names => format!("with {names}, then give them a role"),
        };
        invalid!(email => format!("Nobody new gets a password here. Ask them to sign in {ways}."));
    }
    Ok(
        match people::invite(&organization, &form.email, form.role, Who::Person(&user)).await? {
            Err(refusal) => invalid!(email => refusal.to_string()),
            Ok(Asked::Link(invitation, link)) => with_link(redirect!(page::index), &invitation, &link),
            Ok(_) => redirect!(page::index).with(
                "status",
                "Someone else who approves rules has to agree first. It waits on their dashboard.",
            ),
        },
    )
}

/// Takes an invitation back, or turns down what someone else asked for.
pub async fn destroy(Authenticated(user): Authenticated<User>, invitation: Invitation) -> laravel::Result<Redirect> {
    user.authorize(InvitationPolicy::withdraw, &invitation).await?;
    people::withdraw(&invitation, &user).await?;
    Ok(Redirect::back().with("status", "Taken back. Nobody joins or gets a role with it."))
}

/// Shows a link once, on the page after this request.
pub fn with_link(redirect: Redirect, invitation: &Invitation, link: &str) -> Redirect {
    redirect.with(
        "invitation_link",
        json!({
            "id": invitation.id,
            "email": invitation.email,
            "link": link,
            "until": invitation.expires_at,
            // Without the code whoever agreed has, the link lets nobody in.
            "code_from": invitation.approved_by_id.is_some(),
        }),
    )
}

/// Shows the code of whoever agreed once, on the page after this request.
pub async fn with_code(redirect: Redirect, invitation: &Invitation, code: &str) -> laravel::Result<Redirect> {
    let member = match (invitation.user_id, invitation.arrival_id) {
        (Some(id), _) => User::find(id).await?.map(|person| person.name),
        (None, Some(id)) => Arrival::find(id).await?.map(|person| person.name),
        (None, None) => None,
    };
    Ok(redirect.with(
        "invitation_code",
        json!({
            "id": invitation.id,
            "email": invitation.email,
            "member": member,
            "arrived": invitation.arrival_id.is_some(),
            "code": code,
        }),
    ))
}
