//! What a chief engineer needs to judge a rollout, computed from Tollgate's own records
//! over a window of days. Metrics that need outside data are named, not guessed.

use std::collections::BTreeMap;

use laravel::time::{Dates, Timestamp, ToSpan};
use serde::Serialize;
use serde_json::Value;

use crate::integrations::OutcomeState;
use crate::models::{AgentRun, Approval, Organization, Project, ReviewerRun, RuleVersion, RunEvent, RunStatus, User};

#[derive(Debug, Serialize)]
pub struct Metrics {
    pub days: i64,
    pub runs: usize,
    pub by_status: BTreeMap<String, usize>,
    pub delivered: usize,
    /// From a run's start to its delivery.
    pub time_to_delivery: Spread,
    /// From delivery to the code host merging the request.
    pub time_to_merge: Spread,
    /// Delivered requests the code host merged.
    pub merged: usize,
    /// Delivered requests closed without a merge.
    pub closed_unmerged: usize,
    /// Merges whose head was not the delivered commit: commits were added that no one
    /// approved in Tollgate.
    pub merged_with_other_commits: usize,
    /// From a candidate being ready to its approval.
    pub review_wait: Spread,
    /// Runs waiting for approval now, whenever they started.
    pub awaiting_approval: usize,
    pub approvals_by_reviewer: Vec<(String, usize)>,
    /// Runs the scope check stopped.
    pub scope_rejections: usize,
    /// Runs stopped because stored artifacts changed after approval.
    pub integrity_blocks: usize,
    /// Verifications whose required checks failed.
    pub verification_failures: usize,
    /// Approvals by the person who started the run, where the rules allowed it.
    pub self_approvals: usize,
    pub spent_cents: i64,
    /// Everything spent in the window, failed runs included, per delivered change.
    pub cost_per_delivered_change_cents: Option<i64>,
    pub not_measured: Vec<&'static str>,
}

/// Median and 90th percentile, in seconds.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Spread {
    pub count: usize,
    pub median_seconds: Option<i64>,
    pub p90_seconds: Option<i64>,
}

impl Spread {
    pub fn of(mut seconds: Vec<i64>) -> Spread {
        seconds.sort_unstable();
        let at = |fraction: f64| {
            let last = seconds.len().checked_sub(1)?;
            seconds.get(((last as f64) * fraction).round() as usize).copied()
        };
        Spread {
            count: seconds.len(),
            median_seconds: at(0.5),
            p90_seconds: at(0.9),
        }
    }
}

const NOT_MEASURED: [&str; 3] = [
    "Escaped defects: needs reverts and incidents traced back to delivered changes.",
    "Gate accuracy: needs those post-merge outcomes to say which verdicts were right.",
    "Bypasses: changes that reached protected branches without Tollgate are only visible on the code host.",
];

