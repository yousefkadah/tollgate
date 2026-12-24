//! What a chief engineer needs to judge a rollout, computed from Tollgate's own records
//! over a window of days, what post-merge audits found, and whether the signals behind
//! merged proposals came back. Metrics that need outside data are named, not guessed.

use std::collections::{BTreeMap, BTreeSet};

use laravel::time::{Dates, Timestamp, ToSpan};
use serde::Serialize;
use serde_json::Value;

use crate::actions::scorecards::{self, Scorecards};
use crate::actions::{audits, improvements};
use crate::integrations::OutcomeState;
use crate::models::{
    AgentRun, Approval, GatewayRequest, Improvement, ImprovementKind, ImprovementOutcome, ImprovementState,
    Organization, Project, Provider, ReviewerRun, RuleVersion, RunEvent, RunStatus, User,
};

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
    /// The tokens used of people's own plans, which have no price per call.
    pub plan_tokens: i64,
    /// Everything spent in the window, failed runs included, per delivered change whose
    /// run the organization paid for.
    pub cost_per_delivered_change_cents: Option<i64>,
    /// What became of merged changes, by risk, from audits made in the window.
    pub audits: Calibration,
    /// What became of the proposals made in the window, and whether their signals came
    /// back.
    pub proposals: ProposalOutcomes,
    /// Each agent on each model route, overall and by project.
    pub scorecards: Scorecards,
    pub not_measured: Vec<&'static str>,
}

/// Proposals from production signals and what became of their signals after the change
/// merged, by kind.
#[derive(Debug, Serialize)]
pub struct ProposalOutcomes {
    /// How long after its merge a proposal is followed up.
    pub after_days: i64,
    pub kinds: Vec<KindOutcome>,
    /// The proposals whose signal came back, the most recently followed up first.
    pub came_back: Vec<CameBack>,
}

/// What became of the proposals of one kind made in the window: dismissed or started,
/// merged, and once followed up, whether the signal came back or stayed away.
#[derive(Debug, Serialize)]
pub struct KindOutcome {
    pub kind: ImprovementKind,
    pub proposed: usize,
    pub dismissed: usize,
    pub started: usize,
    pub merged: usize,
    pub came_back: usize,
    pub stayed_away: usize,
}

#[derive(Debug, Serialize)]
pub struct CameBack {
    pub improvement_id: u64,
    pub run_id: Option<u64>,
    pub kind: ImprovementKind,
    pub provider: Provider,
    pub reference: String,
    pub title: String,
    pub came_back_at: Option<Timestamp>,
    /// For a runbook from an incident, minutes to resolve the original and the first
    /// incident like it after the merge.
    pub resolve_minutes_before: Option<i64>,
    pub resolve_minutes_after: Option<i64>,
}

/// Post-merge audits set against the risk each change was scored at, for a chief
/// engineer to judge whether the review rules ask for the right people.
#[derive(Debug, Serialize)]
pub struct Calibration {
    /// How long after its merge a change is audited.
    pub after_days: i64,
    /// Low, medium and high, then changes delivered without a score, if any.
    pub bands: Vec<BandOutcome>,
    /// Each risk factor, with how many audited changes had it and how many weren't kept.
    pub factors: Vec<FactorOutcome>,
    /// The most recent changes not kept.
    pub not_kept: Vec<NotKept>,
    /// What the audits say about the score, when there are enough of them to say it.
    pub signal: Option<String>,
}

#[derive(Debug, Default, PartialEq, Serialize)]
pub struct BandOutcome {
    pub band: String,
    pub audited: usize,
    pub kept: usize,
    pub reworked: usize,
    pub reverted: usize,
}

