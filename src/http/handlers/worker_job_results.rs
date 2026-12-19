use laravel::prelude::*;

use crate::http::middleware::{worker_message, worker_of};
use crate::models::WorkerJob;
use crate::workers::{JobResult, coordinator};

/// Takes the worker's answer for a job it holds.
pub async fn store(request: Request) -> laravel::Result<StatusCode> {
    let worker = worker_of(&request)?;
    let job: WorkerJob = request.bound().await?;
    let result: JobResult = worker_message(&request)?;
    coordinator::accept(&worker, &job, result).await?;
    Ok(StatusCode::NO_CONTENT)
}