pub async fn for_organization(organization: &Organization, days: i64) -> laravel::Result<Metrics> {
    let since: Timestamp = (laravel::now() - days.days()).timestamp();
    let projects: Vec<u64> = Project::query()
        .filter(Project::organization_id.eq(organization.id))
        .pluck(Project::id)
        .await?;
    let runs = AgentRun::query()
        .filter(AgentRun::project_id.is_in(projects.clone()) & AgentRun::created_at.ge(since))
        .get()
        .await?;
    let run_ids: Vec<u64> = runs.iter().map(|run| run.id).collect();
    let events = RunEvent::query()
        .filter(
            RunEvent::agent_run_id.is_in(run_ids.clone())
                & RunEvent::kind.is_in([
                    "candidate.proposed",
                    "approved",
                    "delivered",
                    "verified",
                    "delivery.refused",
                ]),
        )
        .get()
        .await?;
    let approvals = Approval::query()
        .filter(Approval::agent_run_id.is_in(run_ids.clone()))
        .get()
        .await?;
    let awaiting_approval = AgentRun::query()
        .filter(AgentRun::project_id.is_in(projects) & AgentRun::status.eq(RunStatus::AwaitingApproval))
        .count()
        .await? as usize;

    let first = |run: u64, kind: &str| {
        events
            .iter()
            .filter(|event| event.agent_run_id == run && event.kind == kind)
            .filter_map(|event| event.created_at)
            .min()
    };
    let mut by_status = BTreeMap::new();
    let (mut to_delivery, mut to_merge, mut review_wait) = (Vec::new(), Vec::new(), Vec::new());
    let (mut merged, mut closed_unmerged, mut merged_with_other_commits) = (0, 0, 0);
    for run in &runs {
        *by_status.entry(status_name(run.status)).or_insert(0) += 1;
        let delivered = first(run.id, "delivered");
        if let Some(delivered) = delivered {
            to_delivery.push(run.created_at.diff_in_seconds(&delivered));
        }
        match run.outcome.as_ref().map(|outcome| &outcome.0) {
            Some(outcome) if outcome.state == OutcomeState::Merged => {
                merged += 1;
                if let Some(delivered) = delivered {
                    to_merge.push(delivered.diff_in_seconds(&outcome.at));
                }
                let commit = run.delivery.as_ref().map(|delivery| delivery.0.commit.as_str());
                if matches!(outcome.head.as_deref(), Some(head) if Some(head) != commit) {
                    merged_with_other_commits += 1;
                }
            }
            Some(_) => closed_unmerged += 1,
            None => {}
        }
        if let (Some(ready), Some(approved)) = (first(run.id, "candidate.proposed"), first(run.id, "approved")) {
            review_wait.push(ready.diff_in_seconds(&approved));
        }
    }

    let mut reviewers: BTreeMap<u64, usize> = BTreeMap::new();
    let mut self_approvals = 0;
    for approval in &approvals {
        *reviewers.entry(approval.approver_id).or_insert(0) += 1;
        let requester = runs
            .iter()
            .find(|run| run.id == approval.agent_run_id)
            .map(|run| run.requested_by_id);
        if requester == Some(approval.approver_id) {
            self_approvals += 1;
        }
    }
    let mut approvals_by_reviewer = Vec::new();
    for (id, count) in reviewers {
        let name = User::find(id).await?.map_or_else(|| format!("#{id}"), |user| user.name);
        approvals_by_reviewer.push((name, count));
    }
    approvals_by_reviewer.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let count = |status: RunStatus| runs.iter().filter(|run| run.status == status).count();
    let refused = events.iter().filter(|event| event.kind == "delivery.refused").count();
    let verification_failures = events
        .iter()
        .filter(|event| event.kind == "verified" && payload(event)["passed"] == Value::Bool(false))
        .count();
    let delivered = count(RunStatus::Delivered);
    let reviewers = ReviewerRun::query()
        .filter(ReviewerRun::agent_run_id.is_in(run_ids.clone()))
        .get()
        .await?;
    let spent_cents: i64 = runs.iter().map(|run| run.budget_spent_cents).sum::<i64>()
        + reviewers
            .iter()
            .map(|reviewer| reviewer.budget_spent_cents)
            .sum::<i64>();

    Ok(Metrics {
        days,
        runs: runs.len(),
        by_status,
        delivered,
        time_to_delivery: Spread::of(to_delivery),
        time_to_merge: Spread::of(to_merge),
        merged,
        closed_unmerged,
        merged_with_other_commits,
        review_wait: Spread::of(review_wait),
        awaiting_approval,
        approvals_by_reviewer,
        scope_rejections: count(RunStatus::Rejected),
        integrity_blocks: count(RunStatus::Blocked).max(refused),
        verification_failures,
        self_approvals,
        spent_cents,
        cost_per_delivered_change_cents: (delivered > 0).then(|| spent_cents / delivered as i64),
        not_measured: NOT_MEASURED.to_vec(),
    })
}

/// How a shadow rule version would have judged the runs it watched.
#[derive(Debug, Serialize)]
pub struct ShadowReport {
    pub checked: usize,
    pub would_block: usize,
    /// The most recent runs it would have stopped, with why.
    pub examples: Vec<(u64, Vec<String>)>,
}

pub async fn shadow_report(version: &RuleVersion) -> laravel::Result<ShadowReport> {
    let events = RunEvent::query()
        .filter(RunEvent::kind.eq("shadow.checked"))
        .order_by(RunEvent::id.desc())
        .limit(5000)
        .get()
        .await?;
    let mine: Vec<(u64, Value)> = events
        .iter()
        .map(|event| (event.agent_run_id, payload(event)))
        .filter(|(_, payload)| payload["rule_version"].as_u64() == Some(version.id))
        .collect();
    let blocked: Vec<&(u64, Value)> = mine.iter().filter(|(_, payload)| payload["passed"] == false).collect();
    Ok(ShadowReport {
        checked: mine.len(),
        would_block: blocked.len(),
        examples: blocked
            .iter()
            .take(10)
            .map(|(run, payload)| {
                let violations = payload["violations"]
                    .as_array()
                    .map(|list| list.iter().filter_map(|v| v.as_str().map(String::from)).collect())
                    .unwrap_or_default();
                (*run, violations)
            })
            .collect(),
    })
}

fn payload(event: &RunEvent) -> Value {
    serde_json::from_str(&event.payload).unwrap_or(Value::Null)
}

fn status_name(status: RunStatus) -> String {
    serde_json::to_value(status)
        .ok()
        .and_then(|value| value.as_str().map(String::from))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::Spread;

    #[test]
    fn spreads_pick_the_median_and_ninetieth_percentile() {
        assert_eq!(Spread::of(vec![]), Spread::default());
        let spread = Spread::of((1..=10).rev().collect());
        assert_eq!(
            (spread.count, spread.median_seconds, spread.p90_seconds),
            (10, Some(6), Some(9))
        );
        assert_eq!(Spread::of(vec![42]).median_seconds, Some(42));
    }
}
