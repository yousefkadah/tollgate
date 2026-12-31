//! Accounts at another service that open one here: at the company's own Microsoft or its GitHub.
//! Each goes through an app the company has there. Whoever is in charge asks for that app and
//! tries it, and a second person agrees where several work; until then the one before keeps
//! letting people in. Whose word an app takes and what an account may open are the trust core's
//! decisions (`tollgate_core::vouching`); this module keeps the books for both. What is only
//! Microsoft's is in [`super::microsoft`], and what is only GitHub's in [`super::github_sign_in`].

use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tollgate_core::people::{self as rules, Need, Refusal};
use tollgate_core::vouching::{self, Account, ConnectRefused, LocksOut};

use crate::actions::notifications::app_url;
use crate::actions::people::{alone_with, named, one_at_a_time};
use crate::actions::{journal, people};
use crate::config::sso::Sso;
use crate::http::handlers::single_sign_on::VOUCHED_AT;
use crate::integrations::{github_sign_in, microsoft};
use crate::models::{Arrival, Door, Membership, Organization, Role, SignInApp, User};

/// How long someone has to sign in there, and then to say that an account is theirs.
const ATTEMPT_SECONDS: i64 = 30 * 60;

/// Where the session keeps a sign-in under way, and who the service said they are.
const ATTEMPT: &str = "door_attempt";
const PROVEN: &str = "door_proven";

/// The apps of one way in: the one that lets people in, and the one that is to take its place.
#[derive(Default)]
pub struct Setup {
    pub in_force: Option<SignInApp>,
    pub asked: Option<SignInApp>,
}

impl Setup {
    /// Whose it is.
    pub fn organization_id(&self) -> Option<u64> {
        self.any().map(|app| app.organization_id)
    }

    /// The same as `organization_id` finds it. None while another organization here has it. What
    /// that one only asked for makes room after a while.
    pub fn seen_by(self, organization_id: u64) -> Option<Setup> {
        let seconds = |at: i64| u64::try_from(at).unwrap_or(0);
        match self.any().filter(|app| app.organization_id != organization_id) {
            None => Some(self),
            Some(app) if vouching::keeps_door(app.in_force, seconds(app.updated_at.as_second()), seconds(now())) => {
                None
            }
            Some(_) => Some(Setup::default()),
        }
    }

    /// The company whose accounts count, which is the same for both.
    pub fn company(&self) -> Option<String> {
        self.any().map(|app| app.company.clone())
    }

    fn any(&self) -> Option<&SignInApp> {
        self.in_force.as_ref().or(self.asked.as_ref())
    }

    /// The app a sign-in goes through. Only a try takes one that was asked for.
    pub fn app_for(self, start: Start) -> Option<SignInApp> {
        let asked = self.asked.filter(|_| start == Start::Setup);
        asked.or(self.in_force)
    }
}

/// What was set up for `door`, whether or not it counts.
pub async fn there(door: Door) -> laravel::Result<Setup> {
    let mut setup = Setup::default();
    for app in SignInApp::query().filter(SignInApp::door.eq(door)).get().await? {
        if app.in_force {
            setup.in_force = Some(app);
        } else {
            setup.asked = Some(app);
        }
    }
    Ok(setup)
}

/// The same. An identity provider in the settings comes first, so then there is nothing.
pub async fn setup(door: Door) -> laravel::Result<Setup> {
    if laravel::config().section::<Sso>().enabled() {
        return Ok(Setup::default());
    }
    there(door).await
}

/// The app that lets people in at `door`, once one does.
pub async fn open(door: Door) -> laravel::Result<Option<SignInApp>> {
    Ok(setup(door).await?.in_force)
}

/// Where people come in.
pub async fn all_open() -> laravel::Result<Vec<SignInApp>> {
    let mut open_ones = Vec::new();
    for door in Door::ALL {
        open_ones.extend(open(door).await?);
    }
    Ok(open_ones)
}

/// Where people come in, in words: Microsoft, GitHub, or either.
pub async fn names() -> laravel::Result<String> {
    let open_ones = all_open().await?;
    Ok(open_ones
        .iter()
        .map(|app| app.door.label())
        .collect::<Vec<_>>()
        .join(" or "))
}

