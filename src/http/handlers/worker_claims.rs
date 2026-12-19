use laravel::prelude::*;

use crate::http::middleware::{worker_message, worker_of};
use crate::workers::{Claim, coordinator};

/// Hands the worker the oldest job it may take, or answers 204 if there is none.
pub async fn store(request: Request) -> laravel::Result<Response> {
    let worker = worker_of(&request)?;
    let claim: Claim = worker_message(&request)?;
    if claim.sandbox.is_empty() || claim.sandbox.len() > 32 {
        return Err(laravel::abort_with(422, "Name the sandbox the worker runs."));
    }
    Ok(match coordinator::claim(&worker, &claim.sandbox).await? {
        Some(assignment) => Json(assignment).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}
