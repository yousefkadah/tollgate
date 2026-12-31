//! Signing in with a work account at Microsoft. One company's Microsoft can be connected to
//! one organization, and whoever is in charge tries it before anyone else sees it. Which
//! answers count and what they may open are the trust core's decisions
//! (`tollgate_core::microsoft`); this module keeps the books.
//!
//! Microsoft posts its answer from its own page, and a browser sends no cookie of ours along
//! with that. So the answer is read where it arrives, put away for a moment, and the browser is
//! sent on to a page that has the session the attempt began in.

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::{cache, str};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tollgate_core::microsoft::{self, Account, NoCompany};
use tollgate_core::people as rules;

use crate::actions::notifications::app_url;
use crate::actions::people::{named, one_at_a_time};
use crate::actions::{journal, people};
use crate::config::sso::Sso;
use crate::http::handlers::single_sign_on::VOUCHED_AT;
use crate::integrations::microsoft::{self as service, CALLBACK_PATH, NotFound, Said};
use crate::models::{Arrival, Membership, MicrosoftSignIn, Organization, Role, User};

/// How accounts that come in this way name it.
pub const PROVIDER: &str = "microsoft";

/// How long someone has to sign in there, and then to say that an account is theirs.
const ATTEMPT_SECONDS: i64 = 30 * 60;

/// Where the session keeps a sign-in under way, and who Microsoft said they are.
const ATTEMPT: &str = "microsoft_attempt";
const PROVEN: &str = "microsoft_proven";

/// The company's Microsoft, if one was set up. An identity provider in the settings comes
/// first, so then there is none.
pub async fn setup() -> laravel::Result<Option<MicrosoftSignIn>> {
    if laravel::config().section::<Sso>().enabled() {
        return Ok(None);
    }
    MicrosoftSignIn::query().first().await
}

/// The same, once someone in charge has come back from it.
pub async fn on() -> laravel::Result<Option<MicrosoftSignIn>> {
    Ok(setup().await?.filter(|setup| setup.works_since.is_some()))
}

/// The address the company names in its Microsoft.
pub fn return_address() -> String {
    format!("{}{CALLBACK_PATH}", app_url())
}

/// Where a sign-in begins, which is where it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    /// The login page.
    Login,
    /// The page where someone in charge sets it up.
    Setup,
    /// Where someone says how they sign in.
    You,
}

/// A sign-in under way, kept in the person's session.
#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    pub start: Start,
    /// Who was signed in when it began.
    pub user_id: Option<u64>,
    state: String,
    nonce: String,
    began: i64,
}

/// Who Microsoft said someone is, and when.
#[derive(Clone, Serialize, Deserialize)]
pub struct Proven {
    /// Whose session it is kept in, if they were signed in.
    user_id: Option<u64>,
    pub identity: String,
    pub name: String,
    pub email: String,
    pub guest: bool,
    pub at: i64,
}

/// Starts a sign-in for this session, and says where the person goes for it.
pub fn begin(session: &Session, setup: &MicrosoftSignIn, start: Start, user: Option<&User>) -> String {
    let attempt = Attempt {
        start,
        user_id: user.map(|user| user.id),
        state: str::random(43),
        nonce: str::random(43),
        began: now(),
    };
    session.put(ATTEMPT, &attempt);
    service::authorize_url(setup, &return_address(), &attempt.state, &attempt.nonce, user.is_some())
}

/// What came back from Microsoft, between the request that brought it and the page after it.
#[derive(Serialize, Deserialize)]
pub struct Answered {
    state: String,
    said: Result<Said, String>,
}

/// Puts an answer away for the page the browser goes to next, and returns its key.
pub async fn put_away(state: &str, said: Result<Said, String>) -> laravel::Result<String> {
    let key = str::random(43);
    let answered = Answered {
        state: state.to_string(),
        said,
    };
    cache::put(&answer(&key), &answered, 2.minutes()).await?;
    Ok(key)
}

/// The answer under `key`, once.
pub async fn take(key: &str) -> laravel::Result<Option<Answered>> {
    cache::pull(&answer(key)).await
}

fn answer(key: &str) -> String {
    format!("microsoft:answer:{key}")
}

