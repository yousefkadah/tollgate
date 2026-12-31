use laravel::console::{Console, command};

use crate::actions::preparations;

/// Have Claude Code work out how a project is checked. The button on the page that adds one starts
/// this itself, apart from Tollgate's server, and leaves word for it. Without that it does nothing.
#[command("tollgate:prepare-project")]
pub async fn prepare_project(
    /// The ID of what was asked for.
    preparation: u64,
    console: &mut Console,
) -> laravel::Result<()> {
    let shutdown = console.trap_shutdown()?;
    preparations::carry_out(preparation, &shutdown).await
}
