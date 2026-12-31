use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;

use crate::actions::arrivals;
use crate::actions::microsoft::{self, Proven, Start};
use crate::http::handlers::{dashboard, entrances, microsoft_sign_ins, sessions, you};
use crate::http::middleware::holds;
use crate::integrations::microsoft as service;
use crate::models::{Membership, MicrosoftSignIn, Organization, OrganizationPolicy, User};

/// The longest answer read. Microsoft's own are a few thousand characters.
const LONGEST_ANSWER: usize = 20_000;

/// How many answers one address may bring in a minute. A whole office can share one.
const ANSWERS_A_MINUTE: u32 = 120;

/// What Microsoft's page posts.
#[laravel::input]
#[validate(anyone)]
pub struct Posted {
    id_token: Option<String>,
    state: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

#[laravel::query]
pub struct Whose {
    /// Whether someone else sits there than whoever came last.
    #[serde(default)]
    other: bool,
}

/// Sends whoever pressed the button on the login page to Microsoft.
pub async fn create(session: Session, Query(query): Query<Whose>) -> laravel::Result<Redirect> {
    let setup = microsoft::on().await?.or_abort(404)?;
    if query.other {
        arrivals::forget(&session);
    }
    Ok(Redirect::to(microsoft::begin(
        &session,
        &setup,
        Start::Login,
        None,
        query.other,
    )?))
}

/// Takes Microsoft's answer. It comes from another site, so this request has no session and says
/// nothing about whose browser it is. The page it leads to finds out.
pub async fn store(form: ValidRequest<Posted>) -> laravel::Result<Redirect> {
    // `Throttle` asks who is logged in, which nobody can say here.
    let from = format!("microsoft:{}", form.request().ip());
    if rate_limit::attempt(&from, Limit::per_minute(ANSWERS_A_MINUTE))
        .await?
        .is_err()
    {
        return Err(laravel::abort(429));
    }
    let setup = microsoft::setup().await?.or_abort(404)?;
    let said = match (&form.id_token, &form.error) {
        (Some(token), None) if token.len() <= LONGEST_ANSWER => match service::read(&setup, token).await {
            Ok(Some(said)) => Ok(said),
            Ok(None) => Err("That answer wasn't signed by your company's Microsoft.".to_string()),
            Err(error) => {
                tracing::warn!(%error, "Microsoft's keys could not be read");
                Err("Microsoft didn't answer when its signature was checked. Try again.".to_string())
            }
        },
        (_, error) => Err(service::problem(
            error.as_deref().unwrap_or_default(),
            form.error_description.as_deref().unwrap_or_default(),
        )),
    };
    let state: String = form.state.clone().unwrap_or_default().chars().take(100).collect();
    let key = microsoft::put_away(&state, said).await?;
    Ok(redirect!(show, &key))
}

/// Finishes the sign-in this browser began, with the answer that was put away for it.
pub async fn show(auth: Auth<User>, session: Session, Params(key): Params<String>) -> laravel::Result<Redirect> {
    let answered = microsoft::take(&key).await?;
    let (Some(attempt), Some(setup)) = (microsoft::attempt(&session), microsoft::setup().await?) else {
        return Ok(redirect!(sessions::create).with("problem", "No sign-in is under way here. Start again."));
    };
    let came = match answered {
        Some(answered) => microsoft::accept(&setup, &attempt, answered),
        None => Err("Microsoft's answer was used already. Start again.".to_string()),
    };
    if attempt.start == Start::Login {
        return match came {
            Ok(who) => let_in(&auth, &session, &setup, &who).await,
            Err(problem) => Ok(redirect!(sessions::create).with("problem", problem)),
        };
    }
    let user = auth
        .user()
        .await?
        .filter(|user| attempt.user_id == Some(user.id) && holds(user, &session));
    let Some(user) = user else {
        return Ok(redirect!(sessions::create).with("problem", "Log in first, then try again."));
    };
    let page = match attempt.start {
        Start::Setup => redirect!(microsoft_sign_ins::edit),
        _ => redirect!(you::index),
    };
    let who = match came {
        Ok(who) => who,
        Err(problem) => return Ok(page.with("problem", problem)),
    };
    if attempt.start == Start::Setup {
        let organization = Organization::find_or_fail(setup.organization_id).await?;
        user.authorize(OrganizationPolicy::manage_people, &organization).await?;
        let works = format!("It works. Microsoft says you are {}.", who.email);
        if !microsoft::works(&setup, &who.app, &user).await? {
            return Ok(page.with("status", format!("{works} Now a second person has to agree.")));
        }
        microsoft::remember(&session, &who);
        return Ok(page.with("status", works));
    }
    microsoft::remember(&session, &who);
    Ok(page)
}

/// Lets in whoever has a role here. Everyone else waits for one.
async fn let_in(
    auth: &Auth<User>,
    session: &Session,
    setup: &MicrosoftSignIn,
    who: &Proven,
) -> laravel::Result<Redirect> {
    let known = microsoft::account_of(&who.identity).await?;
    if let Some(user) = &known
        && Membership::role_of(setup.organization_id, user.id).await?.is_some()
    {
        microsoft::sign_in(auth, session, user, who).await?;
        return Ok(Redirect::intended(dashboard::index, ()));
    }
    // Their address alone never opens an account: Microsoft says itself that it may change hands.
    if known.is_none() && arrivals::at_address(&who.email).await?.is_some() {
        return Ok(redirect!(sessions::create).with(
            "problem",
            format!(
                "There is an account for {} here already. Log in with its password, then press the three dots beside your \
                 name in the menu, open Your sign-in and connect Microsoft there.",
                who.email
            ),
        ));
    }
    arrivals::arrive(session, setup.organization_id, who).await?;
    Ok(redirect!(entrances::show))
}