/// The sign-in this session began. It ends here, whatever came of it.
pub fn attempt(session: &Session) -> Option<Attempt> {
    session
        .pull::<Attempt>(ATTEMPT)
        .filter(|attempt| now() - attempt.began <= ATTEMPT_SECONDS)
}

/// Who came back, if the answer is for this attempt, or what to tell them.
pub fn accept(setup: &MicrosoftSignIn, attempt: &Attempt, answered: Answered) -> Result<Proven, String> {
    if answered.state != attempt.state {
        return Err("Microsoft answered another attempt. Start again.".to_string());
    }
    let said = answered.said?;
    let identity = microsoft::accept(
        &said.answer(),
        &microsoft::Attempt {
            company: &setup.tenant_id,
            app: &setup.client_id,
            nonce: &attempt.nonce,
            now: u64::try_from(now()).unwrap_or(u64::MAX),
        },
    )
    .map_err(|refused| refused.to_string())?;
    let Some(email) = said.address else {
        return Err("Microsoft didn't say which address the account has.".to_string());
    };
    Ok(Proven {
        user_id: attempt.user_id,
        identity,
        name: said.name,
        email,
        guest: said.guest,
        at: now(),
    })
}

/// Keeps who `user` showed themselves to be, until they say that it is their way in.
pub fn remember(session: &Session, proven: &Proven) {
    session.put(PROVEN, proven);
}

/// Who `user` showed themselves to be a moment ago.
pub fn proven(session: &Session, user: &User) -> Option<Proven> {
    session
        .get::<Proven>(PROVEN)
        .filter(|proven| proven.user_id == Some(user.id) && now() - proven.at <= ATTEMPT_SECONDS)
}

/// Why a company can't be connected, by the field that says so.
pub enum NotSetUp {
    Company(String),
    App(String),
}

/// Connects `organization` to the company at `address`, a domain or someone's address there.
/// Nobody sees it before it was tried.
pub async fn set_up(
    organization: &Organization,
    address: &str,
    app: &str,
    by: &User,
) -> laravel::Result<Result<(), NotSetUp>> {
    let company = |text: &str| Ok(Err(NotSetUp::Company(text.to_string())));
    if laravel::config().section::<Sso>().enabled() {
        return company("Whoever runs Tollgate set up another identity provider in its settings. Only one can be on.");
    }
    let Some(domain) = domain_of(address) else {
        return company("Give your work email, such as you@your-company.com, or its part after the @.");
    };
    let Some(app) = microsoft::id(app) else {
        return Ok(Err(NotSetUp::App(
            "That isn't the ID. Copy the \u{201c}Application (client) ID\u{201d}, such as \
             1b2c3d4e-0000-0000-0000-000000000000."
                .to_string(),
        )));
    };
    let tenant = match service::company(&domain).await {
        Ok(tenant) => tenant,
        Err(NotFound::No(NoCompany::Personal)) => {
            return company("Personal accounts are kept there, not a company's. Use your work email.");
        }
        Err(NotFound::No(NoCompany::Unknown)) => {
            return company("Microsoft knows no company there. Check the spelling, or use the address you work with.");
        }
        Err(NotFound::Unreachable) => return company("Microsoft didn't answer. Try again in a moment."),
    };
    one_at_a_time(organization.id, async || {
        let there = MicrosoftSignIn::query().first().await?;
        match there {
            Some(there) if there.organization_id != organization.id => {
                return company("Another organization in this Tollgate has its Microsoft connected. Only one can.");
            }
            Some(there) if there.tenant_id != tenant => {
                return company("Another company is connected. Turn it off first.");
            }
            Some(mut there) => {
                let works_since = there.works_since.filter(|_| there.client_id == app);
                update!(there {
                    domain: &domain,
                    client_id: &app,
                    works_since
                })
                .await?;
            }
            None => {
                create!(MicrosoftSignIn {
                    organization_id: organization.id,
                    tenant_id: &tenant,
                    domain: &domain,
                    client_id: &app,
                })
                .await?;
            }
        }
        journal::record_organization(
            organization.id,
            "microsoft.set_up",
            json!({ "company": tenant, "domain": domain, "app": app, "by": named(by) }),
        )
        .await?;
        Ok(Ok(()))
    })
    .await
}