impl BandOutcome {
    fn not_kept(&self) -> usize {
        self.reworked + self.reverted
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct FactorOutcome {
    pub factor: String,
    pub audited: usize,
    pub not_kept: usize,
}

#[derive(Debug, Serialize)]
pub struct NotKept {
    pub run_id: u64,
    pub ticket: String,
    pub score: Option<u32>,
    pub band: String,
    pub fate: String,
    /// The files not as the change left them.
    pub paths: Vec<String>,
    pub audited_at: Option<Timestamp>,
}

/// Fewer audited changes than this in a band are too few to compare.
const COMPARABLE: usize = 10;
const LISTED: usize = 20;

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
    "Incidents: audits see a change reworked or reverted, not an outage or a bug report traced back to it.",
    "Gate accuracy: audits follow the changes people approved, not the ones the gate stopped.",
    "Bypasses: changes that reached protected branches without Tollgate are only visible on the code host.",
];

/// The numbers of `organization`, or of `only` one of its projects.
pub async fn for_organization(
    organization: &Organization,
    days: i64,
    only: Option<&Project>,
) -> laravel::Result<Metrics> {
    let since: Timestamp = (laravel::now() - days.days()).timestamp();
    let owned = match only {
        Some(project) => vec![project.clone()],
        None => {
            Project::query()
                .filter(Project::organization_id.eq(organization.id))
                .get()
                .await?
        }
    };
    let projects: Vec<u64> = owned.iter().map(|project| project.id).collect();
    let runs = AgentRun::query()
        .filter(AgentRun::project_id.is_in(projects.clone()) & AgentRun::created_at.ge(since))
        .get()
        .await?;
    // A team's run is one change, whose cost is what every one of its agents spent.
    let (runs, parts): (Vec<AgentRun>, Vec<AgentRun>) = runs.into_iter().partition(|run| !run.is_part());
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
        .filter(AgentRun::project_id.is_in(projects.clone()) & AgentRun::status.eq(RunStatus::AwaitingApproval))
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
            Some(outcome) if outcome.state == OutcomeState::Closed => closed_unmerged += 1,
            // Still open, or gone on in a later attempt, which has an end of its own.
            _ => {}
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
    let agents = || runs.iter().chain(&parts);
    let spent_cents: i64 = agents().map(|run| run.budget_spent_cents).sum::<i64>()
        + reviewers
            .iter()
            .map(|reviewer| reviewer.budget_spent_cents)
            .sum::<i64>();
    let plan_tokens: Option<i64> = GatewayRequest::query()
        .filter(
            GatewayRequest::agent_run_id.is_in(agents().map(|run| run.id).collect::<Vec<_>>())
                & GatewayRequest::plan_user_id.is_not_null(),
        )
        .sum(GatewayRequest::plan_tokens)
        .await?;
    // A change made on someone's plan cost the organization nothing, which would make the
    // others look cheaper than they were.
    let paid_for = runs
        .iter()
        .filter(|run| run.status == RunStatus::Delivered && !run.on_own_plan())
        .count();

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
        plan_tokens: plan_tokens.unwrap_or(0),
        cost_per_delivered_change_cents: (paid_for > 0).then(|| spent_cents / paid_for as i64),
        audits: calibration(&projects, since).await?,
        proposals: proposal_outcomes(&projects, since).await?,
        scorecards: scorecards::for_projects(&owned, since).await?,
        not_measured: NOT_MEASURED.to_vec(),
    })
}

async fn calibration(projects: &[u64], since: Timestamp) -> laravel::Result<Calibration> {
    let mut audited = AgentRun::whole()
        .filter(
            AgentRun::project_id.is_in(projects.to_vec())
                & AgentRun::audit.is_not_null()
                & AgentRun::audited_at.ge(since),
        )
        .get()
        .await?;
    audited.sort_by_key(|run| std::cmp::Reverse((run.audited_at, run.id)));

    let mut bands: Vec<BandOutcome> = ["low", "medium", "high", "unscored"]
        .into_iter()
        .map(|band| BandOutcome {
            band: band.into(),
            ..BandOutcome::default()
        })
        .collect();
    let mut factors: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut not_kept = Vec::new();
    for run in &audited {
        let Some(audit) = run.audit.as_ref().map(|audit| &audit.0) else {
            continue;
        };
        let risk = run.review.as_ref().and_then(|review| review.0.risk.as_ref());
        let band_name = risk.map_or("unscored", |risk| risk.tier.as_str());
        let Some(band) = bands.iter_mut().find(|band| band.band == band_name) else {
            continue;
        };
        band.audited += 1;
        let kept = audit.fate == "kept";
        match audit.fate.as_str() {
            "kept" => band.kept += 1,
            "reverted" => band.reverted += 1,
            _ => band.reworked += 1,
        }
        let named: BTreeSet<&str> = risk
            .map(|risk| risk.factors.iter().map(|factor| factor.name.as_str()).collect())
            .unwrap_or_default();
        for name in named {
            let entry = factors.entry(name.to_string()).or_default();
            entry.0 += 1;
            entry.1 += usize::from(!kept);
        }
        if !kept && not_kept.len() < LISTED {
            not_kept.push(NotKept {
                run_id: run.id,
                ticket: run.ticket.clone(),
                score: risk.map(|risk| risk.score),
                band: band_name.to_string(),
                fate: audit.fate.clone(),
                paths: audit.not_kept(),
                audited_at: run.audited_at,
            });
        }
    }
    if bands[3].audited == 0 {
        bands.pop();
    }

    Ok(Calibration {
        after_days: audits::AFTER_DAYS,
        signal: signal(&bands[0], &bands[2]),
        bands,
        factors: factors
            .into_iter()
            .map(|(factor, (audited, not_kept))| FactorOutcome {
                factor,
                audited,
                not_kept,
            })
            .collect(),
        not_kept,
    })
}

