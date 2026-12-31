//! People who signed in with their work account at Microsoft and have no role here yet. Whoever
//! is in charge gives them one or turns them away. The trust core decides whose word it takes,
//! the same as for someone who is invited (`tollgate_core::people`).

use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::people::{self as rules, INVITATION_DAYS, Need, Say};

use crate::actions::journal;
use crate::actions::microsoft::{self, PROVIDER, Proven};
use crate::actions::people::{self, Asked, Entered, check_code, named, one_at_a_time, record, replace};
use crate::models::{Arrival, Invitation, InvitationState, Membership, Organization, Role, User};

/// How long someone who doesn't come back is kept.
const KEPT_DAYS: i64 = 30;

/// Where the session keeps who arrived.
const ARRIVED: &str = "arrived";

/// Where someone who came from Microsoft stands.
pub enum Standing {
    /// They have a role, and this account.
    In(User),
    /// Someone in charge decides about them.
    Waits,
    /// A second person agreed to this role and has a code for them.
    Code(Invitation),
    TurnedAway,
    /// Nobody knows them here.
    Unknown,
}

/// Notes that someone came who has no role in `organization`, and keeps who they are for the
/// page where they wait.
pub async fn arrive(session: &Session, organization_id: u64, who: &Proven) -> laravel::Result<()> {
    one_at_a_time(organization_id, async || {
        let long_ago = (laravel::now() - KEPT_DAYS.days()).timestamp();
        Arrival::query()
            .filter(Arrival::organization_id.eq(organization_id) & Arrival::seen_at.lt(long_ago))
            .delete()
            .await?;
        let seen_at = laravel::now().timestamp();
        if let Some(mut known) = Arrival::first_where(Arrival::identity.eq(&who.identity)).await? {
            update!(known {
                name: &who.name,
                email: &who.email,
                guest: who.guest,
                seen_at,
            })
            .await?;
            return Ok(());
        }
        create!(Arrival {
            organization_id,
            identity: &who.identity,
            name: &who.name,
            email: &who.email,
            guest: who.guest,
            seen_at,
        })
        .await?;
        journal::record_organization(
            organization_id,
            "person.arrived",
            json!({
                "person": { "name": who.name, "email": who.email },
                "guest": who.guest,
                "how": PROVIDER,
                "by": null,
            }),
        )
        .await?;
        Ok(())
    })
    .await?;
    session.put(ARRIVED, who);
    Ok(())
}

/// Who arrived in this session, while Microsoft's word for them holds.
pub fn arrived(session: &Session) -> Option<Proven> {
    let who = session.get::<Proven>(ARRIVED)?;
    let seconds = |at: i64| u64::try_from(at).ok();
    let now = laravel::now().timestamp().as_second();
    let hours = laravel::config().section::<crate::config::sso::Sso>().holds_for();
    rules::session_holds(seconds(who.at), seconds(now)?, hours).then_some(who)
}

/// Forgets who arrived, once they are in or have to start again.
pub fn forget(session: &Session) {
    session.forget(ARRIVED);
}

pub async fn standing(organization_id: u64, who: &Proven) -> laravel::Result<Standing> {
    if let Some(user) = microsoft::account_of(&who.identity).await?
        && Membership::role_of(organization_id, user.id).await?.is_some()
    {
        return Ok(Standing::In(user));
    }
    let known = Arrival::organization_id.eq(organization_id) & Arrival::identity.eq(&who.identity);
    let Some(arrival) = Arrival::first_where(known).await? else {
        return Ok(Standing::Unknown);
    };
    if arrival.turned_away_at.is_some() {
        return Ok(Standing::TurnedAway);
    }
    Ok(match asked_for(arrival.id).await? {
        Some(invitation) if invitation.state == InvitationState::Open => Standing::Code(invitation),
        _ => Standing::Waits,
    })
}

/// Everyone of `organization_id` nobody decided about, and whoever was turned away.
pub async fn of(organization_id: u64) -> laravel::Result<Vec<Arrival>> {
    let long_ago = (laravel::now() - KEPT_DAYS.days()).timestamp();
    let all = Arrival::query()
        .filter(Arrival::organization_id.eq(organization_id) & Arrival::seen_at.ge(long_ago))
        .order_by(Arrival::id.asc())
        .get()
        .await?;
    let mut undecided = Vec::new();
    for arrival in all {
        if asked_for(arrival.id).await?.is_none() {
            undecided.push(arrival);
        }
    }
    Ok(undecided)
}

/// What someone in charge asked for `arrival`, while a second person or the code is missing.
async fn asked_for(arrival: u64) -> laravel::Result<Option<Invitation>> {
    let asked = Invitation::query()
        .filter(
            Invitation::arrival_id.eq(arrival)
                & Invitation::state.is_in([InvitationState::Asked, InvitationState::Open])
                & Invitation::expires_at.gt(laravel::now().timestamp()),
        )
        .latest(Invitation::id)
        .first()
        .await?;
    Ok(asked)
}

const GONE: &str = "They don't wait anymore. Someone decided about them, or they didn't come back for a month.";

