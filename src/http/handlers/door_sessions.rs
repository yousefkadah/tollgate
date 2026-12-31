use laravel::auth::Auth;
use laravel::prelude::*;
use serde::Deserialize;

use crate::actions::arrivals;
use crate::actions::doors::{self, Attempt, Proven, Start};
use crate::http::handlers::{dashboard, entrances, github_sign_ins, microsoft_sign_ins, sessions, you};
use crate::http::middleware::holds;
use crate::models::{Door, Membership, Organization, OrganizationPolicy, SignInApp, User};

#[derive(Deserialize)]
pub struct At {
    pub door: Door,
}

#[laravel::query]
pub struct Whose {
    /// Whether someone else sits there than whoever came last.
    #[serde(default)]
    other: bool,
}

/// Sends whoever pressed a button on the login page to the service it names.
pub async fn create(
    session: Session,
    Params(At { door }): Params<At>,
    Query(query): Query<Whose>,
) -> laravel::Result<Redirect> {
    let app = doors::open(door).await?.or_abort(404)?;
    if query.other {
        arrivals::forget(&session);
    }
    Ok(Redirect::to(doors::begin(
        &session,
        &app,
        Start::Login,
        None,
        query.other,
    )))
}

/// Where to when no sign-in is under way in this browser.
pub fn nothing_under_way() -> laravel::Result<Redirect> {
    Ok(redirect!(sessions::create).with("problem", "No sign-in is under way here. Start again."))
}

/// The page where someone in charge sets `door` up.
pub fn setup_page(door: Door) -> laravel::Result<Redirect> {
    Ok(match door {
        Door::Microsoft => redirect!(microsoft_sign_ins::edit),
        Door::Github => redirect!(github_sign_ins::edit),
    })
}

/// Finishes the sign-in this browser began through `app`, now that the service said who came.
pub async fn finish(
    auth: &Auth<User>,
    session: &Session,
    attempt: &Attempt,
    app: Option<SignInApp>,
    came: Result<Proven, String>,
) -> laravel::Result<Redirect> {
    let changed = || "Someone changed how people sign in there meanwhile. Start again.".to_string();
    let came = came.and_then(|who| app.map(|app| (app, who)).ok_or_else(changed));
    if attempt.start == Start::Login {
        return match came {
            Ok((app, who)) => let_in(auth, session, &app, &who).await,
            Err(problem) => Ok(redirect!(sessions::create).with("problem", problem)),
        };
    }
    let user = auth
        .user()
        .await?
        .filter(|user| attempt.user_id == Some(user.id) && holds(user, session));
    let Some(user) = user else {
        return Ok(redirect!(sessions::create).with("problem", "Log in first, then try again."));
    };
    let page = match attempt.start {
        Start::Setup => setup_page(attempt.door)?,
        _ => redirect!(you::index),
    };
    let (app, who) = match came {
        Ok(came) => came,
        Err(problem) => return Ok(page.with("problem", problem)),
    };
    if attempt.start == Start::Setup {
        let organization = Organization::find_or_fail(app.organization_id).await?;
        user.authorize(OrganizationPolicy::manage_people, &organization).await?;
        let works = format!("It works. {} says you are {}.", app.door.label(), who.account());
        if !doors::works(&app, &user).await? {
            return Ok(page.with("status", format!("{works} Now a second person has to agree.")));
        }
        doors::remember(session, &who);
        return Ok(page.with("status", works));
    }
    doors::remember(session, &who);
    Ok(page)
}

/// Lets in whoever has a role here. Everyone else waits for one.
async fn let_in(auth: &Auth<User>, session: &Session, app: &SignInApp, who: &Proven) -> laravel::Result<Redirect> {
    let known = doors::account_of(who.door, &who.identity).await?;
    if let Some(user) = &known
        && Membership::role_of(app.organization_id, user.id).await?.is_some()
    {
        doors::sign_in(auth, session, user, who).await?;
        return Ok(Redirect::intended(dashboard::index, ()));
    }
    // Their address alone never opens an account: it may have been somebody else's before.
    if known.is_none()
        && let Some(there) = arrivals::at_address(&who.email).await?
    {
        let (email, here) = (&who.email, who.door.label());
        let problem = match there.door() {
            Some(door) => format!(
                "There is an account for {email} here already. It signs in with {}.",
                door.label()
            ),
            None => format!(
                "There is an account for {email} here already. Log in with its password, then press the three dots \
                 beside your name in the menu, open Your sign-in and connect {here} there."
            ),
        };
        return Ok(redirect!(sessions::create).with("problem", problem));
    }
    arrivals::arrive(session, app.organization_id, who).await?;
    Ok(redirect!(entrances::show))
}
