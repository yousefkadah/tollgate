use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::claude_sessions::{self, Asked};
use crate::actions::runs as stages;
use crate::models::{AgentRun, AgentRunPolicy, RunMode, User};

#[laravel::input]
#[validate(authorize(AgentRunPolicy::view, route))]
pub struct StartClaude {
    /// What the person adds to the task.
    #[validate(max_length(4000))]
    note: Option<String>,
    /// Whether it starts from the source, without what is there already.
    #[serde(default)]
    afresh: bool,
}

/// Starts the person's own Claude Code on their run. The trust core decides who may.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    agent_run: AgentRun,
    Valid(form): Valid<StartClaude>,
) -> laravel::Result<Redirect> {
    let asked = Asked {
        note: form.note,
        afresh: form.afresh,
    };
    // A page that is closed meanwhile takes nothing along.
    let started = stages::carry_out(async move {
        let run = claude_sessions::whole(&agent_run).await?;
        claude_sessions::start(&run, &user, asked).await
    });
    if let Err(why) = started.await? {
        invalid!(claude => why);
    }
    Ok(Redirect::back().with("status", "Claude Code is at work. You can close this page."))
}

/// Has Claude Code go on with `run` where `user` last started it from the page of the run
/// `before`, and says after `status` how that went.
pub(super) async fn go_on(status: String, run: AgentRun, before: u64, user: User) -> laravel::Result<String> {
    let id = run.id;
    let gone_on = stages::carry_out(async move { claude_sessions::go_on(&run, before, &user).await });
    Ok(match gone_on.await? {
        None => status,
        Some(Ok(())) => format!("{status} {}", claude_sessions::begun(id).await?),
        Some(Err(why)) => format!("{status} Claude Code didn’t start: {why}"),
    })
}

/// Stops it. What it changed so far stays in the run's folder.
pub async fn destroy(Authenticated(user): Authenticated<User>, agent_run: AgentRun) -> laravel::Result<Redirect> {
    user.authorize(AgentRunPolicy::view, &agent_run).await?;
    let run = claude_sessions::whole(&agent_run).await?;
    if let Err(why) = claude_sessions::stop(&run, &user).await? {
        invalid!(claude => why);
    }
    let status = match run.mode {
        RunMode::Analyze => "Claude Code stopped. There is no report yet.",
        RunMode::Assist | RunMode::Build => "Claude Code stopped. What it did is kept.",
    };
    Ok(Redirect::back().with("status", status))
}
