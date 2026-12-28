use laravel::console::{Console, command};

use crate::actions::claude_sessions;

/// Have Claude Code work on a run with nobody beside it. The button on the run's page starts this
/// itself, apart from Tollgate's server, and leaves a session for it. Without one it does nothing.
#[command("tollgate:claude-alone")]
pub async fn claude_alone(
    /// The ID of the session.
    session: u64,
    console: &mut Console,
) -> laravel::Result<()> {
    let shutdown = console.trap_shutdown()?;
    claude_sessions::carry_out(session, &shutdown).await
}