/// The address the service sends people back to.
pub fn return_address(door: Door) -> String {
    let path = match door {
        Door::Microsoft => microsoft::CALLBACK_PATH,
        Door::Github => github_sign_in::CALLBACK_PATH,
    };
    format!("{}{path}", app_url())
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
    pub door: Door,
    pub start: Start,
    /// The app it goes through.
    pub app: String,
    /// Who was signed in when it began.
    pub user_id: Option<u64>,
    pub state: String,
    /// What only this browser's session knows: Microsoft repeats it in its answer, and GitHub
    /// takes it for the answer.
    pub secret: String,
    pub began: i64,
}

/// Who the service said someone is, and when.
#[derive(Clone, Serialize, Deserialize)]
pub struct Proven {
    /// Whose session it is kept in, if they were signed in.
    user_id: Option<u64>,
    pub door: Door,
    /// The app that said so.
    pub app: String,
    pub identity: String,
    pub name: String,
    pub email: String,
    /// What they are called at GitHub, where their address may be one nobody here knows.
    pub login: Option<String>,
    pub guest: bool,
    pub at: i64,
}

/// Whom an answer names.
pub struct Person {
    pub identity: String,
    pub name: String,
    pub email: String,
    pub login: Option<String>,
    pub guest: bool,
}

impl Proven {
    /// `person`, as `attempt` came back with them just now.
    pub fn now(attempt: &Attempt, person: Person) -> Proven {
        Proven {
            user_id: attempt.user_id,
            door: attempt.door,
            app: attempt.app.clone(),
            identity: person.identity,
            name: person.name,
            email: person.email,
            login: person.login,
            guest: person.guest,
            at: now(),
        }
    }

    /// Whether `app` lets people in, and is the one that said who this is.
    pub fn counts_for(&self, app: &SignInApp) -> bool {
        app.in_force && app.door == self.door && app.client_id == self.app && app.speaks_for(&self.identity)
    }

    /// The app that said who this is, while it lets people in.
    pub async fn through(&self) -> laravel::Result<Option<SignInApp>> {
        Ok(open(self.door).await?.filter(|app| self.counts_for(app)))
    }

    /// What people there call the account.
    pub fn account(&self) -> String {
        match &self.login {
            Some(login) => format!("@{login}"),
            None => self.email.clone(),
        }
    }

    /// What a page says about them.
    pub fn shown(&self) -> Value {
        json!({ "name": self.name, "email": self.email, "login": self.login })
    }
}

/// Starts a sign-in through `app` for this session, and says where the person goes for it.
/// `choose` lets them pick another account than the one their browser is signed in with.
pub fn begin(session: &Session, app: &SignInApp, start: Start, user: Option<&User>, choose: bool) -> String {
    let attempt = Attempt {
        door: app.door,
        start,
        app: app.client_id.clone(),
        user_id: user.map(|user| user.id),
        state: str::random(43),
        secret: str::random(43),
        began: now(),
    };
    session.put(ATTEMPT, &attempt);
    let back = return_address(app.door);
    match app.door {
        Door::Microsoft => microsoft::authorize_url(app, &back, &attempt.state, &attempt.secret, choose),
        Door::Github => github_sign_in::authorize_url(app, &back, &attempt.state, &attempt.secret, choose),
    }
}

/// The sign-in at `door` this session began. It ends here, whatever came of it.
pub fn attempt(session: &Session, door: Door) -> Option<Attempt> {
    session
        .pull::<Attempt>(ATTEMPT)
        .filter(|attempt| attempt.door == door && now() - attempt.began <= ATTEMPT_SECONDS)
}

/// The app `attempt` goes through, unless it is another one by now.
pub async fn app_of(attempt: &Attempt) -> laravel::Result<Option<SignInApp>> {
    let app = setup(attempt.door).await?.app_for(attempt.start);
    Ok(app.filter(|app| app.client_id == attempt.app))
}

/// Keeps who `user` showed themselves to be, until they say that it is their way in.
pub fn remember(session: &Session, proven: &Proven) {
    session.put(PROVEN, proven);
}

/// Who `user` showed themselves to be at `door` a moment ago.
pub fn proven(session: &Session, user: &User, door: Door) -> Option<Proven> {
    session
        .get::<Proven>(PROVEN)
        .filter(|proven| proven.door == door && proven.user_id == Some(user.id) && now() - proven.at <= ATTEMPT_SECONDS)
}

