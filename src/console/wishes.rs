use laravel::console::{Console, command};

use crate::actions::wishes;

/// Have Claude Code read for a wish and plan its tasks. The button on the page of a wish starts
/// this itself, apart from Tollgate's server, and leaves word for it. Without that it does nothing.
#[command("tollgate:read-wish")]
pub async fn read_wish(
    /// The ID of the wish.
    wish: u64,
    console: &mut Console,
) -> laravel::Result<()> {
    let shutdown = console.trap_shutdown()?;
    wishes::carry_out(wish, &shutdown).await
}

/// Start the tasks of wishes whose turn it is: those whose earlier tasks are merged. `serve` does
/// this every minute by itself.
#[command("tollgate:start-wish-tasks")]
pub async fn start_wish_tasks(console: &mut Console) -> laravel::Result<()> {
    let started = wishes::go_on_with_all().await?;
    if started > 0 {
        console.info(format!(
            "Started {started} {}.",
            if started == 1 { "task" } else { "tasks" }
        ));
    }
    Ok(())
}
