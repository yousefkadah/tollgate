use laravel::prelude::*;

use crate::models::{AgentRun, AgentRunPolicy, User};

/// Downloads a delivered run's signed evidence.
pub async fn show(user: Authenticated<User>, agent_run: AgentRun) -> laravel::Result<Response> {
    user.authorize(AgentRunPolicy::view, &agent_run).await?;
    download(&agent_run)
}

pub fn download(run: &AgentRun) -> laravel::Result<Response> {
    let envelope = run.evidence.as_ref().or_abort(404)?;
    Ok(Json(&envelope.0)
        .with_header(
            "content-disposition",
            format!("attachment; filename=\"tollgate-run-{}.intoto.json\"", run.id).as_str(),
        )
        .into_response())
}
