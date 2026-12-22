use laravel::console::{Console, command};

use crate::actions::runs::run_url;
use crate::actions::{guides, own_computer};
use crate::models::AgentRun;

/// Have your own Claude Code explain a run's change, for its page. It can only read, and the
/// guide counts for nothing: you still decide.
#[command("tollgate:guide")]
pub async fn guide(
    /// The run's ID.
    run: u64,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(run) = AgentRun::find(run).await? else {
        console.error(format!("There is no run {run}."));
        return Ok(1);
    };
    let Some(version) = own_computer::version() else {
        console.error("Claude Code doesn't start here. Install it from https://claude.com/claude-code and sign in.");
        return Ok(1);
    };
    write(console, &run, &version).await
}

/// Asks whether to write a guide, once a change handed over waits for approval without one.
pub async fn offer(console: &mut Console, run: &AgentRun, version: &str) -> laravel::Result<()> {
    if guides::refusal(run).await?.is_some() || guides::has(run).await? {
        return Ok(());
    }
    let asked = console
        .confirm("Have Claude explain the change on its page? It uses a little of your plan.")
        .default(true)
        .await?;
    if asked {
        write(console, run, version).await?;
    }
    Ok(())
}

async fn write(console: &mut Console, run: &AgentRun, version: &str) -> laravel::Result<u8> {
    if let Some(why) = guides::refusal(run).await? {
        console.error(why);
        return Ok(1);
    }
    console.info("Claude Code reads the change now. This takes a minute or two.");
    match guides::write_here(run, version).await? {
        Ok(_) => {
            console.success(format!("The guide is on the run's page: {}", run_url(run.id)));
            Ok(0)
        }
        Err(why) => {
            console.error(format!(
                "There is no guide: {why}. The change itself is fine to read and approve."
            ));
            Ok(1)
        }
    }
}
