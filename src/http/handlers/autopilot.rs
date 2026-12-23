use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::agents::Agent;
use crate::actions::project_choice::Choice;
use crate::actions::rules::{self, Rules};
use crate::actions::{progress, waiting};
use crate::integrations::marked;
use crate::models::{
    AgentRun, CodeHost, Integration, MarkedTicket, Membership, Project, ProjectPolicy, Provider, RuleLevel, RuleSet,
    RuleSetPolicy, TicketWatch, User,
};

/// What Tollgate starts by itself in each project, and what it started last.
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let organizations: Vec<u64> = Membership::of(&user).await?.iter().map(|m| m.organization_id).collect();
    let owned = Project::kept()
        .filter(Project::organization_id.is_in(organizations.clone()))
        .order_by(Project::name.asc())
        .get()
        .await?;
    let owned = choice.among(owned);
    let ids: Vec<u64> = owned.iter().map(|project| project.id).collect();
    let trackers = trackers(&organizations).await?;
    let changeable = changeable_rules(&user, &organizations).await?;

    let mut projects = Vec::new();
    for project in &owned {
        let connected = trackers.get(&project.organization_id).map_or(&[][..], Vec::as_slice);
        let rule_set = changeable.get(&project.organization_id);
        projects.push(describe(&user, project, connected, rule_set).await?);
    }

    let runs = AgentRun::whole()
        .filter(AgentRun::project_id.is_in(ids) & AgentRun::by_itself.is_not_null())
        .latest(AgentRun::id)
        .limit(20)
        .get()
        .await?;
    let hosts: BTreeMap<u64, CodeHost> = owned.iter().map(|project| (project.id, project.code_host)).collect();
    let steps = progress::of_each(&runs, &hosts).await?;
    let started: Vec<Value> = runs
        .iter()
        .map(|run| {
            json!({
                "id": run.id,
                "title": waiting::title(run),
                "project": owned.iter().find(|project| project.id == run.project_id).map(|project| &project.name),
                "project_id": run.project_id,
                "by_itself": run.by_itself,
                "attempt": run.attempt,
                "status": run.status,
                "agent": run.agent,
                "at": run.created_at,
            })
        })
        .collect();

    Ok(inertia::render("Autopilot/Index", props! { projects, started, steps }))
}

/// The trackers each organization connected whose tickets can be listed.
async fn trackers(organizations: &[u64]) -> laravel::Result<BTreeMap<u64, Vec<Provider>>> {
    let mut trackers: BTreeMap<u64, Vec<Provider>> = BTreeMap::new();
    let connected = Integration::query()
        .filter(Integration::organization_id.is_in(organizations.to_vec()))
        .order_by(Integration::id.asc())
        .get()
        .await?;
    for integration in connected {
        if marked::lists(integration.provider) {
            // A code host may be connected several times, once for each account.
            let listed = trackers.entry(integration.organization_id).or_default();
            if !listed.contains(&integration.provider) {
                listed.push(integration.provider);
            }
        }
    }
    Ok(trackers)
}

/// Each organization's own rules, where `user` may propose a change to them.
async fn changeable_rules(user: &User, organizations: &[u64]) -> laravel::Result<BTreeMap<u64, u64>> {
    let sets = RuleSet::query()
        .filter(RuleSet::organization_id.is_in(organizations.to_vec()) & RuleSet::level.eq(RuleLevel::Org))
        .order_by(RuleSet::id.desc())
        .get()
        .await?;
    let mut changeable = BTreeMap::new();
    for set in sets {
        if user.can(RuleSetPolicy::propose, &set).await? {
            changeable.insert(set.organization_id, set.id);
        }
    }
    Ok(changeable)
}

async fn describe(
    user: &User,
    project: &Project,
    trackers: &[Provider],
    rule_set: Option<&u64>,
) -> laravel::Result<Value> {
    let read = match rules::in_force(project).await {
        Ok(levels) => rules::combine(&levels),
        Err(error) => Err(error),
    };
    let (rules, rules_problem) = match read {
        Ok(rules) => (Some(rules), None),
        Err(error) => (None, Some(error.to_string())),
    };
    let watch = TicketWatch::query()
        .filter(TicketWatch::project_id.eq(project.id))
        .with(TicketWatch::started_by)
        .first()
        .await?;
    let tickets = MarkedTicket::query()
        .filter(MarkedTicket::project_id.eq(project.id))
        .latest(MarkedTicket::id)
        .limit(50)
        .with(MarkedTicket::agent_run)
        .get()
        .await?;
    let tickets: Vec<Value> = tickets
        .iter()
        .map(|ticket| {
            json!({
                "id": ticket.id,
                "provider": ticket.provider,
                "reference": ticket.reference,
                "url": ticket.url,
                "title": ticket.title,
                "state": ticket.state,
                "reason": ticket.reason,
                "run": ticket.agent_run.as_ref().map(|run| json!({
                    "id": run.id,
                    "status": run.status,
                    "by_itself": run.by_itself.is_some(),
                })),
                "at": ticket.updated_at,
            })
        })
        .collect();
    let marked = rules.as_ref().and_then(|rules| rules.automatic.marked());
    Ok(json!({
        "id": project.id,
        "name": project.name,
        "can_start": user.can(ProjectPolicy::start_run, project).await?,
        "retries": rules.as_ref().is_some_and(|rules| rules.automatic.retries_checks()),
        "follows": rules.as_ref().is_some_and(|rules| rules.automatic.follows_requests()),
        "on_host": project.code_host.provider(),
        "attempts": rules.as_ref().map(|rules| rules.review.attempts()),
        "marked": marked.map(|marked| json!({ "labels": marked.labels(), "at_once": marked.at_once() })),
        "rules_problem": rules_problem,
        "rule_set": rule_set,
        "agents": rules.as_ref().map(|rules| startable_agents(project, rules)).unwrap_or_default(),
        "trackers": trackers
            .iter()
            .map(|provider| json!({ "provider": provider, "place": usual_place(project, *provider) }))
            .collect::<Vec<_>>(),
        "watch": watch.as_ref().map(|watch| json!({
            "id": watch.id,
            "provider": watch.provider,
            "place": watch.place,
            "agent": watch.agent,
            "by": watch.started_by.name,
            "checked_at": watch.checked_at,
            "problem": watch.problem,
        })),
        "tickets": tickets,
    }))
}

/// The agents a run nobody typed can use in `project`: the ones its rules allow, without the
/// project's own command where it has none. A run for the one on a person's own computer is
/// prepared by itself, and waits for them to open it.
pub(crate) fn startable_agents(project: &Project, rules: &Rules) -> Vec<&'static str> {
    let command = !project.agent_command.is_empty();
    let mut agents: Vec<&str> = Agent::NAMES
        .into_iter()
        .filter(|agent| rules.allows_agent(agent) && (*agent != Agent::OWN_COMPUTER || rules.own_computer))
        .filter(|agent| command || !matches!(Agent::named(agent), Some(Agent::Command | Agent::Acp)))
        .collect();
    if !command {
        // Most likely someone working alone, on their own plan.
        agents.sort_by_key(|agent| *agent != Agent::OWN_COMPUTER);
    }
    agents
}

/// Where the project's tickets most likely are: its own repository, on its code host.
fn usual_place(project: &Project, provider: Provider) -> Option<&str> {
    (project.code_host.provider() == Some(provider)).then_some(project.repo.as_str())
}
