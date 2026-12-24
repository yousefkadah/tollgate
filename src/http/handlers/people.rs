use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::people::{Need, Say, need_for};
use tollgate_core::solo::People;

use crate::actions::second_step;
use crate::models::{
    ApiToken, Invitation, InvitationPolicy, InvitationState, Membership, Organization, OrganizationPolicy, Project,
    ProjectPerson, Role, User,
};

/// Everyone in the person's organizations, what each may do, and who was asked in. Someone in
/// charge changes it here.
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let mut organizations = Vec::new();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        organizations.push(shown(&organization, &user).await?);
    }
    let roles: Vec<Value> = Role::ALL.into_iter().map(may).collect();
    // Made by the request before this one, and never shown again.
    let link: Option<Value> = request.session()?.get("invitation_link");
    Ok(inertia::render("People/Index", props! { organizations, roles, link }))
}

async fn shown(organization: &Organization, user: &User) -> laravel::Result<Value> {
    let may_manage = user.can(OrganizationPolicy::manage_people, organization).await?;
    let people = organization.people().await?;
    let memberships = Membership::query()
        .filter(Membership::organization_id.eq(organization.id))
        .order_by(Membership::id.asc())
        .get()
        .await?;
    let ids: Vec<u64> = memberships.iter().map(|one| one.user_id).collect();
    let users: BTreeMap<u64, User> = User::query()
        .filter(User::id.is_in(ids.clone()))
        .get()
        .await?
        .into_iter()
        .map(|one| (one.id, one))
        .collect();
    let mut tokens: BTreeMap<u64, Vec<ApiToken>> = BTreeMap::new();
    if may_manage {
        for token in ApiToken::query()
            .filter(ApiToken::user_id.is_in(ids.clone()))
            .latest(ApiToken::id)
            .get()
            .await?
        {
            tokens.entry(token.user_id).or_default().push(token);
        }
    }
    let limited = Project::kept()
        .filter(Project::organization_id.eq(organization.id) & Project::limited.eq(true))
        .get()
        .await?;
    let mut named: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for one in ProjectPerson::query()
        .filter(ProjectPerson::project_id.is_in(limited.iter().map(|project| project.id).collect::<Vec<_>>()))
        .get()
        .await?
    {
        named.entry(one.user_id).or_default().push(one.project_id);
    }
    let members: Vec<Value> = memberships
        .iter()
        .filter_map(|membership| {
            let person = users.get(&membership.user_id)?;
            Some(json!({
                "id": membership.id,
                "user_id": person.id,
                "name": person.name,
                "email": (may_manage || person.id == user.id).then_some(&person.email),
                "you": person.id == user.id,
                "role": membership.role,
                "joined": membership.created_at,
                "signed_in": may_manage.then_some(person.signed_in_at).flatten(),
                "single_sign_on": person.vouched_for(),
                "two_steps": second_step::on(person),
                "tokens": tokens.get(&person.id).cloned().unwrap_or_default(),
                // How many of the projects that aren't for everyone this person sees.
                "limited_projects": if membership.role.sees_every_project() {
                    limited.len()
                } else {
                    named.get(&person.id).map_or(0, Vec::len)
                },
            }))
        })
        .collect();
    Ok(json!({
        "id": organization.id,
        "name": organization.name,
        "alone": people.alone(),
        "single_sign_on": people.single_sign_on,
        "may_manage": may_manage,
        "members": members,
        "limited": limited.len(),
        "second_person": second_person(people),
        "invitations": invitations(organization, user).await?,
    }))
}

/// The roles that take a second person's word, for someone new and for someone who has each
/// role now, as the trust core answers.
fn second_person(people: People) -> Value {
    let from = |before: Say| -> Vec<Role> {
        Role::ALL
            .into_iter()
            .filter(|role| need_for(before, role.say(), people) == Ok(Need::SecondPerson))
            .collect()
    };
    let members: BTreeMap<&str, Vec<Role>> = Role::ALL
        .into_iter()
        .map(|role| (role.label(), from(role.say())))
        .collect();
    json!({ "new": from(Say::default()), "members": members })
}

/// What waits for a second person or for the person who was asked in, newest first. Only for
/// those who may decide about it.
async fn invitations(organization: &Organization, user: &User) -> laravel::Result<Vec<Value>> {
    let waiting = Invitation::query()
        .filter(
            Invitation::organization_id.eq(organization.id)
                & Invitation::state.is_in([InvitationState::Asked, InvitationState::Open]),
        )
        .latest(Invitation::id)
        .with(Invitation::asked_by)
        .get()
        .await?;
    let mut shown = Vec::new();
    for invitation in waiting {
        if !user.can(InvitationPolicy::withdraw, &invitation).await? {
            continue;
        }
        let asked = invitation.state == InvitationState::Asked;
        let member = match invitation.user_id {
            Some(id) => User::find(id).await?.map(|person| person.name),
            None => None,
        };
        let from = match invitation.user_id {
            Some(id) => Membership::role_of(organization.id, id).await?,
            None => None,
        };
        shown.push(json!({
            "id": invitation.id,
            "email": invitation.email,
            // A member who gets another role, rather than someone new.
            "member": member,
            "from": from,
            "role": invitation.role,
            "state": invitation.state,
            "expired": invitation.expired(),
            "until": invitation.expires_at,
            "wants_link": invitation.wants_link(),
            "asked_by": invitation.asked_by.name,
            "yours": invitation.asked_by_id == user.id,
            "may_approve": asked && !invitation.expired() && user.can(InvitationPolicy::approve, &invitation).await?,
            "may_share": !asked && user.can(InvitationPolicy::share, &invitation).await?,
        }));
    }
    Ok(shown)
}

/// What a role may do, as the checks behind every page ask it.
pub fn may(role: Role) -> Value {
    json!({
        "role": role,
        "sees_every_project": role.sees_every_project(),
        "starts_runs": role.starts_runs(),
        "approves_changes": role.approves_changes(),
        "proposes_rules": role.proposes_rules(),
        "approves_rules": role.approves_rules(),
        "manages_integrations": role.manages_integrations(),
        "manages_people": role.manages_people(),
        "reads_activity": role.reads_activity(),
    })
}
