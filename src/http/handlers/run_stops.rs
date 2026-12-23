use laravel::prelude::*;

use crate::actions::{own_computer, runs};
use crate::models::{AgentRun, AgentRunPolicy, User};

/// Stops a run that is queued or at work: whoever started it may, and so may anyone who
/// could decline its change.
pub async fn store(Authenticated(user): Authenticated<User>, agent_run: AgentRun) -> laravel::Result<Redirect> {
    user.authorize(AgentRunPolicy::stop, &agent_run).await?;
    match agent_run.on_own_computer() {
        true => own_computer::give_up(&agent_run, &user).await?,
        false => runs::stop(&agent_run, &user).await?,
    }
    Ok(Redirect::back().with("status", "Run stopped."))
}
