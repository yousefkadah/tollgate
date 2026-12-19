mod handle_inertia_requests;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use handle_inertia_requests::HandleInertiaRequests;

use crate::models::Worker;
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