/// The domain in what someone typed, which may be an address at it.
fn domain_of(text: &str) -> Option<String> {
    let text = text.trim().to_lowercase();
    let domain = text.rsplit('@').next().unwrap_or_default();
    let part = |part: &str| {
        !part.is_empty()
            && part.len() <= 63
            && !part.starts_with('-')
            && !part.ends_with('-')
            && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    let shaped = domain.len() <= 253 && domain.contains('.') && domain.split('.').all(part);
    shaped.then(|| domain.to_string())
}

/// Someone in charge came back from it, so the login page may offer it.
pub async fn works(mut setup: MicrosoftSignIn, by: &User) -> laravel::Result<()> {
    if setup.works_since.is_some() {
        return Ok(());
    }
    let organization_id = setup.organization_id;
    update!(setup {
        works_since: Some(laravel::now().timestamp()),
    })
    .await?;
    journal::record_organization(organization_id, "microsoft.works", json!({ "by": named(by) })).await?;
    Ok(())
}

/// The account `identity` opens.
pub async fn account_of(identity: &str) -> laravel::Result<Option<User>> {
    User::first_where(User::provider.eq(PROVIDER) & User::provider_id.eq(identity)).await
}

/// Whether `user` may come in as `identity` from now on, or why not. Without one, whether they
/// may at all.
pub async fn may_connect(
    setup: &MicrosoftSignIn,
    user: &User,
    identity: Option<&str>,
) -> laravel::Result<Result<(), microsoft::ConnectRefused>> {
    let organizations: Vec<u64> = Membership::of(user)
        .await?
        .iter()
        .map(|membership| membership.organization_id)
        .collect();
    let taken = match identity {
        Some(identity) => account_of(identity).await?.is_some(),
        None => false,
    };
    Ok(microsoft::may_connect(Account {
        belongs: organizations.contains(&setup.organization_id),
        elsewhere: organizations.iter().any(|id| *id != setup.organization_id),
        vouched_for: user.vouched_for(),
        taken,
    }))
}

/// Makes the account at Microsoft that `user` just showed their way in, or says why not.
pub async fn connect(
    session: &Session,
    setup: &MicrosoftSignIn,
    user: &User,
) -> laravel::Result<Result<Proven, String>> {
    let Some(proven) = proven(session, user) else {
        return Ok(Err(
            "Show which account is yours first. Sign in at Microsoft.".to_string()
        ));
    };
    let connected = one_at_a_time(setup.organization_id, async || {
        let mut user = User::find_or_fail(user.id).await?;
        if let Err(refused) = may_connect(setup, &user, Some(&proven.identity)).await? {
            return Ok(Err(refused.to_string()));
        }
        update!(user {
            provider: Some(PROVIDER),
            provider_id: Some(proven.identity.as_str()),
            signed_in_at: Some(laravel::now().timestamp()),
        })
        .await?;
        // They may have pressed the button on the login page before.
        Arrival::query()
            .filter(Arrival::identity.eq(&proven.identity))
            .delete()
            .await?;
        journal::record_organization(
            setup.organization_id,
            "person.connected",
            json!({ "person": named(&user), "as": proven.email, "how": PROVIDER, "by": named(&user) }),
        )
        .await?;
        Ok(Ok(()))
    })
    .await?;
    if let Err(refused) = connected {
        return Ok(Err(refused));
    }
    session.forget(PROVEN);
    session.put(VOUCHED_AT, proven.at);
    Ok(Ok(proven))
}

/// Who comes in this way, and whose password opens their account again if it is turned off.
pub struct Way {
    pub back_to_password: Vec<User>,
    pub out: Vec<User>,
}

pub async fn who_comes_in(setup: &MicrosoftSignIn) -> laravel::Result<Way> {
    let members = Membership::query()
        .filter(Membership::organization_id.eq(setup.organization_id))
        .pluck(Membership::user_id)
        .await?;
    let theirs = User::query()
        .filter(User::id.is_in(members) & User::provider.eq(PROVIDER))
        .order_by(User::name.asc())
        .get()
        .await?;
    let (back_to_password, out) = theirs.into_iter().partition(password_returns);
    Ok(Way { back_to_password, out })
}

fn password_returns(user: &User) -> bool {
    let seconds = |at: i64| u64::try_from(at).unwrap_or(0);
    microsoft::password_returns(
        user.password.is_some(),
        user.signed_in_at.map(|at| seconds(at.as_second())),
        seconds(now()),
        laravel::config().section::<Sso>().holds_for(),
    )
}

/// Turns it off. Whoever has a password and came in lately uses that again. Everyone else is
/// out within the hours a sign-in holds, and in again if it is set up again.
pub async fn turn_off(setup: &MicrosoftSignIn, by: &User) -> laravel::Result<Result<(), microsoft::LocksOut>> {
    one_at_a_time(setup.organization_id, async || {
        let Some(setup) = MicrosoftSignIn::find(setup.id).await? else {
            return Ok(Ok(()));
        };
        let way = who_comes_in(&setup).await?;
        let in_charge = Membership::query()
            .filter(Membership::organization_id.eq(setup.organization_id) & Membership::role.eq(Role::ChiefEngineer))
            .pluck(Membership::user_id)
            .await?;
        let by_password = User::query()
            .filter(User::id.is_in(in_charge.clone()) & User::provider.is_null() & User::password.is_not_null())
            .count()
            .await?;
        let back = way
            .back_to_password
            .iter()
            .filter(|user| in_charge.contains(&user.id))
            .count() as u64;
        if let Err(refused) = microsoft::may_turn_off(by_password + back) {
            return Ok(Err(refused));
        }
        unlink(&way.back_to_password.iter().map(|user| user.id).collect::<Vec<_>>()).await?;
        Arrival::query()
            .filter(Arrival::organization_id.eq(setup.organization_id))
            .delete()
            .await?;
        let organization_id = setup.organization_id;
        setup.delete().await?;
        journal::record_organization(
            organization_id,
            "microsoft.turned_off",
            json!({
                "by": named(by),
                "back_to_password": way.back_to_password.iter().map(named).collect::<Vec<_>>(),
                "out": way.out.iter().map(named).collect::<Vec<_>>(),
            }),
        )
        .await?;
        Ok(Ok(()))
    })
    .await
}

/// Lets go of the accounts at Microsoft these people come in with.
pub async fn unlink(users: &[u64]) -> laravel::Result<()> {
    update!(User::query().filter(User::id.is_in(users.to_vec()) & User::provider.eq(PROVIDER)) {
        provider: None::<String>,
        provider_id: None::<String>,
    })
    .await?;
    Ok(())
}

/// Whether a password opens `user`'s account, or anybody's where there is none. Whoever runs
/// Tollgate can turn passwords off. Beside Microsoft that holds only once someone in charge
/// comes in that way, or they would lock themselves out.
pub async fn password_opens(user: Option<&User>) -> laravel::Result<bool> {
    let sso = laravel::config().section::<Sso>().clone();
    let linked = user.is_some_and(User::vouched_for);
    let elsewhere = sso.enabled() || linked || (!sso.passwords && brings_someone_in_charge().await?);
    Ok(rules::password_opens(linked, elsewhere, sso.passwords))
}

async fn brings_someone_in_charge() -> laravel::Result<bool> {
    let Some(setup) = on().await? else {
        return Ok(false);
    };
    let in_charge = Membership::query()
        .filter(Membership::organization_id.eq(setup.organization_id) & Membership::role.eq(Role::ChiefEngineer))
        .pluck(Membership::user_id)
        .await?;
    User::query()
        .filter(User::id.is_in(in_charge) & User::provider.eq(PROVIDER))
        .exists()
        .await
}

/// Signs `user` in, for as long as Microsoft's word from `at` holds.
pub async fn sign_in(auth: &laravel::auth::Auth<User>, session: &Session, user: &User, at: i64) -> laravel::Result<()> {
    auth.login(user).await?;
    session.put(VOUCHED_AT, at);
    people::signed_in(user, PROVIDER).await
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

#[cfg(test)]
mod tests {
    use super::domain_of;

    #[test]
    fn a_work_address_says_the_domain() {
        for (typed, domain) in [
            ("ada@acme.com", Some("acme.com")),
            (" Ada@Acme.co.uk ", Some("acme.co.uk")),
            ("acme.onmicrosoft.com", Some("acme.onmicrosoft.com")),
            ("acme", None),
            ("https://acme.com", None),
            ("acme.com/common", None),
            ("ada@", None),
            ("acme..com", None),
            ("-acme.com", None),
        ] {
            assert_eq!(domain_of(typed).as_deref(), domain, "{typed}");
        }
    }
}
