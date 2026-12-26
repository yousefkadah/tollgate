use laravel::console::command;

use crate::workers::coordinator;

/// Go on with a run whose change was handed over. `tollgate:claude` starts this itself, apart
/// from its terminal, so that closing the terminal ends nothing.
#[command("tollgate:go-on")]
pub async fn go_on(
    /// The ID of the job that the change answers.
    job: u64,
) -> laravel::Result<()> {
    coordinator::go_on(job).await
}