/// Gives `arrival` a role, or asks for it where a second person has to agree.
pub async fn give_role(arrival: &Arrival, role: Role, by: &User) -> laravel::Result<Result<Asked, String>> {
    one_at_a_time(arrival.organization_id, async || {
        let Some(mut arrival) = Arrival::find(arrival.id).await? else {
            return Ok(Err(GONE.to_string()));
        };
        let organization = Organization::find_or_fail(arrival.organization_id).await?;
        let need = match rules::need_for(Say::default(), role.say(), organization.people().await?) {
            Ok(need) => need,
            Err(refusal) => return Ok(Err(refusal.to_string())),
        };
        if let Some(taken) = address_taken(&arrival).await? {
            return Ok(Err(taken));
        }
        replace(organization.id, Invitation::arrival_id.eq(arrival.id)).await?;
        if need == Need::OnePerson {
            admit(&organization, arrival, role, named(by), Value::Null).await?;
            return Ok(Ok(Asked::Done));
        }
        update!(arrival { turned_away_at: None }).await?;
        let asked = create!(Invitation {
            organization_id: organization.id,
            arrival_id: Some(arrival.id),
            email: &arrival.email,
            role,
            state: InvitationState::Asked,
            asked_by_id: by.id,
            wrong_codes: 0,
            expires_at: laravel::now() + i64::try_from(INVITATION_DAYS).unwrap_or(7).days(),
        })
        .await?;
        record(organization.id, "person.invited", &asked, named(by)).await?;
        Ok(Ok(Asked::Waits(asked)))
    })
    .await
}

/// Someone who arrived enters the code of whoever agreed, and is in.
pub async fn enter(organization_id: u64, who: &Proven, code: &str) -> laravel::Result<Entered<User>> {
    one_at_a_time(organization_id, async || {
        let Standing::Code(mut invitation) = standing(organization_id, who).await? else {
            return Ok(Entered::Gone);
        };
        let Some(arrival) = Arrival::first_where(Arrival::identity.eq(&who.identity)).await? else {
            return Ok(Entered::Gone);
        };
        if let Err(wrong) = check_code(&mut invitation, code).await? {
            return Ok(Entered::WrongCode(wrong));
        }
        if let Some(taken) = address_taken(&arrival).await? {
            return Ok(Entered::WrongCode(taken));
        }
        let organization = Organization::find_or_fail(organization_id).await?;
        let asked_by = named(&User::find_or_fail(invitation.asked_by_id).await?);
        let approved_by = match invitation.approved_by_id {
            Some(id) => User::find(id).await?.as_ref().map(named),
            None => None,
        };
        let user = admit(
            &organization,
            arrival,
            invitation.role,
            asked_by,
            approved_by.unwrap_or_default(),
        )
        .await?;
        Ok(Entered::In(user))
    })
    .await
}

/// Turns someone away. They can't ask again by coming back.
pub async fn turn_away(arrival: &Arrival, by: &User) -> laravel::Result<()> {
    one_at_a_time(arrival.organization_id, async || {
        let Some(mut arrival) = Arrival::find(arrival.id).await? else {
            return Ok(());
        };
        if arrival.turned_away_at.is_some() {
            return Ok(());
        }
        replace(arrival.organization_id, Invitation::arrival_id.eq(arrival.id)).await?;
        update!(arrival {
            turned_away_at: Some(laravel::now().timestamp()),
        })
        .await?;
        journal::record_organization(
            arrival.organization_id,
            "person.turned_away",
            json!({ "person": { "name": arrival.name, "email": arrival.email }, "by": named(by) }),
        )
        .await?;
        Ok(())
    })
    .await
}

/// Why `arrival` can't get an account: someone else has one with their address.
async fn address_taken(arrival: &Arrival) -> laravel::Result<Option<String>> {
    if microsoft::account_of(&arrival.identity).await?.is_some() {
        return Ok(None);
    }
    let taken = User::query().filter(User::email.eq(&arrival.email)).exists().await?;
    Ok(taken.then(|| {
        format!(
            "{} has an account here already. They log in with its password and connect Microsoft on their own page.",
            arrival.email
        )
    }))
}

/// Makes the person of `arrival` a member: with the account they had, or a new one that only
/// Microsoft opens.
async fn admit(
    organization: &Organization,
    arrival: Arrival,
    role: Role,
    by: Value,
    approved_by: Value,
) -> laravel::Result<User> {
    let user = match microsoft::account_of(&arrival.identity).await? {
        Some(user) => user,
        None => {
            create!(User {
                name: &arrival.name,
                email: &arrival.email,
                provider: PROVIDER,
                provider_id: &arrival.identity,
            })
            .await?
        }
    };
    if Membership::role_of(organization.id, user.id).await?.is_none() {
        people::admit(organization, &user, role).await?;
        journal::record_organization(
            organization.id,
            "person.joined",
            json!({
                "person": named(&user),
                "role": role,
                "how": PROVIDER,
                "by": by,
                "approved_by": approved_by,
            }),
        )
        .await?;
    }
    arrival.delete().await?;
    Ok(user)
}
