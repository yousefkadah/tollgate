use laravel::prelude::*;

use crate::actions::runs as stages;
use crate::http::handlers::runs;
use crate::models::{AgentRun, AgentRunPolicy, User};

#[laravel::input]
#[validate(authorize(AgentRunPolicy::approve, route))]
pub struct ApproveRun {
    #[validate(required, max_length(32))]
    code: String,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    agent_run: AgentRun,
    Valid(form): Valid<ApproveRun>,
) -> laravel::Result<Redirect> {
    stages::approve(&agent_run, &user, &form.code).await?;

    Ok(redirect!(runs::show, &agent_run).with("status", "Approved. Tollgate is delivering the change."))
}
