//! Workers: machines that run agents and checks for one organization, away from the
//! control plane.
//!
//! The control plane keeps everything a run is decided by: the seal, the scope check,
//! the candidate, approval, delivery and every secret. A worker only ever receives a
//! sealed tree and what to run on it, and sends back the agent's changes as a bundle,
//! the checks' report or the reviewers' answers. None is taken on trust: the changes are
//! rebuilt on the control plane's own seal and scope-checked there, a report counts only
//! if it answers the run's required checks for the exact seal and patch, and the trust
//! core reads the reviewers' answers, which can only add to what the change needs. The
//! checks and the reviewers never run on the worker that ran the agent.
//!
//! Workers ask for work over HTTPS with their own token, which works on the worker
//! routes only. [`coordinator`] is the control plane's side and [`runner`] the worker's.

pub mod coordinator;
pub mod runner;

use laravel::workflow::Token;
use serde::{Deserialize, Serialize};

use crate::actions::reviewers::{Reviewed, ReviewerJob};
use crate::actions::runs::{AgentJob, AgentRan};
use crate::models::{CheckSpec, JobKind, ServiceSpec};
use crate::support::artifacts::StoredReport;

/// What a worker asks with: the sandbox it runs agents and checks in.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Claim {
    pub sandbox: String,
}

/// A job a worker took, with everything it needs except the sealed tree, which it
/// downloads separately.
#[derive(Clone, Serialize, Deserialize)]
pub struct Assignment {
    pub job: u64,
    pub run: u64,
    pub base_commit: String,
    /// The sealed tree's hash; the downloaded seal must have it.
    pub seal: String,
    pub work: Work,
}

/// What to run on the seal.
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Work {
    Agent(AgentJob),
    Checks(ChecksJob),
    Review(ReviewJob),
}

/// The required checks, to run on the seal with the patch applied.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChecksJob {
    pub image: String,
    pub checks: Vec<CheckSpec>,
    pub timeout_seconds: u64,
    /// The patch's bytes, base64.
    pub patch: String,
    /// The tree hash the patched seal must have.
    pub patch_tree: String,
    /// The services the checks run beside. The report must name them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<ServiceSpec>,
}

/// The run's reviewers, to run one after another on the seal with the patch applied.
#[derive(Clone, Serialize, Deserialize)]
pub struct ReviewJob {
    /// The patch's bytes, base64.
    pub patch: String,
    /// The tree hash the patched seal must have.
    pub patch_tree: String,
    pub reviewers: Vec<ReviewerJob>,
}

/// What a worker sends back.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobResult {
    /// The agent ran: how it ended, and its changes to the seal as a bundle, base64.
    Agent { ran: AgentRan, changes: String },
    /// The checks ran.
    Checks { report: StoredReport },
    /// The reviewers ran, or some couldn't.
    Review { reviewed: Vec<Reviewed> },
    /// The worker couldn't do the job.
    Failed { error: String },
}

/// What a finished job tells its waiting run.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JobDone {
    pub job: u64,
}

/// The token a run waits on until its job of `kind` is done. One per run and kind, so
/// the run can claim it when it starts and a fast worker's answer is never lost.
pub fn finished(run_id: u64, kind: JobKind) -> Token<JobDone> {
    Token::new(format!("agent-runs.{run_id}.{}-job", kind.as_str()))
}
