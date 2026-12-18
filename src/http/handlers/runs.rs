use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::runs as stages;
use crate::models::{
    AgentRun, AgentRunPolicy, Approval, Membership, Project, RuleSet, RuleVersion, RunEvent, RunStatus, User,
};

#[laravel::auth::page(home)]
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let organizations: Vec<u64> = Membership::of(&user).await?.iter().map(|m| m.organization_id).collect();
    let projects = Project::query()
        .filter(Project::organization_id.is_in(organizations))
        .order_by(Project::name.asc())
        .get()
        .await?;
    let runs = AgentRun::query()
        .filter(AgentRun::project_id.is_in(projects.iter().map(|p| p.id).collect::<Vec<_>>()))
        .latest(AgentRun::created_at)
        .limit(100)
        .get()
        .await?;

    Ok(inertia::render("Runs/Index", props! { runs, projects }))
}

pub async fn show(user: Authenticated<User>, agent_run: AgentRun) -> laravel::Result<Page> {
    user.authorize(AgentRunPolicy::view, &agent_run).await?;

    let project = Project::find_or_fail(agent_run.project_id).await?;
    let requester = User::find_or_fail(agent_run.requested_by_id).await?;
    let events = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(agent_run.id))
        .order_by(RunEvent::seq.asc())
        .get()
        .await?;
    let approvals = Approval::query()
        .filter(Approval::agent_run_id.eq(agent_run.id))
        .with(Approval::approver)
        .get()
        .await?;

    let mut rules = Vec::new();
    for id in agent_run.rule_version_ids.iter() {
        let version = RuleVersion::find_or_fail(*id).await?;
        let set = RuleSet::find_or_fail(version.rule_set_id).await?;
        rules.push(json!({ "id": version.id, "number": version.number, "set": set.name, "level": set.level, "fingerprint": version.fingerprint }));
    }

    let awaiting = agent_run.status == RunStatus::AwaitingApproval;
    let code = if awaiting {
        Some(stages::confirmation_code(&agent_run).await?)
    } else {
        None
    };
    let can_approve = awaiting
        && user.can(AgentRunPolicy::approve, &agent_run).await?
        && stages::may_approve(&agent_run, &user).await?;
    let patch = agent_run.patch_text();

    Ok(inertia::render(
        "Runs/Show",
        props! {
            run => &agent_run,
            project,
            requester => json!({ "id": requester.id, "name": requester.name }),
            events,
            approvals,
            rules,
            patch,
            code,
            canApprove => can_approve,
        },
    ))
}
