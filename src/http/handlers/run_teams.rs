use laravel::prelude::*;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};

use crate::actions::teams::{self, Choice};
use crate::http::handlers::run_claude_sessions::go_on;
use crate::models::{AgentRun, AgentRunPolicy, StoredPlan, User};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    AsPlanned,
    Changed,
    Alone,
}

#[laravel::input]
#[validate(authorize(AgentRunPolicy::plan, route))]
pub struct StartTeam {
    #[validate(required)]
    start: Start,
    /// The plan as the person changed it. The trust core reads it like the lead's.
    plan: Option<StoredPlan>,
}

/// Starts the team whose plan waits. The plan says who does what, never what is allowed, so
/// starting one approves nothing.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    agent_run: AgentRun,
    Valid(form): Valid<StartTeam>,
) -> laravel::Result<Redirect> {
    let choice = match (form.start, form.plan) {
        (Start::AsPlanned, _) => Choice::AsPlanned,
        (Start::Alone, _) => Choice::Alone,
        (Start::Changed, Some(plan)) => Choice::Changed(plan),
        (Start::Changed, None) => invalid!(plan => "There is no plan to start."),
    };
    teams::begin(&agent_run, &user, choice).await?;
    let id = agent_run.id;
    let status = go_on("The team started.".into(), agent_run, id, user).await?;
    Ok(Redirect::back().with("status", status))
}
