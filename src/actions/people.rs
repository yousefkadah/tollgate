//! Letting people into an organization, giving them another role and removing them. The
//! trust core decides whose word each takes (`tollgate_core::people`), and the
//! organization's journal says who did what.
//!
//! An invitation is a link that carries a secret. Only the secret's hash is stored, and the
//! link is shown once, so whoever reads the database can't join with it.

use laravel::hash::Password;
use laravel::model::{create, update};
use laravel::time::ToSpan;
use laravel::{cache, db, str};
use serde_json::{Value, json};
use tollgate_core::hash::sha256;
use tollgate_core::people::{self, INVITATION_DAYS, Need, Refusal, Say};

use crate::actions::notifications::app_url;
use crate::actions::{journal, tokens};
use crate::models::{Invitation, InvitationState, Membership, Organization, Project, ProjectPerson, Role, User};

/// What came of asking for a role for someone.
pub enum Asked {
    /// They have it, or had it before.
    Done,
    /// Someone else who approves rules has to agree first.
    Waits(Invitation),
    /// They can join with this link, which is shown only now.
    Link(Invitation, String),
}

/// Asks for `email` to join `organization` with `role`, as `by` or, without one, as whoever
/// runs Tollgate, whose word is enough. An invitation that is still open for the same
/// address is replaced.
pub async fn invite(
    organization: &Organization,
    email: &str,
    role: Role,
    by: Who<'_>,
) -> laravel::Result<Result<Asked, Refusal>> {
    let people = organization.people().await?;
    let need = match people::need_for(Say::default(), role.say(), people) {
        Ok(_) if by.runs_tollgate() => Need::OnePerson,
        Ok(need) => need,
        Err(refusal) => return Ok(Err(refusal)),
    };
    one_at_a_time(organization.id, async || {
        replace(
            organization.id,
            Invitation::email.eq(email) & Invitation::user_id.is_null(),
        )
        .await?;
        let invitation = create!(Invitation {
            organization_id: organization.id,
            email,
            role,
            state: match need {
                Need::OnePerson => InvitationState::Open,
                Need::SecondPerson => InvitationState::Asked,
            },
            asked_by_id: by.id(),
            expires_at: laravel::now() + days().days(),
        })
        .await?;
        record(organization.id, "person.invited", &invitation, by).await?;
        Ok(match need {
            Need::OnePerson => {
                let (invitation, link) = link_for(invitation).await?;
                Ok(Asked::Link(invitation, link))
            }
            Need::SecondPerson => Ok(Asked::Waits(invitation)),
        })
    })
    .await
}

/// Gives a member another role, or asks for it where a second person has to agree.
pub async fn change_role(membership: &Membership, role: Role, by: &User) -> laravel::Result<Result<Asked, Refusal>> {
    one_at_a_time(membership.organization_id, async || {
        let Some(membership) = Membership::find(membership.id).await? else {
            return Ok(Ok(Asked::Done));
        };
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        let before = membership.role;
        let need = match people::need_for(before.say(), role.say(), organization.people().await?) {
            Ok(need) => need,
            Err(refusal) => return Ok(Err(refusal)),
        };
        // Whatever was asked for this person before no longer counts.
        replace(organization.id, Invitation::user_id.eq(membership.user_id)).await?;
        if before == role {
            return Ok(Ok(Asked::Done));
        }
        if let Err(refusal) =
            people::may_take_away(before.say(), Some(role.say()), others_in_charge(&membership).await?)
        {
            return Ok(Err(refusal));
        }
        let person = User::find_or_fail(membership.user_id).await?;
        if need == Need::SecondPerson {
            let asked = create!(Invitation {
                organization_id: organization.id,
                user_id: person.id,
                email: &person.email,
                role,
                state: InvitationState::Asked,
                asked_by_id: by.id,
                expires_at: laravel::now() + days().days(),
            })
            .await?;
            record(organization.id, "person.role_asked", &asked, Who::Person(by)).await?;
            return Ok(Ok(Asked::Waits(asked)));
        }
        set_role(membership, role, by, None).await?;
        Ok(Ok(Asked::Done))
    })
    .await
}

