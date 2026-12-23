//! How each agent has done on each model route, overall and in each project, from the
//! build runs started in a window: what became of each run, how often a person approved
//! a first attempt, what audits found of what it delivered, what a kept change cost and
//! how long delivery took. Where the rules name a challenger, each challenger is set
//! beside the usual route, over the same projects and window. Scorecards only report: no
//! route and no rule reads them.

use std::collections::{BTreeMap, BTreeSet};

use laravel::time::{Dates, Timestamp};
use serde::Serialize;

use crate::actions::metrics::Spread;
use crate::actions::plans;
use crate::models::{AgentRun, Project, RunEvent, RunMode, RunStatus};

#[derive(Debug, Serialize)]
pub struct Scorecards {
    /// Every project's runs together.
    pub overall: Vec<Scorecard>,
    /// Each project with build runs in the window, by name.
    pub projects: Vec<ProjectScorecards>,
    /// Each challenger the window's build runs drew for, beside the usual route.
    pub challengers: Vec<Comparison>,
}

/// A challenger beside the usual route: the build runs in the window that drew for it,
/// all in projects whose rules named it, on each side. Each run counts on the side it
/// ran.
#[derive(Debug, Serialize)]
pub struct Comparison {
    pub agent: Option<String>,
    pub route: Option<String>,
    /// The share of build runs the latest draw gave it, in percent.
    pub share: u8,
    /// The projects whose runs drew for it, by name.
    pub projects: Vec<String>,
    /// Runs that drew the challenger and ran it.
    pub challenger: Outcomes,
    /// Runs that drew the usual route, and runs that drew the challenger but weren't
    /// allowed it.
    pub usual: Outcomes,
    /// Runs drawn for the challenger that took the usual route instead.
    pub refused: usize,
}

#[derive(Debug, Serialize)]
pub struct ProjectScorecards {
    pub project_id: u64,
    pub name: String,
    pub scorecards: Vec<Scorecard>,
}

/// One agent on one model route. Each run counts once, under the agent and route it ran
/// with, whichever attempt it was. The most runs come first.
#[derive(Debug, Serialize)]
pub struct Scorecard {
    pub agent: String,
    /// None for runs that reached no model, such as a project's own command.
    pub route: Option<String>,
    #[serde(flatten)]
    pub outcomes: Outcomes,
}

/// What became of a set of build runs.
#[derive(Debug, Serialize)]
pub struct Outcomes {
    pub runs: usize,
    pub delivered: usize,
    /// Sent back to the agent with notes; the next attempt is another run.
    pub sent_back: usize,
    pub declined: usize,
    /// Stopped by the scope check, a failed check or step, or an integrity block.
    pub stopped: usize,
    /// Queued, running, waiting for approval or for delivery.
    pub going: usize,
    /// First attempts a person approved, declined or sent back.
    pub first_attempts_decided: usize,
    pub first_attempts_approved: usize,
    /// What audits found of delivered changes so far, two weeks after each merge.
    pub kept: usize,
    pub reworked: usize,
    pub reverted: usize,
    /// What the agent spent on every run, failed and sent-back attempts included.
    pub spent_cents: i64,
    /// Runs their requester's own plan paid for, and the tokens they used of it.
    pub own_plan: usize,
    /// Those of them on the requester's own computer, whose tokens nobody counted.
    pub unmeasured: usize,
    pub plan_tokens: i64,
    /// `None` when a plan paid for any of the runs: their cost isn't known, so an
    /// average would make them look free.
    pub cost_per_kept_change_cents: Option<i64>,
    /// `None` unless plans paid for every run.
    pub tokens_per_kept_change: Option<i64>,
    /// From the start of a delivered change's first attempt to its delivery.
    pub time_to_delivery: Spread,
}

/// A scorecard while its runs are counted.
#[derive(Default)]
struct Tally {
    runs: usize,
    delivered: usize,
    sent_back: usize,
    declined: usize,
    stopped: usize,
    going: usize,
    first_attempts_decided: usize,
    first_attempts_approved: usize,
    kept: usize,
    reworked: usize,
    reverted: usize,
    spent_cents: i64,
    own_plan: usize,
    unmeasured: usize,
    plan_tokens: i64,
    to_delivery: Vec<i64>,
}

/// What a run adds beside its own record.
#[derive(Clone, Copy)]
struct Added {
    to_delivery: Option<i64>,
    plan_tokens: i64,
    /// What the other agents of its team spent.
    team_cents: i64,
}

