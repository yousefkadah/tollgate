use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use crate::actions::plans::{self, Attempt, Completed};
use crate::http::handlers::accounts;
use crate::integrations::chatgpt;
use crate::models::User;

/// Where a person's session keeps the sign-in under way.
const SESSION_KEY: &str = "chatgpt_sign_in";

#[laravel::input]
#[validate(authenticated)]
pub struct StartSignIn {
    /// Asks for a different account from the one connected before.
    another: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PastedAddress {
    #[validate(required, max_length(4096))]
    address: String,
}

/// The sign-in `user` has under way, if it hasn't expired.
pub fn under_way(session: &Session, user: &User) -> Option<Attempt> {
    session
        .get::<Attempt>(SESSION_KEY)
        .filter(|attempt| attempt.user_id == user.id && !attempt.expired())
}

/// Starts a sign-in. When Tollgate runs on the person's own computer they go straight to
/// ChatGPT and come back; otherwise the page walks them through bringing the answer back.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    input: ValidRequest<StartSignIn>,
) -> laravel::Result<Response> {
    let origin = input.request().origin();
    let attempt = Attempt::begin(&user, &origin, input.another.unwrap_or_default()).await?;
    session.put(SESSION_KEY, &attempt);
    if attempt.returns_here() {
        return Ok(inertia::location(attempt.url())?.into_response());
    }
    Ok(Redirect::route(accounts::index, ()).into_response())
}

/// Finishes a sign-in with the address the person copied from their browser.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(form): Valid<PastedAddress>,
) -> laravel::Result<Redirect> {
    finish(&user, &session, form.address.trim()).await
}

/// Gives up on a sign-in under way.
pub async fn destroy(Authenticated(_user): Authenticated<User>, session: Session) -> laravel::Result<Redirect> {
    session.forget(SESSION_KEY);
    Ok(Redirect::route(accounts::index, ()))
}

/// Where OpenAI sends the person back to on their own computer.
///
/// OpenAI accepts only `127.0.0.1`, and a browser keeps a separate session for it than for
/// `localhost`. Someone using Tollgate at `localhost` is therefore passed on to the same
/// address there, once: it is the same server, and the answer is worthless without the
/// session that asked for it.
pub async fn show(session: Session, request: Request) -> laravel::Result<Response> {
    let user = request.user::<User>().await?;
    let asked = user.as_ref().is_some_and(|user| under_way(&session, user).is_some());
    if !asked && request.host() == "127.0.0.1" {
        let address = request.full_url().replacen("//127.0.0.1", "//localhost", 1);
        return Ok(Redirect::to(address).into_response());
    }
    let Some(user) = user else {
        return Ok(Redirect::to("/login")
            .with("status", "Sign in to Tollgate, then connect ChatGPT again.")
            .into_response());
    };
    Ok(finish(&user, &session, &request.full_url()).await?.into_response())
}

/// Completes the sign-in under way, which works once whatever comes of it.
async fn finish(user: &User, session: &Session, address: &str) -> laravel::Result<Redirect> {
    let back = Redirect::route(accounts::index, ());
    let Some(attempt) = under_way(session, user) else {
        return Ok(back.with("problem", "No ChatGPT sign-in is under way. Start again."));
    };
    // A pasted address that is simply the wrong one leaves the sign-in open for the right one.
    if chatgpt::query(address).get("state").map(String::as_str) != Some(attempt.state.as_str()) {
        return Ok(back.with(
            "problem",
            "That address is not from this sign-in. Copy the whole address of the page ChatGPT sent you to.",
        ));
    }
    session.forget(SESSION_KEY);
    Ok(match plans::complete(user, &attempt, address).await? {
        Ok(Completed::Connected) => back.with("status", "Your ChatGPT plan is connected."),
        Ok(Completed::Again(next)) => {
            tracing::info!(
                user = user.id,
                "OpenAI registered Tollgate and asks for the sign-in once more"
            );
            session.put(SESSION_KEY, &*next);
            if next.returns_here() {
                Redirect::to(next.url())
            } else {
                back.with(
                    "problem",
                    "OpenAI registered Tollgate, and asks you to sign in once more. Follow the steps below again.",
                )
            }
        }
        Err(why) => {
            // In Tollgate's words, which name no token and no address.
            tracing::warn!(user = user.id, %why, "a ChatGPT sign-in was not accepted");
            back.with("problem", why)
        }
    })
}