/// `by` agrees to what someone else asked for. Someone new still needs their link, which
/// whoever is in charge makes; a member has their role at once.
pub async fn approve(invitation: &Invitation, by: &User) -> laravel::Result<Result<(), String>> {
    one_at_a_time(invitation.organization_id, async || {
        let Some(mut invitation) = Invitation::find(invitation.id).await? else {
            return Ok(Err(GONE.to_string()));
        };
        if invitation.state != InvitationState::Asked || invitation.expired() {
            return Ok(Err(GONE.to_string()));
        }
        if let Err(refusal) = invitation.approval_by(by).await? {
            return Ok(Err(refusal.to_string()));
        }
        let Some(user_id) = invitation.user_id else {
            update!(invitation {
                state: InvitationState::Open,
                approved_by_id: Some(by.id),
                expires_at: laravel::now() + days().days(),
            })
            .await?;
            record(
                invitation.organization_id,
                "person.approved",
                &invitation,
                Who::Person(by),
            )
            .await?;
            return Ok(Ok(()));
        };
        let member = Membership::organization_id.eq(invitation.organization_id) & Membership::user_id.eq(user_id);
        let Some(membership) = Membership::first_where(member).await? else {
            return Ok(Err("They don't belong to this organization anymore.".to_string()));
        };
        let taken = people::may_take_away(
            membership.role.say(),
            Some(invitation.role.say()),
            others_in_charge(&membership).await?,
        );
        if let Err(refusal) = taken {
            return Ok(Err(refusal.to_string()));
        }
        update!(invitation {
            state: InvitationState::Accepted,
            approved_by_id: Some(by.id),
        })
        .await?;
        let asker = User::find_or_fail(invitation.asked_by_id).await?;
        set_role(membership, invitation.role, &asker, Some(by)).await?;
        Ok(Ok(()))
    })
    .await
}

const GONE: &str = "This doesn't wait anymore. Someone decided about it, or it ended.";

/// Takes an invitation back, or turns down what someone asked for. Its link stops working.
pub async fn withdraw(invitation: &Invitation, by: &User) -> laravel::Result<()> {
    one_at_a_time(invitation.organization_id, async || {
        let Some(invitation) = Invitation::find(invitation.id).await? else {
            return Ok(());
        };
        let asked = invitation.state == InvitationState::Asked;
        if !asked && invitation.state != InvitationState::Open {
            return Ok(());
        }
        let kind = if asked && invitation.asked_by_id != by.id {
            "person.declined"
        } else {
            "person.withdrawn"
        };
        replace(invitation.organization_id, Invitation::id.eq(invitation.id)).await?;
        record(invitation.organization_id, kind, &invitation, Who::Person(by)).await
    })
    .await
}

/// A new link for an open invitation. The one before it stops working.
pub async fn new_link(invitation: &Invitation, by: &User) -> laravel::Result<Option<String>> {
    one_at_a_time(invitation.organization_id, async || {
        let Some(mut invitation) = Invitation::find(invitation.id).await? else {
            return Ok(None);
        };
        if invitation.state != InvitationState::Open || invitation.user_id.is_some() {
            return Ok(None);
        }
        update!(invitation {
            expires_at: laravel::now() + days().days(),
        })
        .await?;
        let (invitation, link) = link_for(invitation).await?;
        record(
            invitation.organization_id,
            "person.link_made",
            &invitation,
            Who::Person(by),
        )
        .await?;
        Ok(Some(link))
    })
    .await
}

/// The invitation whose link carries `secret`, while it works.
pub async fn invited(secret: &str) -> laravel::Result<Option<Invitation>> {
    let found = Invitation::first_where(
        Invitation::link_hash.eq(sha256(secret.as_bytes()).to_hex()) & Invitation::state.eq(InvitationState::Open),
    )
    .await?;
    Ok(found.filter(|invitation| !invitation.expired()))
}

/// Who opens an invitation: someone who has an account, or who makes one for it now.
pub enum Joins<'a> {
    Has(&'a User),
    New { name: &'a str, password: &'a Password },
}

