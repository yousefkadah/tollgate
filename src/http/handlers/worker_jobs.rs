use laravel::prelude::*;

use crate::http::middleware::worker_of;
use crate::models::WorkerJob;
use crate::workers::coordinator;

/// Whether the worker still holds this job. It asks while it works, and stops once the job
/// was called off because a person stopped its run.
pub async fn show(request: Request) -> laravel::Result<StatusCode> {
    let worker = worker_of(&request)?;
    let job: WorkerJob = request.bound().await?;
    coordinator::still_held(&worker, &job)?;
    Ok(StatusCode::NO_CONTENT)
}
