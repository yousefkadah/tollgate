use laravel::prelude::*;

use crate::actions::runs as stages;
use crate::http::handlers::runs;
use crate::models::{AgentRun, AgentRunPolicy, CodeHost, Project, User};

#[laravel::input]
#[validate(authorize(AgentRunPolicy::approve, route))]
pub struct ApproveRun {
    #[validate(required, max_length(32))]
    code: String,
    /// The open points of the security check the approver ticked, by key.
    #[serde(default)]
    looked_at: Vec<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    agent_run: AgentRun,
    Valid(form): Valid<ApproveRun>,
) -> laravel::Result<Redirect> {
    let run = agent_run.clone();
    let still_needed =
        stages::carry_out(async move { stages::approve(&run, &user, &form.code, &form.looked_at).await }).await?;
    let status = if !still_needed.is_empty() {
        format!("Approved. The change waits for {}.", stages::describe(&still_needed))
    } else if Project::find_or_fail(agent_run.project_id).await?.code_host == CodeHost::Local {
        // Here Tollgate only hands the change out. Whoever asked for it does the rest.
        "Approved. What is left to do is below: the change isn't in the folder yet.".to_string()
    } else {
        "Approved. Tollgate is delivering the change.".to_string()
    };

    Ok(redirect!(runs::show, &agent_run).with("status", status))
}