type Key = (String, Option<String>);

impl Tally {
    fn add(&mut self, run: &AgentRun, added: Added) {
        self.runs += 1;
        self.spent_cents += run.budget_spent_cents + added.team_cents;
        self.own_plan += usize::from(run.on_own_plan());
        self.unmeasured += usize::from(run.on_own_computer());
        self.plan_tokens += added.plan_tokens;
        match run.status {
            RunStatus::Delivered => self.delivered += 1,
            RunStatus::SentBack => self.sent_back += 1,
            RunStatus::Declined => self.declined += 1,
            RunStatus::Rejected
            | RunStatus::Failed
            | RunStatus::Blocked
            | RunStatus::Completed
            | RunStatus::Stopped => self.stopped += 1,
            RunStatus::Queued
            | RunStatus::Running
            | RunStatus::AwaitingPlan
            | RunStatus::AwaitingApproval
            | RunStatus::Approved => self.going += 1,
        }
        // Integrity blocks happen at delivery, so a blocked run had been approved.
        let approved = matches!(
            run.status,
            RunStatus::Approved | RunStatus::Delivered | RunStatus::Blocked
        );
        if run.attempt <= 1 && (approved || matches!(run.status, RunStatus::Declined | RunStatus::SentBack)) {
            self.first_attempts_decided += 1;
            self.first_attempts_approved += usize::from(approved);
        }
        match run.audit.as_ref().map(|audit| audit.0.fate.as_str()) {
            Some("kept") => self.kept += 1,
            Some("reverted") => self.reverted += 1,
            Some(_) => self.reworked += 1,
            None => {}
        }
        self.to_delivery.extend(added.to_delivery);
    }

    fn scorecard(self, (agent, route): Key) -> Scorecard {
        Scorecard {
            agent,
            route,
            outcomes: self.outcomes(),
        }
    }

    fn outcomes(self) -> Outcomes {
        let per_kept = |total: i64| (self.kept > 0).then(|| total / self.kept as i64);
        Outcomes {
            runs: self.runs,
            delivered: self.delivered,
            sent_back: self.sent_back,
            declined: self.declined,
            stopped: self.stopped,
            going: self.going,
            first_attempts_decided: self.first_attempts_decided,
            first_attempts_approved: self.first_attempts_approved,
            kept: self.kept,
            reworked: self.reworked,
            reverted: self.reverted,
            spent_cents: self.spent_cents,
            own_plan: self.own_plan,
            unmeasured: self.unmeasured,
            plan_tokens: self.plan_tokens,
            cost_per_kept_change_cents: per_kept(self.spent_cents).filter(|_| self.own_plan == 0),
            tokens_per_kept_change: per_kept(self.plan_tokens)
                .filter(|_| self.own_plan == self.runs && self.unmeasured == 0),
            time_to_delivery: Spread::of(self.to_delivery),
        }
    }
}

fn ranked(tallies: BTreeMap<Key, Tally>) -> Vec<Scorecard> {
    let mut scorecards: Vec<Scorecard> = tallies.into_iter().map(|(key, tally)| tally.scorecard(key)).collect();
    // The map is ordered by agent and route already, and the sort is stable.
    scorecards.sort_by_key(|scorecard| std::cmp::Reverse(scorecard.outcomes.runs));
    scorecards
}

/// One challenger's runs while they are counted.
#[derive(Default)]
struct Challenged {
    challenger: Tally,
    usual: Tally,
    refused: usize,
    /// The latest draw's time and share.
    latest: Option<(Timestamp, u8)>,
    projects: BTreeSet<u64>,
}