/// An app someone in charge wants people to come in through.
pub struct NewApp {
    pub door: Door,
    pub company: String,
    pub named: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    pub page_url: Option<String>,
    pub address: Option<String>,
}

/// What `organization` has at `door`, or why it can't be set up there.
pub async fn free_for(organization: &Organization, door: Door) -> laravel::Result<Result<Setup, String>> {
    if laravel::config().section::<Sso>().enabled() {
        return Ok(Err(
            "Whoever runs Tollgate set up another identity provider in its settings. Only one can be on.".to_string(),
        ));
    }
    Ok(there(door).await?.seen_by(organization.id).ok_or_else(|| {
        format!(
            "Another organization in this Tollgate uses {}, or is setting it up. Only one can.",
            door.label()
        )
    }))
}

/// Asks that people come into `organization` through `new`, or says why not. It changes nothing
/// before it was tried.
pub async fn ask(organization: &Organization, new: NewApp, by: &User) -> laravel::Result<Result<(), String>> {
    one_at_a_time(organization.id, async || {
        let setup = match free_for(organization, new.door).await? {
            Ok(setup) => setup,
            Err(refused) => return Ok(Err(refused)),
        };
        if setup.in_force.as_ref().is_some_and(|app| app.company != new.company) {
            return Ok(Err("Another company is connected. Turn it off first.".to_string()));
        }
        // It is the one people come in through already.
        if let Some(mut app) = setup.in_force.filter(|app| app.client_id == new.client_id) {
            if let Some(asked) = setup.asked {
                take_back(asked, Some(by)).await?;
            }
            update!(app { named: &new.named }).await?;
            return Ok(Ok(()));
        }
        let again = |asked: &SignInApp| asked.client_id == new.client_id && asked.company == new.company;
        match setup.asked {
            Some(asked) if again(&asked) && !stale(&asked).await? => return Ok(Ok(())),
            Some(mut asked) => {
                update!(asked {
                    company: &new.company,
                    named: &new.named,
                    client_id: &new.client_id,
                    client_secret: new.client_secret.clone(),
                    page_url: new.page_url.clone(),
                    address: new.address.clone(),
                    asked_by_id: Some(by.id),
                    tried_at: None::<Timestamp>,
                })
                .await?;
            }
            None => {
                // Another organization asked for one long ago, and never finished.
                if let Some(old) = there(new.door).await?.asked {
                    take_back(old, None).await?;
                }
                create!(SignInApp {
                    organization_id: organization.id,
                    door: new.door,
                    company: &new.company,
                    named: &new.named,
                    client_id: &new.client_id,
                    client_secret: new.client_secret.clone(),
                    page_url: new.page_url.clone(),
                    address: new.address.clone(),
                    in_force: false,
                    asked_by_id: Some(by.id),
                })
                .await?;
            }
        }
        journal::record_organization(
            organization.id,
            "sign_in.set_up",
            json!({
                "how": new.door,
                "company": new.company,
                "named": new.named,
                "app": new.client_id,
                "by": named(by),
            }),
        )
        .await?;
        Ok(Ok(()))
    })
    .await
}

/// Someone in charge came back through `app`. Returns whether it lets people in from now on, or
/// waits for a second person.
pub async fn works(app: &SignInApp, by: &User) -> laravel::Result<bool> {
    one_at_a_time(app.organization_id, async || {
        let setup = there(app.door).await?;
        let Some(mut asked) = setup.asked.filter(|asked| asked.client_id == app.client_id) else {
            return Ok(setup.in_force.is_some_and(|there| there.client_id == app.client_id));
        };
        let people = Organization::people_of(asked.organization_id).await?;
        let in_force = setup.in_force.as_ref().map(|there| there.client_id.as_str());
        if vouching::need_for_app(in_force, &asked.client_id, people) == Need::OnePerson {
            put_in_force(asked, by, None).await?;
            return Ok(true);
        }
        if asked.tried_at.is_none() {
            update!(asked {
                tried_at: Some(laravel::now().timestamp()),
            })
            .await?;
            journal::record_organization(
                asked.organization_id,
                "sign_in.tried",
                json!({ "how": asked.door, "app": asked.client_id, "by": named(by) }),
            )
            .await?;
        }
        Ok(false)
    })
    .await
}

