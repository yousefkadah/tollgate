mod handle_inertia_requests;

use laravel::auth::Auth;
use laravel::http::{Method, Next, middleware};
use laravel::prelude::*;
use tollgate_core::people::still_in;

pub use handle_inertia_requests::HandleInertiaRequests;

use crate::config::sso::Sso;
use crate::http::handlers::single_sign_on::VOUCHED_AT;
use crate::models::{User, Worker};
use crate::workers::coordinator;

/// Refuses requests that carry an API token. Approving changes, editing rules and
/// managing integrations need a person in a browser session, so a token on these
/// routes is a mistake or an attack, never something to fall back from.
#[middleware]
pub async fn require_browser_session(request: Request, next: Next) -> laravel::Result<Response> {
    if request.header("authorization").is_some() {
        return Err(laravel::abort_with(
            403,
            "API tokens cannot approve changes, edit rules or manage integrations.",
        ));
    }

    Ok(next.run(request).await)
}

/// Ends the session of someone the identity provider, Microsoft or GitHub vouched for too long
/// ago, so whoever was removed there is out within that time. Everyone else goes on.
#[middleware]
pub async fn still_vouched_for(
    auth: Auth<User>,
    session: Session,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    let Some(user) = auth.user().await?.filter(|user| !holds(user, &session)) else {
        return Ok(next.run(request).await);
    };
    tracing::info!(user = user.id, "single sign-on has to vouch for this person again");
    // Logging in leads back to a page, not to what a page fetched meanwhile.
    let is_page = request.acceptable_types().iter().any(|kind| kind == "text/html");
    let page = (*request.method() == Method::GET && is_page).then(|| request.full_url());
    auth.logout().await?;
    if let Some(page) = page {
        session.put("url.intended", page);
    }
    Ok(Redirect::to("/login")
        .with(
            "status",
            match user.door() {
                Some(door) => format!("Sign in again, so {} can say you still belong here.", door.label()),
                None if user.vouched_for() => {
                    "Log in again, so your identity provider can say you still belong here.".to_string()
                }
                // What they came through was turned off since, and they have a password again.
                None => "Log in again.".to_string(),
            },
        )
        .into_response())
}

/// Whether the identity provider vouched for `user` recently enough for this session, where
/// it did that at all.
pub fn holds(user: &User, session: &Session) -> bool {
    let vouched = session.get::<i64>(VOUCHED_AT).map(|at| u64::try_from(at).unwrap_or(0));
    let now = u64::try_from(laravel::now().timestamp().as_second()).unwrap_or(u64::MAX);
    still_in(
        user.vouched_for(),
        vouched,
        now,
        laravel::config().section::<Sso>().holds_for(),
    )
}

/// Lets in only a registered worker, by its own token. A person's API token is not one,
/// and a worker token opens no other route.
#[middleware]
pub async fn authenticate_worker(mut request: Request, next: Next) -> laravel::Result<Response> {
    let Some(token) = request.bearer_token().map(|token| token.to_string()) else {
        return Err(laravel::abort_with(401, "No worker token."));
    };
    let Some(worker) = coordinator::authenticate(&token).await? else {
        return Err(laravel::abort_with(401, "This worker token is not valid."));
    };
    request.extensions_mut().insert(worker);
    Ok(next.run(request).await)
}

/// The worker [`authenticate_worker`] let in.
pub fn worker_of(request: &Request) -> laravel::Result<Worker> {
    request.extension::<Worker>().cloned().or_abort(401)
}

/// A worker's JSON body. Worker messages are the control plane's own types, not form
/// input, so they are read whole and refused whole.
pub fn worker_message<T: serde::de::DeserializeOwned>(request: &Request) -> laravel::Result<T> {
    let body = request.content().or_abort(400)?;
    serde_json::from_slice(body.as_ref()).map_err(|_| laravel::abort_with(422, "That is not a message a worker sends."))
}
