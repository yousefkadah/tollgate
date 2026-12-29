use laravel::prelude::*;

use crate::actions::improvements;
use crate::http::handlers::projects;
use crate::integrations::accounts::together;
use crate::models::{Project, ProjectPolicy, User, project::REMOVED};
use crate::support::heap;

/// Reads what a project hears from now rather than within the hour.
pub async fn store(Authenticated(user): Authenticated<User>, project: Project) -> laravel::Result<Redirect> {
    user.authorize(ProjectPolicy::connect, &project).await?;
    if project.removed_at.is_some() {
        return Err(laravel::abort_with(409, REMOVED));
    }
    let back = redirect!(projects::edit, &project);
    let Some(reads) = heap(|| improvements::look(&project)).await? else {
        let busy = "Tollgate is looking there right now. Open this page again in a moment.";
        return Ok(back.with("status", busy));
    };
    let mut missed = Vec::new();
    for read in &reads {
        if let Some(error) = &read.problem {
            tracing::warn!(%error, project = project.id, "production signals could not be read");
            missed.push(read.source.label().to_string());
        }
    }
    let mut said = match reads.iter().map(|read| read.proposed).sum() {
        0 if missed.is_empty() => "Looked just now: nothing new.".to_string(),
        0 => "Looked just now.".to_string(),
        1 => "Looked just now: 1 new proposal.".to_string(),
        more => format!("Looked just now: {more} new proposals."),
    };
    if !missed.is_empty() {
        said += &format!(
            " {} couldn't be read in full, so something may be missing.",
            together(&missed)
        );
    }
    Ok(back.with("status", said))
}
