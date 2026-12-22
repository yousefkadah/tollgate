use laravel::prelude::*;

use crate::actions::marked_tickets;
use crate::models::{Project, ProjectPolicy, TicketWatch, User};

/// Reads a project's marked tickets now rather than within the minute.
pub async fn store(Authenticated(user): Authenticated<User>, ticket_watch: TicketWatch) -> laravel::Result<Redirect> {
    let project = Project::find_or_fail(ticket_watch.project_id).await?;
    user.authorize(ProjectPolicy::start_run, &project).await?;

    let said = match marked_tickets::check(&ticket_watch).await {
        Ok(0) => "Looked just now. Nothing new could start.".to_string(),
        Ok(1) => "Looked just now, and 1 ticket started.".to_string(),
        Ok(started) => format!("Looked just now, and {started} tickets started."),
        // The page shows what went wrong beside the project.
        Err(_) => "The tickets couldn't be read.".to_string(),
    };
    Ok(Redirect::to("/autopilot").with("status", said))
}