/// Lets the holder of `secret` in. `None` if the link doesn't work anymore, isn't for this
/// person, or its address got an account meanwhile.
pub async fn join(secret: &str, who: Joins<'_>) -> laravel::Result<Option<(User, Organization)>> {
    let Some(invitation) = invited(secret).await? else {
        return Ok(None);
    };
    one_at_a_time(invitation.organization_id, async || {
        let Some(mut invitation) = invited(secret).await? else {
            return Ok(None);
        };
        let organization = Organization::find_or_fail(invitation.organization_id).await?;
        // Switched on since: people come in there now.
        if organization.people().await?.single_sign_on {
            return Ok(None);
        }
        let known = User::first_where(User::email.eq(&invitation.email)).await?;
        let user = match (who, known) {
            (Joins::Has(user), _) if user.email == invitation.email => user.clone(),
            (Joins::New { name, password }, None) => {
                create!(User {
                    name,
                    email: &invitation.email,
                    password,
                })
                .await?
            }
            _ => return Ok(None),
        };
        update!(invitation {
            state: InvitationState::Accepted,
            link_hash: None::<String>,
        })
        .await?;
        if Membership::role_of(organization.id, user.id).await?.is_none() {
            admit(&organization, &user, invitation.role).await?;
            journal::record_organization(
                organization.id,
                "person.joined",
                json!({
                    "person": named(&user),
                    "role": invitation.role,
                    "invitation": invitation.id,
                    "by": named(&user),
                }),
            )
            .await?;
        }
        Ok(Some((user, organization)))
    })
    .await
}

/// Makes `user` a member of `organization`. From the second one on it isn't one person's
/// own, whoever leaves later. Callers record it.
pub async fn admit(organization: &Organization, user: &User, role: Role) -> laravel::Result<Membership> {
    let membership = create!(Membership {
        organization_id: organization.id,
        user_id: user.id,
        role,
    })
    .await?;
    remember_others(organization.id).await?;
    Ok(membership)
}

/// Ends a membership, with the projects that name the person. Their tokens end too once
/// they belong nowhere. Callers record it.
pub async fn end(membership: Membership) -> laravel::Result<()> {
    let (organization_id, user_id) = (membership.organization_id, membership.user_id);
    remember_others(organization_id).await?;
    replace(organization_id, Invitation::user_id.eq(user_id)).await?;
    let projects = Project::query()
        .filter(Project::organization_id.eq(organization_id))
        .pluck(Project::id)
        .await?;
    ProjectPerson::query()
        .filter(ProjectPerson::user_id.eq(user_id) & ProjectPerson::project_id.is_in(projects))
        .delete()
        .await?;
    membership.delete().await?;
    if !Membership::query()
        .filter(Membership::user_id.eq(user_id))
        .exists()
        .await?
    {
        tokens::end_all(user_id).await?;
    }
    Ok(())
}

/// Removes someone. It takes no second person, since it has to be quick.
pub async fn remove(membership: &Membership, by: &User) -> laravel::Result<Result<(), Refusal>> {
    one_at_a_time(membership.organization_id, async || {
        let Some(membership) = Membership::find(membership.id).await? else {
            return Ok(Ok(()));
        };
        if let Err(refusal) = people::may_take_away(membership.role.say(), None, others_in_charge(&membership).await?) {
            return Ok(Err(refusal));
        }
        let organization_id = membership.organization_id;
        let person = User::find_or_fail(membership.user_id).await?;
        let role = membership.role;
        end(membership).await?;
        journal::record_organization(
            organization_id,
            "person.removed",
            json!({ "person": named(&person), "role": role, "by": named(by) }),
        )
        .await?;
        Ok(Ok(()))
    })
    .await
}

/// Says `organization` is one person's own again. Only for whoever runs Tollgate, and only
/// while one person belongs to it.
pub async fn work_alone(organization: &mut Organization) -> laravel::Result<bool> {
    if organization.people().await?.members != 1 {
        return Ok(false);
    }
    if organization.shared_at.is_some() {
        update!(organization { shared_at: None }).await?;
        journal::record_organization(organization.id, "organization.one_person", json!({ "by": null })).await?;
    }
    Ok(true)
}

/// Whoever acts: a person, or whoever runs Tollgate, at its terminal. The latter still names
/// the chief engineer it stands beside, since every invitation has someone who answers for it.
#[derive(Clone, Copy)]
pub enum Who<'a> {
    Person(&'a User),
    RunsTollgate { beside: &'a User },
}

impl Who<'_> {
    fn id(self) -> u64 {
        match self {
            Who::Person(user) | Who::RunsTollgate { beside: user } => user.id,
        }
    }

    fn runs_tollgate(self) -> bool {
        matches!(self, Who::RunsTollgate { .. })
    }

    /// As the journal names them: nobody for whoever runs Tollgate.
    fn named(self) -> Value {
        match self {
            Who::Person(user) => named(user),
            Who::RunsTollgate { .. } => Value::Null,
        }
    }
}

