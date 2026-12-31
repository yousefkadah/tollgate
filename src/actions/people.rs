//! Letting people into an organization, giving them another role and removing them. The
//! trust core decides whose word each takes (`tollgate_core::people`), and the
//! organization's journal says who did what.
//!
//! An invitation is a link that carries a secret. Only the secret's hash is stored, and the
//! link is shown once, so whoever reads the database can't join with it. The code of a
//! second person who agreed is kept the same way.

use laravel::hash::Password;
use laravel::model::{create, update};
use laravel::time::{Timestamp, ToSpan};
use laravel::{cache, db, str};
use serde_json::{Value, json};
use tollgate_core::hash::{Digest, sha256};
use tollgate_core::people::{self, INVITATION_DAYS, Need, Refusal, Say, Tried};

use crate::actions::doors;
use crate::actions::notifications::app_url;
use crate::actions::{journal, tokens};
use crate::models::{
    Arrival, Invitation, InvitationState, Membership, Organization, Project, ProjectPerson, Role, User,
};
use crate::support::{artifacts::digest, heap};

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
    one_at_a_time(organization.id, async || {
        // Someone may have joined since the page was opened, so this is asked in here.
        let people = Organization::people_of(organization.id).await?;
        let need = match people::need_for(Say::default(), role.say(), people) {
            Ok(_) if by.runs_tollgate() => Need::OnePerson,
            Ok(need) => need,
            Err(refusal) => return Ok(Err(refusal)),
        };
        replace(
            organization.id,
            Invitation::email.eq(email) & Invitation::user_id.is_null() & Invitation::arrival_id.is_null(),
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
            wrong_codes: 0,
            expires_at: laravel::now() + days().days(),
        })
        .await?;
        record(organization.id, "person.invited", &invitation, by.named()).await?;
        Ok(match need {
            Need::OnePerson => {
                let (invitation, link) = link_for(invitation, by.id()).await?;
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
                wrong_codes: 0,
                expires_at: laravel::now() + days().days(),
            })
            .await?;
            record(organization.id, "person.role_asked", &asked, named(by)).await?;
            return Ok(Ok(Asked::Waits(asked)));
        }
        set_role(membership, role, by, None).await?;
        Ok(Ok(Asked::Done))
    })
    .await
}

/// `by` agrees to what someone else asked for, and gets the code that makes it hold. It is
/// shown only now, for them to tell the person themselves. Someone new needs a link too,
/// which someone else in charge makes.
pub async fn approve(invitation: &Invitation, by: &User) -> laravel::Result<Result<String, String>> {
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
        update!(invitation {
            state: InvitationState::Open,
            approved_by_id: Some(by.id),
            expires_at: laravel::now() + days().days(),
        })
        .await?;
        record(invitation.organization_id, "person.approved", &invitation, named(by)).await?;
        code_for(invitation).await.map(Ok)
    })
    .await
}

/// Another code for whoever agreed, when the first got lost or was guessed at. The one
/// before it stops working. Callers check it is them.
pub async fn new_code(invitation: &Invitation, by: &User) -> laravel::Result<Option<String>> {
    one_at_a_time(invitation.organization_id, async || {
        let Some(invitation) = Invitation::find(invitation.id).await? else {
            return Ok(None);
        };
        if invitation.state != InvitationState::Open || invitation.expired() || invitation.approved_by_id != Some(by.id)
        {
            return Ok(None);
        }
        record(invitation.organization_id, "person.code_made", &invitation, named(by)).await?;
        code_for(invitation).await.map(Some)
    })
    .await
}

/// What came of using a link or a code.
pub enum Entered<T> {
    In(T),
    /// It isn't open anymore, or isn't for this person.
    Gone,
    /// The code is wrong, as this says to whoever gave it.
    WrongCode(String),
}