/// From now on people come in through the app that was asked for.
async fn put_in_force(mut asked: SignInApp, asker: &User, approver: Option<&User>) -> laravel::Result<()> {
    SignInApp::query()
        .filter(SignInApp::door.eq(asked.door) & SignInApp::in_force.eq(true))
        .delete()
        .await?;
    update!(asked {
        in_force: true,
        asked_by_id: None::<u64>,
        tried_at: None::<Timestamp>,
    })
    .await?;
    journal::record_organization(
        asked.organization_id,
        "sign_in.works",
        json!({
            "how": asked.door,
            "named": asked.named,
            "app": asked.client_id,
            "by": named(asker),
            "approved_by": approver.map(named),
        }),
    )
    .await?;
    Ok(())
}

const CHANGED: &str = "Another app was asked for meanwhile. Read it here before you agree.";
const GONE: &str = "Nothing waits here anymore. Someone decided about it already.";
const UNTRIED: &str = "Nobody has tried it yet, so it may not work. Whoever asked for it signs in with it once first.";

/// `by` agrees to the app someone else asked for. `stamp` says which one they read about.
pub async fn agree(app: &SignInApp, stamp: &str, by: &User) -> laravel::Result<Result<(), String>> {
    one_at_a_time(app.organization_id, async || {
        let Some(asked) = SignInApp::find(app.id).await?.filter(|app| !app.in_force) else {
            return Ok(Err(GONE.to_string()));
        };
        if let Err(refusal) = may_agree(&asked, by).await? {
            return Ok(Err(refusal.to_string()));
        }
        if asked.stamp() != stamp {
            return Ok(Err(CHANGED.to_string()));
        }
        if asked.tried_at.is_none() {
            return Ok(Err(UNTRIED.to_string()));
        }
        let asker = User::find_or_fail(asked.asked_by_id.or_abort(409)?).await?;
        put_in_force(asked, &asker, Some(by)).await?;
        Ok(Ok(()))
    })
    .await
}

/// Whether `user` can be the second person for `asked`, or why not. Callers check their role.
pub async fn may_agree(asked: &SignInApp, user: &User) -> laravel::Result<Result<(), Refusal>> {
    let Some(asker) = asked.asked_by_id else {
        // Whoever asked has no account anymore, so nobody can tell whether this is a second
        // person. It has to be asked for again.
        return Ok(Err(Refusal::Nameless));
    };
    let people = Organization::people_of(asked.organization_id).await?;
    Ok(vouching::agree(
        &format!("user:{asker}"),
        in_charge(asked.organization_id, asker).await?,
        &format!("user:{}", user.id),
        people,
    )
    .map(|_| ()))
}

/// Whether whoever asked for `asked` has no say here anymore, so that nobody can agree to it.
pub async fn stale(asked: &SignInApp) -> laravel::Result<bool> {
    Ok(match asked.asked_by_id {
        Some(asker) => !in_charge(asked.organization_id, asker).await?,
        None => true,
    })
}

async fn in_charge(organization_id: u64, user_id: u64) -> laravel::Result<bool> {
    let role = Membership::role_of(organization_id, user_id).await?;
    Ok(role.is_some_and(Role::manages_people))
}

/// Turns down the app that was asked for, or takes it back. The one in force stays.
pub async fn decline(app: &SignInApp, by: &User) -> laravel::Result<()> {
    one_at_a_time(app.organization_id, async || {
        match SignInApp::find(app.id).await?.filter(|app| !app.in_force) {
            Some(asked) => take_back(asked, Some(by)).await,
            None => Ok(()),
        }
    })
    .await
}

async fn take_back(asked: SignInApp, by: Option<&User>) -> laravel::Result<()> {
    let (organization_id, door, app) = (asked.organization_id, asked.door, asked.client_id.clone());
    asked.delete().await?;
    journal::record_organization(
        organization_id,
        "sign_in.declined",
        json!({ "how": door, "app": app, "by": by.map(named) }),
    )
    .await?;
    Ok(())
}

/// The account `identity` opens.
pub async fn account_of(door: Door, identity: &str) -> laravel::Result<Option<User>> {
    User::first_where(User::provider.eq(door.key()) & User::provider_id.eq(identity)).await
}

