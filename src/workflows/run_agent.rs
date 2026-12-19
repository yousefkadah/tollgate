use laravel::queue::Queueable;
use laravel::workflow::{Run, workflow};

use crate::actions::runs;
use crate::models::{JobKind, RunMode};
use crate::workers::{coordinator, finished};

/// One agent run, start to finish: seal, run the agent once, check scope, verify
/// independently, wait for a human to approve the exact candidate, then deliver.
#[derive(Queueable)]
pub struct RunAgent {
    pub agent_run_id: u64,
    pub mode: RunMode,
    /// Whether registered workers run the agent and the checks, rather than this
    /// deployment. Fixed when the run starts.
    #[serde(default)]
    pub on_workers: bool,
}

#[workflow(name = "tollgate.agent_run")]
impl RunAgent {
    async fn handle(self, run: &Run) -> laravel::Result<()> {
        let id = self.agent_run_id;

        // Each step is boxed so this future stays small: approval resumes it on the
        // request's own stack.
        run.step("seal", Box::pin(runs::seal(id))).await?;

        // Agents are billed per call, so a failed attempt is never retried...
        let ran = if self.on_workers {
            let job = run
                .step("agent job", Box::pin(coordinator::queue(id, JobKind::Agent)))
                .await?;
            run.wait_for(finished(id, JobKind::Agent))
                .timeout(coordinator::patience(JobKind::Agent))
                .await?;
            run.step("agent", Box::pin(coordinator::finish_agent(id, job)))
                .tries(1)
                .await?
        } else {
            run.step("agent", Box::pin(runs::run_agent(id))).tries(1).await?
        };
        if !ran {
            return Ok(());
        }

        if !run.step("inspect", Box::pin(runs::inspect(id))).await? || self.mode == RunMode::Analyze {
            return Ok(());
        }

        let verified = if self.on_workers {
            let job = run
                .step("checks job", Box::pin(coordinator::queue(id, JobKind::Checks)))
                .await?;
            run.wait_for(finished(id, JobKind::Checks))
                .timeout(coordinator::patience(JobKind::Checks))
                .await?;
            run.step("verify", Box::pin(coordinator::finish_checks(id, job)))
                .await?
        } else {
            run.step("verify", Box::pin(runs::verify(id))).await?
        };
        if !verified {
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