/// A person as the journal names them.
pub fn named(user: &User) -> Value {
    json!({ "id": user.id, "name": user.name })
}

/// How many others are in charge of the organization `membership` is in.
pub async fn others_in_charge(membership: &Membership) -> laravel::Result<u64> {
    let roles = Membership::query()
        .filter(Membership::organization_id.eq(membership.organization_id) & Membership::id.ne(membership.id))
        .pluck(Membership::role)
        .await?;
    Ok(roles.into_iter().filter(|role| role.manages_people()).count() as u64)
}

async fn set_role(
    mut membership: Membership,
    role: Role,
    by: &User,
    approved_by: Option<&User>,
) -> laravel::Result<()> {
    let before = membership.role;
    update!(membership { role }).await?;
    let person = User::find_or_fail(membership.user_id).await?;
    journal::record_organization(
        membership.organization_id,
        "person.role_changed",
        json!({
            "person": named(&person),
            "from": before,
            "to": role,
            "by": named(by),
            "approved_by": approved_by.map(named),
        }),
    )
    .await?;
    Ok(())
}

async fn record(organization_id: u64, kind: &str, invitation: &Invitation, by: Who<'_>) -> laravel::Result<()> {
    let person = match invitation.user_id {
        Some(id) => named(&User::find_or_fail(id).await?),
        None => json!({ "email": invitation.email }),
    };
    journal::record_organization(
        organization_id,
        kind,
        json!({ "person": person, "role": invitation.role, "invitation": invitation.id, "by": by.named() }),
    )
    .await?;
    Ok(())
}

async fn link_for(mut invitation: Invitation) -> laravel::Result<(Invitation, String)> {
    let secret = str::random(48);
    update!(invitation {
        link_hash: Some(sha256(secret.as_bytes()).to_hex()),
    })
    .await?;
    let link = format!("{}/join/{secret}", app_url());
    Ok((invitation, link))
}

/// Withdraws what is asked for or open among `which`.
async fn replace(organization_id: u64, which: db::Condition) -> laravel::Result<()> {
    update!(Invitation::query().filter(
        Invitation::organization_id.eq(organization_id)
            & which
            & Invitation::state.is_in([InvitationState::Asked, InvitationState::Open])
    ) {
        state: InvitationState::Withdrawn,
        link_hash: None::<String>,
    })
    .await?;
    Ok(())
}

/// Notes that `user` signed in, and how. Where several people work, the journal says so too.
pub async fn signed_in(user: &User, how: &str) -> laravel::Result<()> {
    update!(User::query().filter(User::id.eq(user.id)) {
        signed_in_at: Some(laravel::now().timestamp()),
    })
    .await?;
    for membership in Membership::of(user).await? {
        if !Organization::people_of(membership.organization_id).await?.alone() {
            journal::record_organization(
                membership.organization_id,
                "person.signed_in",
                json!({ "by": named(user), "how": how }),
            )
            .await?;
        }
    }
    Ok(())
}

/// Remembers that several people belong to the organization, which nobody undoes by removing
/// the others.
async fn remember_others(organization_id: u64) -> laravel::Result<()> {
    let members = Membership::query()
        .filter(Membership::organization_id.eq(organization_id))
        .count()
        .await?;
    if members > 1 {
        update!(Organization::query().filter(Organization::id.eq(organization_id) & Organization::shared_at.is_null()) {
            shared_at: Some(laravel::now().timestamp()),
        })
        .await?;
    }
    Ok(())
}

/// Two people changing who belongs at the same moment could leave nobody in charge, so
/// these go one after the other, each all or nothing.
async fn one_at_a_time<T: Send>(
    organization_id: u64,
    work: impl AsyncFnOnce() -> laravel::Result<T> + Send,
) -> laravel::Result<T> {
    cache::lock(&format!("people:{organization_id}"), 1.minutes())?
        .block(10.seconds())
        .get(async || db::transaction(async |_tx| work().await).await)
        .await
}

fn days() -> i64 {
    i64::try_from(INVITATION_DAYS).unwrap_or(7)
}