/// A member takes the role someone asked for and a second person agreed to, with the code
/// that person told them.
pub async fn accept(invitation: &Invitation, user: &User, code: &str) -> laravel::Result<Entered<Role>> {
    one_at_a_time(invitation.organization_id, async || {
        let Some(mut invitation) = Invitation::find(invitation.id).await? else {
            return Ok(Entered::Gone);
        };
        if !invitation.wants_code_of(user) {
            return Ok(Entered::Gone);
        }
        let member = Membership::organization_id.eq(invitation.organization_id) & Membership::user_id.eq(user.id);
        let Some(membership) = Membership::first_where(member).await? else {
            return Ok(Entered::Gone);
        };
        if let Err(wrong) = check_code(&mut invitation, code).await? {
            return Ok(Entered::WrongCode(wrong));
        }
        let role = invitation.role;
        let taken = people::may_take_away(
            membership.role.say(),
            Some(role.say()),
            others_in_charge(&membership).await?,
        );
        if let Err(refusal) = taken {
            return Ok(Entered::WrongCode(refusal.to_string()));
        }
        update!(invitation {
            state: InvitationState::Accepted,
            code_hash: None::<String>,
        })
        .await?;
        let asker = User::find_or_fail(invitation.asked_by_id).await?;
        let approver = match invitation.approved_by_id {
            Some(id) => User::find(id).await?,
            None => None,
        };
        set_role(membership, role, &asker, approver.as_ref()).await?;
        Ok(Entered::In(role))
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
        record(invitation.organization_id, kind, &invitation, named(by)).await
    })
    .await
}

