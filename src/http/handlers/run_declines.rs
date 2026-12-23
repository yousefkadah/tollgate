use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::runs as stages;
use crate::http::handlers::runs;
use crate::models::{AgentRun, AgentRunPolicy, User};

#[laravel::input]
#[validate(authorize(AgentRunPolicy::approve, route))]
pub struct DeclineRun {
    #[validate(required, max_length(2000))]
    reason: String,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    agent_run: AgentRun,
    Valid(form): Valid<DeclineRun>,
) -> laravel::Result<Redirect> {
    let reason = form.reason.trim().to_string();
    if reason.is_empty() {
        invalid!(reason => "Say why, so the person who asked for it knows what to change.");
    }
    let run = agent_run.clone();
    stages::carry_out(async move { stages::decline(&run, &user, &reason).await }).await?;

    Ok(redirect!(runs::show, &agent_run).with("status", "Declined. The run has ended and nothing will be delivered."))
}
