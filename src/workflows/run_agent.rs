use std::pin::Pin;

use laravel::queue::Queueable;
use laravel::workflow::{Run, workflow};

use crate::actions::{reviewers, runs};
use crate::models::{JobKind, RunMode};
use crate::workers::{coordinator, finished};

/// One agent run, start to finish: seal, run the agent once, check scope, verify
/// independently, have the rules' reviewers read the change, wait for people to approve
/// the exact candidate, then deliver.
#[derive(Queueable)]
pub struct RunAgent {
    pub agent_run_id: u64,
    pub mode: RunMode,
    /// Whether registered workers run the agent and the checks, rather than this
    /// deployment. Fixed when the run starts.
    #[serde(default)]
    pub on_workers: bool,
    /// Whether the person who started the run runs its agent, on their own computer.
    #[serde(default)]
    pub on_own_computer: bool,
}

#[workflow(name = "tollgate.agent_run")]
impl RunAgent {
    async fn handle(self, run: &Run) -> laravel::Result<()> {
        let id = self.agent_run_id;

        run.step("seal", heap(|| runs::seal(id))).await?;

        // Who runs the agent when this deployment doesn't.
        let elsewhere = match (self.on_own_computer, self.on_workers) {
            (true, _) => Some(JobKind::Person),
            (false, true) => Some(JobKind::Agent),
            (false, false) => None,
        };
        // Agents are billed per call, so a failed attempt is never retried...
        let ran = if let Some(kind) = elsewhere {
            let job = run.step("agent job", heap(|| coordinator::queue(id, kind))).await?;
            run.wait_for(finished(id, kind))
                .timeout(coordinator::patience(kind))
                .await?;
            run.step("agent", heap(|| coordinator::finish_agent(id, job)))
                .tries(1)
                .await?
        } else {
            run.step("agent", heap(|| runs::run_agent(id))).tries(1).await?
        };
        if !ran {
            return Ok(());
        }

        heap(|| after_the_agent(run, id, self.mode, self.on_workers)).await
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        runs::fail(self.agent_run_id, &error.to_string()).await
    }
}

/// Everything that follows once there is a tree with a change in it, whoever made it: the
/// scope check, the required checks, the reviewers, the approval and the delivery.
pub(super) async fn after_the_agent(run: &Run, id: u64, mode: RunMode, on_workers: bool) -> laravel::Result<()> {
    if !run.step("inspect", heap(|| runs::inspect(id))).await? || mode == RunMode::Analyze {
        return Ok(());
    }

    let verified = if on_workers {
        let job = run
            .step("checks job", heap(|| coordinator::queue(id, JobKind::Checks)))
            .await?;
        run.wait_for(finished(id, JobKind::Checks))
            .timeout(coordinator::patience(JobKind::Checks))
            .await?;
        run.step("verify", heap(|| coordinator::finish_checks(id, job))).await?
    } else {
        run.step("verify", heap(|| runs::verify(id))).await?
    };
    if !verified {
        // Starts another attempt where the rules say so. That one is a run of its own.
        return run.step("retry", heap(|| runs::retry(id))).tries(1).await;
    }

    if mode == RunMode::Assist {
        return run.step("complete", heap(|| runs::complete(id))).await;
    }

    // Reviewers only ever add to what the change needs, so they never stop the run.
    let reviewed = if !on_workers {
        run.step("review", heap(|| reviewers::review(id))).tries(1).await?
    } else if run.step("reviewers", heap(|| reviewers::needed(id))).await? {
        let job = run
            .step("review job", heap(|| coordinator::queue(id, JobKind::Review)))
            .await?;
        run.wait_for(finished(id, JobKind::Review))
            .timeout(coordinator::patience(JobKind::Review))
            .await?;
        run.step("review", heap(|| coordinator::finish_review(id, job)))
            .tries(1)
            .await?
    } else {
        true
    };
    if !reviewed {
        return Ok(());
    }

    let candidate = run.step("candidate", heap(|| runs::propose_candidate(id))).await?;
    let decision = run.wait_for(runs::approval_token(id, &candidate)).await?;
    // Declining ended the run already; there is nothing left to do.
    let Some(approval_id) = decision.approval_id else {
        return Ok(());
    };
    run.step("deliver", heap(|| runs::deliver(id, approval_id))).await?;

    Ok(())
}

/// Makes a step's future on the heap, in a stack frame that is gone once it is made.
/// Approval resumes the workflow on the request's own stack, which `handle` would
/// otherwise fill with room for every step.
pub(super) fn heap<F: Future>(step: impl FnOnce() -> F) -> Pin<Box<F>> {
    Box::pin(step())
}