pub async fn for_projects(projects: &[Project], since: Timestamp) -> laravel::Result<Scorecards> {
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let runs = AgentRun::query()
        .filter(AgentRun::project_id.is_in(ids) & AgentRun::mode.eq(RunMode::Build) & AgentRun::created_at.ge(since))
        .get()
        .await?;
    let (runs, parts): (Vec<AgentRun>, Vec<AgentRun>) = runs.into_iter().partition(|run| !run.is_part());
    let delivered: Vec<u64> = runs
        .iter()
        .filter(|run| run.status == RunStatus::Delivered)
        .map(|run| run.id)
        .collect();
    let mut delivered_at: BTreeMap<u64, Timestamp> = BTreeMap::new();
    for event in RunEvent::query()
        .filter(RunEvent::agent_run_id.is_in(delivered) & RunEvent::kind.eq("delivered"))
        .get()
        .await?
    {
        if let Some(at) = event.created_at {
            let first = delivered_at.entry(event.agent_run_id).or_insert(at);
            *first = (*first).min(at);
        }
    }

    let on_plans: Vec<u64> = runs
        .iter()
        .chain(&parts)
        .filter(|run| run.plan_token_limit.is_some())
        .map(|run| run.id)
        .collect();
    let plan_tokens = plans::used_by_runs(&on_plans).await?;

    let known: BTreeMap<u64, &AgentRun> = runs.iter().map(|run| (run.id, run)).collect();
    let mut overall: BTreeMap<Key, Tally> = BTreeMap::new();
    let mut by_project: BTreeMap<u64, BTreeMap<Key, Tally>> = BTreeMap::new();
    let mut challengers: BTreeMap<(Option<String>, Option<String>), Challenged> = BTreeMap::new();
    for run in &runs {
        let to_delivery = match delivered_at.get(&run.id) {
            Some(at) => Some(first_started(run, &known).await?.diff_in_seconds(at)),
            None => None,
        };
        let team = || parts.iter().filter(|part| part.team_run_id == Some(run.id));
        let tokens = |run: &AgentRun| plan_tokens.get(&run.id).copied().unwrap_or(0);
        let added = Added {
            to_delivery,
            plan_tokens: tokens(run) + team().map(tokens).sum::<i64>(),
            team_cents: team().map(|part| part.budget_spent_cents).sum(),
        };
        if let Some(draw) = &run.challenger {
            let draw = &draw.0;
            let challenged = challengers.entry((draw.agent.clone(), draw.route.clone())).or_default();
            if draw.ran() {
                challenged.challenger.add(run, added);
            } else {
                challenged.usual.add(run, added);
            }
            challenged.refused += usize::from(draw.drawn && draw.refused.is_some());
            if challenged.latest.is_none_or(|(at, _)| at < run.created_at) {
                challenged.latest = Some((run.created_at, draw.share));
            }
            challenged.projects.insert(run.project_id);
        }
        let key: Key = (run.agent.clone(), run.route.clone());
        overall.entry(key.clone()).or_default().add(run, added);
        by_project
            .entry(run.project_id)
            .or_default()
            .entry(key)
            .or_default()
            .add(run, added);
    }

    let mut named: Vec<&Project> = projects
        .iter()
        .filter(|project| by_project.contains_key(&project.id))
        .collect();
    named.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    let names: BTreeMap<u64, &str> = projects
        .iter()
        .map(|project| (project.id, project.name.as_str()))
        .collect();
    let challengers = challengers
        .into_iter()
        .map(|((agent, route), challenged)| {
            let mut projects: Vec<String> = challenged
                .projects
                .iter()
                .filter_map(|id| names.get(id).map(|name| name.to_string()))
                .collect();
            projects.sort();
            projects.dedup();
            Comparison {
                agent,
                route,
                share: challenged.latest.map_or(0, |(_, share)| share),
                projects,
                challenger: challenged.challenger.outcomes(),
                usual: challenged.usual.outcomes(),
                refused: challenged.refused,
            }
        })
        .collect();
    Ok(Scorecards {
        challengers,
        overall: ranked(overall),
        projects: named
            .into_iter()
            .map(|project| ProjectScorecards {
                project_id: project.id,
                name: project.name.clone(),
                scorecards: ranked(by_project.remove(&project.id).unwrap_or_default()),
            })
            .collect(),
    })
}

/// When the change a run belongs to started: its first attempt's start, following each
/// attempt back to the one it answered, even from before the window.
async fn first_started(run: &AgentRun, known: &BTreeMap<u64, &AgentRun>) -> laravel::Result<Timestamp> {
    let (mut previous, mut started) = (run.previous_run_id, run.created_at);
    for _ in 1..run.attempt {
        let Some(id) = previous else { break };
        let (before, at) = match known.get(&id) {
            Some(earlier) => (earlier.previous_run_id, earlier.created_at),
            None => match AgentRun::find(id).await? {
                Some(earlier) => (earlier.previous_run_id, earlier.created_at),
                None => break,
            },
        };
        (previous, started) = (before, at);
    }
    Ok(started)
}
