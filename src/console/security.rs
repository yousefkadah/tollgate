use laravel::console::{Console, command};

use crate::actions::own_computer;
use crate::actions::runs::run_url;
use crate::actions::security as lists;
use crate::models::AgentRun;

/// Have your own Claude Code check a run's change against the security lists it touches. It
/// can only read. You look at what it leaves open before you approve.
#[command("tollgate:security")]
pub async fn security(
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
    check(console, &run, &version).await
}

/// Asks whether to check a change that was handed over and waits for approval, if it touches
/// a security list and wasn't checked.
pub async fn offer(console: &mut Console, run: &AgentRun, version: &str) -> laravel::Result<()> {
    if lists::refusal(run).await?.is_some() || lists::has(run).await? {
        return Ok(());
    }
    let topics: Vec<String> = lists::asked(run)?
        .iter()
        .map(|topic| topic.name.to_lowercase())
        .collect();
    let asked = console
        .confirm(format!(
            "This change is about {}. Have Claude check it against the security list? It uses a little of your plan.",
            and(&topics)
        ))
        .default(true)
        .await?;
    if asked {
        check(console, run, version).await?;
    }
    Ok(())
}

async fn check(console: &mut Console, run: &AgentRun, version: &str) -> laravel::Result<u8> {
    if let Some(why) = lists::refusal(run).await? {
        console.error(why);
        return Ok(1);
    }
    let points: usize = lists::asked(run)?.iter().map(|topic| topic.points.len()).sum();
    console.info(format!(
        "Claude Code goes through {points} points now. This takes a few minutes."
    ));
    match lists::check_here(run, version).await? {
        Ok(check) => {
            let said = match check.open().count() {
                0 => "Every point is met or not about this change".to_string(),
                1 => "1 open point. Look at it before you approve".to_string(),
                open => format!("{open} open points. Look at them before you approve"),
            };
            console.success(format!("{said}: {}", run_url(run.id)));
            Ok(0)
        }
        Err(why) => {
            console.error(format!(
                "There is no check: {why}. Go through the list on the run's page yourself, or try again with `tollgate:security {}`.",
                run.id
            ));
            Ok(1)
        }
    }
}

/// `names` as a sentence lists them.
fn and(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [only] => only.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}
