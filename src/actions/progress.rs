//! How far each run has got, step by step, read from its journal and status, for the runs
//! pages to draw. It decides nothing: the workflow and the trust core do, and this only
//! reports what they recorded.

use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::integrations::OutcomeState;
use crate::models::{AgentRun, CodeHost, RunEvent, RunMode, RunStatus};

/// The journal entries that mark a step done, for loading only those.
pub const KINDS: [&str; 6] = [
    "sealed",
    "agent.finished",
    "scope.checked",
    "verified",
    "approved",
    "delivered",
];

/// One step of a run.
#[derive(Debug, Serialize)]
pub struct Step {
    pub key: &'static str,
    pub label: &'static str,
    pub state: StepState,
    /// When it was done, or when it failed.
    pub at: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    Done,
    /// The run is on this step now, or waiting on it: an approval, a merge.
    Current,
    /// The run stopped here.
    Failed,
    Waiting,
}

/// A run's steps for its mode. Analyze runs end after the scope check, assist runs after
/// verification, and build runs go on to approval, delivery and, on a code host, the merge.
fn plan(mode: RunMode, host: CodeHost) -> &'static [(&'static str, &'static str)] {
    const BUILD: [(&str, &str); 7] = [
        ("sealed", "Sealed"),
        ("agent", "Agent"),
        ("scope", "Scope check"),
        ("verified", "Verified"),
        ("approved", "Approved"),
        ("delivered", "Delivered"),
        ("merged", "Merged"),
    ];
    const ASSIST: [(&str, &str); 5] = [
        ("sealed", "Sealed"),
        ("agent", "Agent"),
        ("scope", "Scope check"),
        ("verified", "Verified"),
        ("finished", "Finished"),
    ];
    const ANALYZE: [(&str, &str); 4] = [
        ("sealed", "Sealed"),
        ("agent", "Agent"),
        ("scope", "Scope check"),
        ("finished", "Finished"),
    ];
    match mode {
        // Nothing tells Tollgate when the owner of a local repository merges a change.
        RunMode::Build if host == CodeHost::Local => &BUILD[..6],
        RunMode::Build => &BUILD,
        RunMode::Assist => &ASSIST,
        RunMode::Analyze => &ANALYZE,
    }
}

/// The steps of `run` on a repository at `host`, from its journal entries in `events`
/// (others are ignored).
pub fn of(run: &AgentRun, host: CodeHost, events: &[RunEvent]) -> Vec<Step> {
    let first = |kind: &str| {
        events
            .iter()
            .filter(|event| event.agent_run_id == run.id && event.kind == kind)
            .min_by_key(|event| event.seq)
    };
    let passed = |event: &RunEvent| {
        serde_json::from_str::<Value>(&event.payload).is_ok_and(|payload| payload["passed"] != false)
    };
    let outcome = run.outcome.as_ref().map(|outcome| &outcome.0);

    // What the journal says of each step: done, failed, or not reached.
    let recorded = |key: &str| -> Option<(StepState, Option<Timestamp>)> {
        let checked = |kind: &str| {
            first(kind).map(|event| {
                let state = if passed(event) {
                    StepState::Done
                } else {
                    StepState::Failed
                };
                (state, event.created_at)
            })
        };
        match key {
            "sealed" => checked("sealed"),
            "agent" => checked("agent.finished"),
            "scope" => checked("scope.checked"),
            "verified" => checked("verified"),
            "approved" => checked("approved"),
            "delivered" => checked("delivered"),
            "merged" => outcome.map(|outcome| {
                let state = if outcome.state == OutcomeState::Merged {
                    StepState::Done
                } else {
                    StepState::Failed
                };
                (state, Some(outcome.at))
            }),
            _ => (run.status == RunStatus::Completed).then_some((StepState::Done, Some(run.updated_at))),
        }
    };

    let stopped = matches!(
        run.status,
        RunStatus::Rejected | RunStatus::Failed | RunStatus::Blocked | RunStatus::Declined | RunStatus::SentBack
    );
    let mut reached_end = false;
    plan(run.mode, host)
        .iter()
        .map(|&(key, label)| {
            let (state, at) = if reached_end {
                (StepState::Waiting, None)
            } else {
                match recorded(key) {
                    Some((StepState::Done, at)) => (StepState::Done, at),
                    Some((state, at)) => {
                        reached_end = true;
                        (state, at)
                    }
                    None => {
                        reached_end = true;
                        if stopped {
                            (StepState::Failed, Some(run.updated_at))
                        } else {
                            (StepState::Current, None)
                        }
                    }
                }
            };
            Step { key, label, state, at }
        })
        .collect()
}