/// A new link for an open invitation, or `None` if it isn't open. The one before it stops
/// working. An invitation nobody had to agree to, because its maker still worked alone,
/// works until it ends, but isn't renewed that way once others are here.
pub async fn new_link(invitation: &Invitation, by: &User) -> laravel::Result<Option<Asked>> {
    one_at_a_time(invitation.organization_id, async || {
        let Some(mut invitation) = Invitation::find(invitation.id).await? else {
            return Ok(None);
        };
        if invitation.state != InvitationState::Open || !invitation.takes_link() {
            return Ok(None);
        }
        let people = Organization::people_of(invitation.organization_id).await?;
        let agreed = invitation.approved_by_id.is_some();
        match people::need_for(Say::default(), invitation.role.say(), people) {
            Err(_) => return Ok(None),
            Ok(Need::SecondPerson) if !agreed => {
                update!(invitation {
                    state: InvitationState::Asked,
                    asked_by_id: by.id,
                    link_hash: None::<String>,
                    expires_at: laravel::now() + days().days(),
                })
                .await?;
                record(invitation.organization_id, "person.invited", &invitation, named(by)).await?;
                return Ok(Some(Asked::Waits(invitation)));
            }
            Ok(_) => {}
        }
        update!(invitation {
            expires_at: laravel::now() + days().days(),
        })
        .await?;
        let (invitation, link) = link_for(invitation, by.id).await?;
        record(invitation.organization_id, "person.link_made", &invitation, named(by)).await?;
        Ok(Some(Asked::Link(invitation, link)))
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

/// Lets the holder of `secret` in, with the `code` of whoever agreed where someone had to.
/// The link is gone if it ended, isn't for this person, or its address got an account
/// meanwhile.
pub async fn join(secret: &str, who: Joins<'_>, code: &str) -> laravel::Result<Entered<(User, Organization)>> {
    match who {
        // Connecting their account to another service meanwhile would bring that into this one.
        Joins::Has(user) => alone_with(user.id, async || let_join(secret, who, code).await).await,
        Joins::New { .. } => let_join(secret, who, code).await,
    }
}

async fn let_join(secret: &str, who: Joins<'_>, code: &str) -> laravel::Result<Entered<(User, Organization)>> {
    let Some(invitation) = invited(secret).await? else {
        return Ok(Entered::Gone);
    };
    one_at_a_time(invitation.organization_id, async || {
        let Some(mut invitation) = invited(secret).await? else {
            return Ok(Entered::Gone);
        };
        let organization = Organization::find_or_fail(invitation.organization_id).await?;
        // Switched on since: people come in there now.
        let account = matches!(who, Joins::New { .. });
        if organization.people().await?.single_sign_on || (account && !doors::gives_passwords().await?) {
            return Ok(Entered::Gone);
        }
        let known = User::first_where(User::email.eq(&invitation.email)).await?;
        let theirs = match (&who, &known) {
            // An identity provider speaks for one organization. Whoever it signs in would
            // bring it into this one as well.
            (Joins::Has(user), Some(known)) => user.id == known.id && !known.vouched_for(),
            (Joins::Has(_), None) => false,
            (Joins::New { .. }, known) => known.is_none(),
        };
        if !theirs {
            return Ok(Entered::Gone);
        }
        if invitation.approved_by_id.is_some()
            && let Err(wrong) = check_code(&mut invitation, code).await?
        {
            return Ok(Entered::WrongCode(wrong));
        }
        let user = match who {
            Joins::Has(user) => user.clone(),
            Joins::New { name, password } => {
                create!(User {
                    name,
                    email: &invitation.email,
                    password,
                })
                .await?
            }
        };
        update!(invitation {
            state: InvitationState::Accepted,
            link_hash: None::<String>,
            code_hash: None::<String>,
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
        Ok(Entered::In((user, organization)))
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

/// Ends a membership, with the projects that name the person and the invitations they had a
/// hand in. Their tokens end too once they belong nowhere. Callers record it.
pub async fn end(membership: Membership) -> laravel::Result<()> {
    let (organization_id, user_id) = (membership.organization_id, membership.user_id);
    remember_others(organization_id).await?;
    replace(organization_id, Invitation::user_id.eq(user_id)).await?;
    withdraw_all_of(organization_id, user_id).await?;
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

/// Withdraws every invitation `user_id` asked for, agreed to or made the link of. Someone who
/// no longer has a say in who comes in leaves none of them behind, least of all one for
/// themselves.
async fn withdraw_all_of(organization_id: u64, user_id: u64) -> laravel::Result<()> {
    let theirs = || {
        Invitation::asked_by_id.eq(user_id)
            | Invitation::approved_by_id.eq(user_id)
            | Invitation::link_made_by_id.eq(user_id)
    };
    let waiting = Invitation::query()
        .filter(
            Invitation::organization_id.eq(organization_id)
                & theirs()
                & Invitation::state.is_in([InvitationState::Asked, InvitationState::Open]),
        )
        .get()
        .await?;
    replace(organization_id, theirs()).await?;
    for invitation in waiting {
        record(organization_id, "person.withdrawn", &invitation, Value::Null).await?;
    }
    Ok(())
}

/// Gives `membership` another role. Invitations go with a say they came from. Callers
/// record it.
pub async fn put_in_role(membership: &mut Membership, role: Role) -> laravel::Result<()> {
    let (before, after) = (membership.role.say(), role.say());
    update!(membership { role }).await?;
    if (before.charge && !after.charge) || (before.rules && !after.rules) {
        withdraw_all_of(membership.organization_id, membership.user_id).await?;
    }
    Ok(())
}

async fn set_role(
    mut membership: Membership,
    role: Role,
    by: &User,
    approved_by: Option<&User>,
) -> laravel::Result<()> {
    let before = membership.role;
    put_in_role(&mut membership, role).await?;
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

/// Writes down what happened to an invitation. `by` is null where Tollgate did it.
pub(super) async fn record(
    organization_id: u64,
    kind: &str,
    invitation: &Invitation,
    by: Value,
) -> laravel::Result<()> {
    let person = match (invitation.user_id, invitation.arrival_id) {
        (Some(id), _) => named(&User::find_or_fail(id).await?),
        (None, Some(id)) => json!({ "name": Arrival::find_or_fail(id).await?.name, "email": invitation.email }),
        (None, None) => json!({ "email": invitation.email }),
    };
    journal::record_organization(
        organization_id,
        kind,
        json!({ "person": person, "role": invitation.role, "invitation": invitation.id, "by": by }),
    )
    .await?;
    Ok(())
}

async fn link_for(mut invitation: Invitation, maker: u64) -> laravel::Result<(Invitation, String)> {
    let secret = str::random(48);
    update!(invitation {
        link_hash: Some(sha256(secret.as_bytes()).to_hex()),
        link_made_by_id: Some(maker),
    })
    .await?;
    let link = format!("{}/join/{secret}", app_url());
    Ok((invitation, link))
}

async fn code_for(mut invitation: Invitation) -> laravel::Result<String> {
    let letters = str::random(10).to_lowercase();
    let code = format!("{}-{}", &letters[..5], &letters[5..]);
    update!(invitation {
        code_hash: Some(hash_of(&code).to_hex()),
        wrong_codes: 0,
    })
    .await?;
    Ok(code)
}

/// A code as people type it: with or without the dash, in either case.
fn hash_of(code: &str) -> Digest {
    let plain: String = code.chars().filter(char::is_ascii_alphanumeric).collect();
    sha256(plain.to_ascii_lowercase().as_bytes())
}

/// Whether `code` is the one whoever agreed got. A wrong one counts, and after a few the
/// right one doesn't open it either.
pub(super) async fn check_code(invitation: &mut Invitation, code: &str) -> laravel::Result<Result<(), String>> {
    if code.trim().is_empty() {
        return Ok(Err("Enter the code from whoever agreed.".to_string()));
    }
    let kept = match &invitation.code_hash {
        Some(hash) => Some(digest(hash, "code")?),
        None => None,
    };
    let wrong = u32::try_from(invitation.wrong_codes).unwrap_or(u32::MAX);
    let tried = people::try_code(kept.as_ref(), &hash_of(code), wrong);
    if tried == Tried::Opens {
        return Ok(Ok(()));
    }
    let left = match tried {
        Tried::Wrong(left) => left,
        _ => 0,
    };
    update!(invitation {
        wrong_codes: i32::try_from(wrong.saturating_add(1)).unwrap_or(i32::MAX),
        code_hash: invitation.code_hash.clone().filter(|_| left > 0),
    })
    .await?;
    Ok(Err(match left {
        0 => "That code doesn't open this anymore. Ask whoever agreed for a new one.".to_string(),
        1 => "That code isn't right. 1 try is left.".to_string(),
        left => format!("That code isn't right. {left} tries are left."),
    }))
}

/// Withdraws what is asked for or open among `which`.
pub(super) async fn replace(organization_id: u64, which: db::Condition) -> laravel::Result<()> {
    update!(Invitation::query().filter(
        Invitation::organization_id.eq(organization_id)
            & which
            & Invitation::state.is_in([InvitationState::Asked, InvitationState::Open])
    ) {
        state: InvitationState::Withdrawn,
        link_hash: None::<String>,
        code_hash: None::<String>,
    })
    .await?;
    Ok(())
}

/// Notes that `user` signed in, how, and since when somebody vouches for them. Where several
/// people work, the journal says so too.
pub async fn signed_in(user: &User, how: &str, at: Timestamp) -> laravel::Result<()> {
    update!(User::query().filter(User::id.eq(user.id)) { signed_in_at: Some(at) }).await?;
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

/// How someone signs in and where they belong decide about each other, in whichever
/// organization that happens. So these go one after the other for each person, around
/// [`one_at_a_time`].
pub(super) async fn alone_with<T: Send>(
    user_id: u64,
    work: impl AsyncFnOnce() -> laravel::Result<T> + Send,
) -> laravel::Result<T> {
    cache::lock(&format!("person:{user_id}"), 1.minutes())?
        .block(10.seconds())
        .get(async || heap(|| work()).await)
        .await
}

/// Two people changing who belongs at the same moment could leave nobody in charge, so
/// these go one after the other, each all or nothing. The work is on the heap: around it are a
/// lock and a transaction, and sometimes a second lock, which is a lot for a thread's stack.
pub(super) async fn one_at_a_time<T: Send>(
    organization_id: u64,
    work: impl AsyncFnOnce() -> laravel::Result<T> + Send,
) -> laravel::Result<T> {
    cache::lock(&format!("people:{organization_id}"), 1.minutes())?
        .block(10.seconds())
        .get(async || db::transaction(async |_tx| heap(|| work()).await).await)
        .await
}

fn days() -> i64 {
    i64::try_from(INVITATION_DAYS).unwrap_or(7)
}
