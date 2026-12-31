use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::people::{Need, Say, need_for};
use tollgate_core::solo::People;

use crate::actions::{arrivals, doors, github_sign_in, second_step};
use crate::config::sso::Sso;
use crate::models::{
    ApiToken, Arrival, Door, Invitation, InvitationPolicy, InvitationState, Membership, Organization,
    OrganizationPolicy, Project, ProjectPerson, Role, SignInApp, SignInAppPolicy, User,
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
    let session = request.session()?;
    let link: Option<Value> = session.get("invitation_link");
    let code: Option<Value> = session.get("invitation_code");
    Ok(inertia::render(
        "People/Index",
        props! { organizations, roles, link, code, hours => laravel::config().section::<Sso>().holds_for() },
    ))
}

async fn shown(organization: &Organization, user: &User) -> laravel::Result<Value> {
    let may_manage = user.can(OrganizationPolicy::manage_people, organization).await?;
    let people = organization.people().await?;
    let sees_every = organization.role_of(user).await?.is_some_and(Role::sees_every_project);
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
                "door": person.door(),
                // Whose account is easier to get into is nobody else's business.
                "two_steps": (may_manage || person.id == user.id).then(|| second_step::on(person)),
                "tokens": tokens.get(&person.id).cloned().unwrap_or_default(),
                // How many of the projects that aren't for everyone this person sees. That
                // there are any is only for those who see them all.
                "limited_projects": sees_every.then(|| {
                    if membership.role.sees_every_project() {
                        limited.len()
                    } else {
                        named.get(&person.id).map_or(0, Vec::len)
                    }
                }),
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
        "limited": if sees_every { limited.len() } else { 0 },
        "second_person": second_person(people),
        // Whether the company's Microsoft and its GitHub are on here, off, or can't be.
        "doors": if may_manage { Some(states_of(organization).await?) } else { None },
        "invites": !people.single_sign_on && doors::gives_passwords().await?,
        // The apps at Microsoft and GitHub that wait for a second person.
        "asked_apps": waiting_apps(organization, user).await?,
        "arrivals": if may_manage { arrived(organization).await? } else { Vec::new() },
        "invitations": invitations(organization, user).await?,
        "your_role": your_role(organization, user).await?,
    }))
}

/// The apps that are to let people in once someone agrees, for whoever could say yes or no to
/// them.
async fn waiting_apps(organization: &Organization, user: &User) -> laravel::Result<Vec<Value>> {
    let mut waiting = Vec::new();
    for door in Door::ALL {
        let asked = doors::setup(door)
            .await?
            .asked
            .filter(|app| app.organization_id == organization.id && app.tried_at.is_some());
        if let Some(app) = asked
            && user.can(SignInAppPolicy::decline, &app).await?
        {
            waiting.push(asked_app(&app, user).await?);
        }
    }
    Ok(waiting)
}

/// An app someone asked for, as `user` sees it.
pub async fn asked_app(app: &SignInApp, user: &User) -> laravel::Result<Value> {
    let asker = match app.asked_by_id {
        Some(id) => User::find(id).await?.map(|asker| asker.name),
        None => None,
    };
    let tried = app.tried_at.is_some();
    let works_with = match app.door {
        Door::Github => {
            let organization = Organization::find_or_fail(app.organization_id).await?;
            github_sign_in::works_with_others(&organization, &app.named).await?
        }
        Door::Microsoft => Vec::new(),
    };
    Ok(json!({
        "id": app.id,
        "door": app.door,
        "named": app.named,
        "company": app.company,
        "app_id": app.client_id,
        "page": app.page_url,
        "instead_of": doors::there(app.door).await?.in_force.map(|one| one.client_id),
        "tried": tried,
        "asked_by": asker,
        "yours": app.asked_by_id == Some(user.id),
        "may_approve": tried && user.can(SignInAppPolicy::approve, app).await?,
        "stale": doors::stale(app).await?,
        // The accounts the repositories come from, if the app is at another one.
        "works_with": works_with,
        "stamp": app.stamp(),
    }))
}

/// Whether `door` is on, waits for a second person, waits to be tried, or is off. Nothing where
/// it can't be set up.
pub async fn state_of(organization: &Organization, door: Door) -> laravel::Result<Option<&'static str>> {
    if laravel::config().section::<Sso>().enabled() {
        return Ok(None);
    }
    let Some(setup) = doors::setup(door).await?.seen_by(organization.id) else {
        return Ok(None);
    };
    Ok(match (&setup.in_force, &setup.asked) {
        (Some(_), _) => Some("on"),
        (None, Some(asked)) if asked.tried_at.is_some() => Some("waits"),
        (None, Some(_)) => Some("untried"),
        (None, None) => Some("off"),
    })
}

async fn states_of(organization: &Organization) -> laravel::Result<Value> {
    let mut states = BTreeMap::new();
    for door in Door::ALL {
        states.insert(door.key(), state_of(organization, door).await?);
    }
    Ok(json!(states))
}

/// Who came from Microsoft or GitHub and has no role, and who was turned away.
async fn arrived(organization: &Organization) -> laravel::Result<Vec<Value>> {
    Ok(arrivals::of(organization.id)
        .await?
        .into_iter()
        .map(|arrival| {
            json!({
                "id": arrival.id,
                "door": arrival.door,
                "name": arrival.name,
                "email": arrival.email,
                "login": arrival.login,
                "guest": arrival.guest,
                "seen": arrival.seen_at,
                "turned_away": arrival.turned_away_at.is_some(),
            })
        })
        .collect())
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
        let arrived = match invitation.arrival_id {
            Some(id) => Arrival::find(id).await?.map(|person| {
                json!({
                    "door": person.door,
                    "name": person.name,
                    "login": person.login,
                    "guest": person.guest,
                })
            }),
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
            // Someone who signed in at Microsoft or GitHub, who needs no link.
            "arrived": arrived,
            "from": from,
            "role": invitation.role,
            "state": invitation.state,
            "expired": invitation.expired(),
            "until": invitation.expires_at,
            "wants_link": invitation.wants_link(),
            // Whoever agreed, who has the code the person needs.
            "agreed_by": match invitation.approved_by_id {
                Some(id) => User::find(id).await?.map(|person| person.name),
                None => None,
            },
            "may_make_code": !asked && user.can(InvitationPolicy::make_code, &invitation).await?,
            "asked_by": invitation.asked_by.name,
            "yours": invitation.asked_by_id == user.id,
            "may_approve": asked && !invitation.expired() && user.can(InvitationPolicy::approve, &invitation).await?,
            "may_share": !asked
                && invitation.takes_link()
                && user.can(InvitationPolicy::share, &invitation).await?,
        }));
    }
    Ok(shown)
}

/// The role a second person agreed to for `user`, until they enter that person's code.
async fn your_role(organization: &Organization, user: &User) -> laravel::Result<Option<Value>> {
    let offered = Invitation::query()
        .filter(Invitation::organization_id.eq(organization.id) & Invitation::user_id.eq(user.id))
        .latest(Invitation::id)
        .first()
        .await?;
    let Some(offered) = offered.filter(|offered| offered.wants_code_of(user)) else {
        return Ok(None);
    };
    let agreed_by = match offered.approved_by_id {
        Some(id) => User::find(id).await?.map(|person| person.name),
        None => None,
    };
    Ok(Some(json!({
        "id": offered.id,
        "role": offered.role,
        "agreed_by": agreed_by,
        "until": offered.expires_at,
    })))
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