/// Whether `user` may come in through `app` from now on as `identity`, or why not. Without one,
/// whether they may at all.
pub async fn may_connect(
    app: &SignInApp,
    user: &User,
    identity: Option<&str>,
) -> laravel::Result<Result<(), ConnectRefused>> {
    let organizations: Vec<u64> = Membership::of(user)
        .await?
        .iter()
        .map(|membership| membership.organization_id)
        .collect();
    let taken = match identity {
        Some(identity) => account_of(app.door, identity).await?.is_some(),
        None => false,
    };
    Ok(vouching::may_connect(Account {
        belongs: organizations.contains(&app.organization_id),
        elsewhere: organizations.iter().any(|id| *id != app.organization_id),
        vouched_for: user.vouched_for(),
        taken,
    }))
}

/// Makes the account at `door` that `user` just showed their way in, or says why not.
pub async fn connect(session: &Session, door: Door, user: &User) -> laravel::Result<Result<Proven, String>> {
    let show_it = || format!("Show which account is yours first. Sign in at {}.", door.label());
    let Some(proven) = proven(session, user, door) else {
        return Ok(Err(show_it()));
    };
    let Some(app) = proven.through().await? else {
        return Ok(Err(show_it()));
    };
    let vouched = vouched_at(&proven)?;
    let connected = alone_with(user.id, async || {
        one_at_a_time(app.organization_id, async || {
            // It may be off by now, or go through another app.
            let Some(app) = proven.through().await? else {
                return Ok(Err(show_it()));
            };
            let mut user = User::find_or_fail(user.id).await?;
            if let Err(refused) = may_connect(&app, &user, Some(&proven.identity)).await? {
                return Ok(Err(refused.to_string()));
            }
            update!(user {
                provider: Some(door.key()),
                provider_id: Some(proven.identity.as_str()),
                signed_in_at: Some(vouched),
            })
            .await?;
            // They may have pressed the button on the login page before.
            Arrival::query()
                .filter(Arrival::identity.eq(&proven.identity))
                .delete()
                .await?;
            journal::record_organization(
                app.organization_id,
                "person.connected",
                json!({ "person": named(&user), "as": proven.account(), "how": door, "by": named(&user) }),
            )
            .await?;
            Ok(Ok(()))
        })
        .await
    })
    .await?;
    if let Err(refused) = connected {
        return Ok(Err(refused));
    }
    session.forget(PROVEN);
    session.put(VOUCHED_AT, proven.at);
    Ok(Ok(proven))
}

/// Who comes in through an app, and whose password opens their account again if it is turned off.
pub struct Way {
    pub back_to_password: Vec<User>,
    pub out: Vec<User>,
}

pub async fn who_comes_in(app: &SignInApp) -> laravel::Result<Way> {
    let members = Membership::query()
        .filter(Membership::organization_id.eq(app.organization_id))
        .pluck(Membership::user_id)
        .await?;
    let theirs = User::query()
        .filter(User::id.is_in(members) & User::provider.eq(app.door.key()))
        .order_by(User::name.asc())
        .get()
        .await?;
    let (back_to_password, out) = theirs.into_iter().partition(password_returns);
    Ok(Way { back_to_password, out })
}

fn password_returns(user: &User) -> bool {
    let seconds = |at: i64| u64::try_from(at).unwrap_or(0);
    vouching::password_returns(
        user.password.is_some(),
        user.signed_in_at.map(|at| seconds(at.as_second())),
        seconds(now()),
        laravel::config().section::<Sso>().holds_for(),
    )
}