async fn proposal_outcomes(projects: &[u64], since: Timestamp) -> laravel::Result<ProposalOutcomes> {
    let proposed = Improvement::query()
        .filter(Improvement::project_id.is_in(projects.to_vec()) & Improvement::created_at.ge(since))
        .get()
        .await?;
    let run_ids: Vec<u64> = proposed
        .iter()
        .filter_map(|improvement| improvement.agent_run_id)
        .collect();
    let merged: BTreeSet<u64> = AgentRun::query()
        .filter(AgentRun::id.is_in(run_ids))
        .get()
        .await?
        .into_iter()
        .filter(|run| matches!(&run.outcome, Some(outcome) if outcome.0.state == OutcomeState::Merged))
        .map(|run| run.id)
        .collect();
    let kinds = ImprovementKind::ALL
        .into_iter()
        .map(|kind| {
            let made: Vec<&Improvement> = proposed.iter().filter(|improvement| improvement.kind == kind).collect();
            let count =
                |keep: &dyn Fn(&Improvement) -> bool| made.iter().filter(|improvement| keep(improvement)).count();
            let outcomes = |outcome| count(&|improvement| improvement.outcome == Some(outcome));
            KindOutcome {
                kind,
                proposed: made.len(),
                dismissed: count(&|improvement| improvement.state == ImprovementState::Dismissed),
                started: count(&|improvement| improvement.state == ImprovementState::Started),
                merged: count(&|improvement| {
                    improvement.state == ImprovementState::Started
                        && improvement.agent_run_id.is_some_and(|run| merged.contains(&run))
                }),
                came_back: outcomes(ImprovementOutcome::CameBack),
                stayed_away: outcomes(ImprovementOutcome::StayedAway),
            }
        })
        .collect();
    let mut came_back: Vec<Improvement> = proposed
        .into_iter()
        .filter(|improvement| improvement.outcome == Some(ImprovementOutcome::CameBack))
        .collect();
    came_back.sort_by_key(|improvement| std::cmp::Reverse((improvement.followed_up_at, improvement.id)));
    let came_back = came_back
        .into_iter()
        .take(LISTED)
        .map(|improvement| CameBack {
            improvement_id: improvement.id,
            run_id: improvement.agent_run_id,
            kind: improvement.kind,
            provider: improvement.provider,
            reference: improvement.reference,
            title: improvement.title,
            came_back_at: improvement.came_back_at,
            resolve_minutes_before: improvement.resolve_minutes_before,
            resolve_minutes_after: improvement.resolve_minutes_after,
        })
        .collect();
    Ok(ProposalOutcomes {
        after_days: improvements::FOLLOW_UP_DAYS,
        kinds,
        came_back,
    })
}

/// Says so when low-risk changes fare no better than high-risk ones, once there are
/// enough of each to compare.
fn signal(low: &BandOutcome, high: &BandOutcome) -> Option<String> {
    if low.audited < COMPARABLE || high.audited < COMPARABLE || low.not_kept() == 0 {
        return None;
    }
    if low.not_kept() * high.audited < high.not_kept() * low.audited {
        return None;
    }
    let percent = |band: &BandOutcome| (band.not_kept() * 100 + band.audited / 2) / band.audited;
    Some(format!(
        "Low-risk changes were reworked or reverted at least as often as high-risk ones ({}% against {}%), \
         so the score isn't telling them apart. The changes below show which paths to mark sensitive or give \
         a reviewer or a path requirement.",
        percent(low),
        percent(high)
    ))
}

/// How a shadow rule version would have judged the runs it watched.
#[derive(Debug, Serialize)]
pub struct ShadowReport {
    pub checked: usize,
    pub would_block: usize,
    /// The most recent runs it would have stopped, with why.
    pub examples: Vec<(u64, Vec<String>)>,
}

/// `version` on the runs of the projects in `seen`: which files a change touched is for those
/// who see the project.
pub async fn shadow_report(version: &RuleVersion, seen: &[u64]) -> laravel::Result<ShadowReport> {
    let events = RunEvent::query()
        .filter(RunEvent::kind.eq("shadow.checked"))
        .order_by(RunEvent::id.desc())
        .limit(5000)
        .get()
        .await?;
    let mut mine: Vec<(u64, Value)> = events
        .iter()
        .map(|event| (event.agent_run_id, payload(event)))
        .filter(|(_, payload)| payload["rule_version"].as_u64() == Some(version.id))
        .collect();
    let theirs: BTreeSet<u64> = AgentRun::query()
        .filter(
            AgentRun::id.is_in(mine.iter().map(|(run, _)| *run).collect::<Vec<_>>())
                & AgentRun::project_id.is_in(seen.to_vec()),
        )
        .pluck(AgentRun::id)
        .await?
        .into_iter()
        .collect();
    mine.retain(|(run, _)| theirs.contains(run));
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
