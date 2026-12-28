use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::runs as stages;
use crate::http::handlers::run_claude_sessions::go_on;
use crate::http::handlers::runs;
use crate::models::{AgentRun, AgentRunPolicy, User};

#[laravel::input]
#[validate(authorize(AgentRunPolicy::approve, route))]
pub struct SendBackRun {
    #[validate(required, max_length(4000))]
    notes: String,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    agent_run: AgentRun,
    Valid(form): Valid<SendBackRun>,
) -> laravel::Result<Redirect> {
    let notes = form.notes.trim().to_string();
    if notes.is_empty() {
        invalid!(notes => "Say what to change, so the agent knows what to do differently.");
    }
    let (before, by) = (agent_run.id, user.clone());
    let next = stages::carry_out(async move { stages::send_back(&agent_run, &by, &notes).await }).await?;
    let status = format!("Sent back. Attempt {} has started with your notes.", next.attempt);
    let status = go_on(status, next.clone(), before, user).await?;

    Ok(redirect!(runs::show, &next).with("status", status))
}
