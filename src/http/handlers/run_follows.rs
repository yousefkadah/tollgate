use laravel::prelude::*;

use crate::actions::change_sets;
use crate::models::{AgentRun, AgentRunPolicy, User};

/// Lets a change merge without waiting for the one it follows. For whoever may approve it.
pub async fn destroy(Authenticated(user): Authenticated<User>, agent_run: AgentRun) -> laravel::Result<Redirect> {
    user.authorize(AgentRunPolicy::approve, &agent_run).await?;
    change_sets::let_go(&agent_run, &user).await?;
    Ok(
        Redirect::to(format!("/runs/{}", agent_run.id))
            .with("status", "This change no longer waits for the other one."),
    )
}
