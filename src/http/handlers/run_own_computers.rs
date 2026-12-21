use laravel::prelude::*;

use crate::actions::own_computer;
use crate::models::{AgentRun, AgentRunPolicy, User};

/// Gives up a run that waits for Claude Code on its requester's computer: they may, and
/// so may anyone who could decline its change.
pub async fn destroy(Authenticated(user): Authenticated<User>, agent_run: AgentRun) -> laravel::Result<Redirect> {
    user.authorize(AgentRunPolicy::view, &agent_run).await?;
    if agent_run.requested_by_id != user.id {
        user.authorize(AgentRunPolicy::approve, &agent_run).await?;
    }
    own_computer::give_up(&agent_run, &user.name).await?;
    Ok(Redirect::back().with("status", "Run stopped."))
}
