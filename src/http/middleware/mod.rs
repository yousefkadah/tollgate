mod handle_inertia_requests;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use handle_inertia_requests::HandleInertiaRequests;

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
