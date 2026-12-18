use laravel::queue::Queueable;
use laravel::workflow::{Run, workflow};

use crate::actions::runs;
use crate::models::RunMode;

/// One agent run, start to finish: seal, run the agent once, check scope, verify
/// independently, wait for a human to approve the exact candidate, then deliver.
#[derive(Queueable)]
pub struct RunAgent {
    pub agent_run_id: u64,
    pub mode: RunMode,
}

#[workflow(name = "tollgate.agent_run")]
impl RunAgent {
    async fn handle(self, run: &Run) -> laravel::Result<()> {
        let id = self.agent_run_id;

        // Each step is boxed so this future stays small: approval resumes it on the
        // request's own stack.
        run.step("seal", Box::pin(runs::seal(id))).await?;

        // Agents are billed per call, so a failed attempt is never retried...
        if !run.step("agent", Box::pin(runs::run_agent(id))).tries(1).await? {
            return Ok(());
        }

        if !run.step("inspect", Box::pin(runs::inspect(id))).await? || self.mode == RunMode::Analyze {
            return Ok(());
        }

        if !run.step("verify", Box::pin(runs::verify(id))).await? {
            return Ok(());
        }

        if self.mode == RunMode::Assist {
            return run.step("complete", Box::pin(runs::complete(id))).await;
        }

        let candidate = run.step("candidate", Box::pin(runs::propose_candidate(id))).await?;
        let granted = run.wait_for(runs::approval_token(id, &candidate)).await?;
        run.step("deliver", Box::pin(runs::deliver(id, granted.approval_id)))
            .await?;

        Ok(())
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        runs::fail(self.agent_run_id, &error.to_string()).await
    }
}
