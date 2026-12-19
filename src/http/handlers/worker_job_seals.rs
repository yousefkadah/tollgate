use laravel::http::Download;
use laravel::prelude::*;

use crate::http::middleware::worker_of;
use crate::models::WorkerJob;
use crate::workers::coordinator;

/// The sealed tree for a job the worker holds, as a bundle.
pub async fn show(request: Request) -> laravel::Result<Download> {
    let worker = worker_of(&request)?;
    let job: WorkerJob = request.bound().await?;
    let bundle = coordinator::seal(&worker, &job).await?;
    Ok(Download::new(format!("seal-{}.bundle", job.id), bundle))
}