/// Closes the door `app` is at. Whoever has a password and came in lately uses that again.
/// Everyone else is out within the hours a sign-in holds, and in again if it is set up again.
pub async fn turn_off(app: &SignInApp, by: &User) -> laravel::Result<Result<(), LocksOut>> {
    one_at_a_time(app.organization_id, async || {
        let Some(app) = SignInApp::find(app.id).await?.filter(|app| app.in_force) else {
            return Ok(Ok(()));
        };
        let way = who_comes_in(&app).await?;
        let in_charge = in_charge_of(app.organization_id).await?;
        let back = way.back_to_password.iter().filter(|user| in_charge.contains(&user.id));
        let left = back.count() as u64 + in_charge_without(&app, &in_charge).await?;
        if let Err(refused) = vouching::may_turn_off(left) {
            return Ok(Err(refused));
        }
        let door = app.door;
        unlink(
            door,
            &way.back_to_password.iter().map(|user| user.id).collect::<Vec<_>>(),
        )
        .await?;
        Arrival::query()
            .filter(Arrival::organization_id.eq(app.organization_id) & Arrival::door.eq(door))
            .delete()
            .await?;
        SignInApp::query().filter(SignInApp::door.eq(door)).delete().await?;
        journal::record_organization(
            app.organization_id,
            "sign_in.turned_off",
            json!({
                "how": door,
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

async fn in_charge_of(organization_id: u64) -> laravel::Result<Vec<u64>> {
    Membership::query()
        .filter(Membership::organization_id.eq(organization_id) & Membership::role.eq(Role::ChiefEngineer))
        .pluck(Membership::user_id)
        .await
}

/// How many of `in_charge` get in without `app`: with a password, or through another door that is
/// open.
async fn in_charge_without(app: &SignInApp, in_charge: &[u64]) -> laravel::Result<u64> {
    let open_ones = all_open().await?;
    let people = User::query().filter(User::id.is_in(in_charge.to_vec())).get().await?;
    let gets_in = |user: &&User| match (&user.provider, &user.provider_id) {
        (None, _) => user.password.is_some(),
        (Some(provider), Some(identity)) => open_ones.iter().any(|other| {
            other.organization_id == app.organization_id
                && other.door != app.door
                && other.door.key() == provider
                && other.speaks_for(identity)
        }),
        (Some(_), None) => false,
    };
    Ok(people.iter().filter(gets_in).count() as u64)
}

/// Lets go of the accounts at `door` these people come in with.
pub async fn unlink(door: Door, users: &[u64]) -> laravel::Result<()> {
    update!(User::query().filter(User::id.is_in(users.to_vec()) & User::provider.eq(door.key())) {
        provider: None::<String>,
        provider_id: None::<String>,
    })
    .await?;
    Ok(())
}

/// Whether a password opens `user`'s account. Beside another service it does until they are
/// connected there, whatever the settings say about passwords: it is the only way in they have.
pub fn password_opens(user: &User) -> bool {
    let sso = laravel::config().section::<Sso>().clone();
    let linked = user.vouched_for();
    rules::password_opens(linked, sso.enabled() || linked, sso.passwords)
}

/// Whether someone new may get an account with a password. Whoever runs Tollgate can say no,
/// and beside another service that counts once someone in charge comes in without one.
pub async fn gives_passwords() -> laravel::Result<bool> {
    let sso = laravel::config().section::<Sso>().clone();
    if sso.enabled() {
        return Ok(rules::password_opens(false, true, sso.passwords));
    }
    Ok(vouching::gives_passwords(
        sso.passwords,
        brings_someone_in_charge().await?,
    ))
}

/// Whether the login page asks for a password: as long as somebody may need theirs.
pub async fn asks_for_passwords() -> laravel::Result<bool> {
    if gives_passwords().await? {
        return Ok(true);
    }
    if laravel::config().section::<Sso>().enabled() {
        return Ok(false);
    }
    let members = Membership::query().pluck(Membership::user_id).await?;
    User::query()
        .filter(User::id.is_in(members) & User::provider.is_null() & User::password.is_not_null())
        .exists()
        .await
}

async fn brings_someone_in_charge() -> laravel::Result<bool> {
    for app in all_open().await? {
        let in_charge = in_charge_of(app.organization_id).await?;
        if User::query()
            .filter(User::id.is_in(in_charge) & User::provider.eq(app.door.key()))
            .exists()
            .await?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Signs `user` in, for as long as the word that they are `who` holds.
pub async fn sign_in(
    auth: &laravel::auth::Auth<User>,
    session: &Session,
    user: &User,
    who: &Proven,
) -> laravel::Result<()> {
    auth.login(user).await?;
    session.put(VOUCHED_AT, who.at);
    people::signed_in(user, who.door.key(), vouched_at(who)?).await
}

fn vouched_at(who: &Proven) -> laravel::Result<Timestamp> {
    Ok(Timestamp::from_second(who.at)?)
}

pub(super) fn now() -> i64 {
    laravel::now().timestamp().as_second()
}
