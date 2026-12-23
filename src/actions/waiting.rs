//! What waits for a person, for their dashboard. It decides nothing: every entry is there
//! because the check behind its own page would let them act on it now.

use std::collections::BTreeMap;

use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::{own_computer, runs};
use crate::models::{
    AgentRun, AgentRunPolicy, Improvement, ImprovementPolicy, ImprovementState, MarkedTicket, MarkedTicketState,
    Project, ProjectPolicy, RuleLevel, RuleSet, RuleStatus, RuleVersion, RuleVersionPolicy, RunStatus, User,
};

/// How many changes and proposals are looked at, newest first. What a person has to do
/// is a short list, and each entry costs a check.
const LOOKED_AT: u64 = 50;

#[derive(Debug, Serialize)]
pub struct Waiting {
    /// What this person can act on now, the most pressing kind first.
    pub for_you: Vec<Item>,
    /// How many changes wait for someone else's approval.
    pub for_others: usize,
}

#[derive(Debug, Serialize)]
pub struct Item {
    pub kind: Kind,
    /// The run, rule version or proposal.
    pub id: u64,
    pub title: String,
    /// The project it is about, or the rules' organization.
    pub place: String,
    /// The project whose work it names, if it names any.
    pub project: Option<u64>,
    /// How risky the change is, once that was scored.
    pub tier: Option<String>,
    pub since: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A change to read, and approve, decline or send back.
    Change,
    /// A team's plan to read and start.
    Plan,
    /// A run that starts once they open Claude Code on their computer.
    OwnComputer,
    /// A rule version another admin proposed.
    Rules,
    /// An improvement to start or dismiss.
    Proposal,
    /// A marked ticket that waits for a person to read it before it starts.
    Ticket,
}

/// What waits for `user` in `projects`, and in the organizations named in `organizations`.
pub async fn of(user: &User, projects: &[Project], organizations: &BTreeMap<u64, String>) -> laravel::Result<Waiting> {
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let place = |id: u64| {
        projects
            .iter()
            .find(|project| project.id == id)
            .map(|project| project.name.clone())
            .unwrap_or_default()
    };
    let of_run = |kind: Kind, run: AgentRun| Item {
        kind,
        id: run.id,
        title: title(&run),
        place: place(run.project_id),
        project: Some(run.project_id),
        tier: run
            .review
            .as_ref()
            .and_then(|review| review.risk.as_ref())
            .map(|risk| risk.tier.clone()),
        since: run.updated_at,
    };

    let mut for_you = Vec::new();
    let mut for_others = 0;
    let changes = AgentRun::query()
        .filter(AgentRun::project_id.is_in(ids.clone()) & AgentRun::status.eq(RunStatus::AwaitingApproval))
        .latest(AgentRun::id)
        .limit(LOOKED_AT)
        .get()
        .await?;
    for run in changes {
        // A run whose rules no longer read can't be approved by anyone. Its own page says
        // why, so the first page still opens.
        if user.can(AgentRunPolicy::approve, &run).await? && runs::may_approve(&run, user).await.unwrap_or(false) {
            for_you.push(of_run(Kind::Change, run));
        } else {
            for_others += 1;
        }
    }

    let plans = AgentRun::query()
        .filter(
            AgentRun::project_id.is_in(ids.clone())
                & AgentRun::requested_by_id.eq(user.id)
                & AgentRun::status.eq(RunStatus::AwaitingPlan),
        )
        .latest(AgentRun::id)
        .limit(LOOKED_AT)
        .get()
        .await?;
    for run in plans {
        if user.can(AgentRunPolicy::plan, &run).await? {
            for_you.push(of_run(Kind::Plan, run));
        }
    }

    for run in own_computer::waiting_for(user).await? {
        if ids.contains(&run.project_id) {
            for_you.push(of_run(Kind::OwnComputer, run));
        }
    }

    let sets = RuleSet::query()
        .filter(RuleSet::organization_id.is_in(organizations.keys().copied().collect::<Vec<_>>()))
        .get()
        .await?;
    let versions = RuleVersion::query()
        .filter(
            RuleVersion::rule_set_id.is_in(sets.iter().map(|set| set.id).collect::<Vec<_>>())
                & RuleVersion::status.eq(RuleStatus::Pending),
        )
        .latest(RuleVersion::id)
        .get()
        .await?;
    for version in versions {
        if !user.can(RuleVersionPolicy::approve, &version).await? {
            continue;
        }
        let Some(set) = sets.iter().find(|set| set.id == version.rule_set_id) else {
            continue;
        };
        for_you.push(Item {
            kind: Kind::Rules,
            id: version.id,
            title: format!("{}, version {}", set.name, version.number),
            place: match (set.level, set.project_id) {
                (RuleLevel::Repo, Some(project)) => place(project),
                _ => organizations.get(&set.organization_id).cloned().unwrap_or_default(),
            },
            project: None,
            tier: None,
            since: version.created_at,
        });
    }

    let proposals = Improvement::query()
        .filter(Improvement::project_id.is_in(ids.clone()) & Improvement::state.eq(ImprovementState::Proposed))
        .latest(Improvement::id)
        .limit(LOOKED_AT)
        .get()
        .await?;
    for improvement in proposals {
        if user.can(ImprovementPolicy::decide, &improvement).await? {
            for_you.push(Item {
                kind: Kind::Proposal,
                id: improvement.id,
                place: place(improvement.project_id),
                project: Some(improvement.project_id),
                title: improvement.title,
                tier: None,
                since: improvement.created_at,
            });
        }
    }
    let held = MarkedTicket::query()
        .filter(MarkedTicket::project_id.is_in(ids.clone()) & MarkedTicket::state.eq(MarkedTicketState::Held))
        .latest(MarkedTicket::id)
        .limit(LOOKED_AT)
        .get()
        .await?;
    for ticket in held {
        let Some(project) = projects.iter().find(|project| project.id == ticket.project_id) else {
            continue;
        };
        if user.can(ProjectPolicy::start_run, project).await? {
            for_you.push(Item {
                kind: Kind::Ticket,
                id: ticket.id,
                place: project.name.clone(),
                project: Some(project.id),
                title: ticket.title,
                tier: None,
                since: ticket.updated_at,
            });
        }
    }
    Ok(Waiting { for_you, for_others })
}

/// What a run is called in a list: its ticket's title, or the first line of its task.
pub fn title(run: &AgentRun) -> String {
    match &run.ticket_source {
        Some(source) => source.title.clone(),
        None => run.ticket.lines().next().unwrap_or_default().to_string(),
    }
}
