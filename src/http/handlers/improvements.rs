use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::agents::Agent;
use crate::actions::rules;
use crate::models::{Improvement, ImprovementPolicy, ImprovementState, Membership, Project, User};

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let organizations: Vec<u64> = Membership::of(&user).await?.iter().map(|m| m.organization_id).collect();
    let projects = Project::query()
        .filter(Project::organization_id.is_in(organizations))
        .order_by(Project::name.asc())
        .get()
        .await?;
    let improvements: Vec<_> = Improvement::query()
        .filter(Improvement::project_id.is_in(projects.iter().map(|p| p.id).collect::<Vec<_>>()))
        .latest(Improvement::created_at)
        .limit(200)
        .get()
        .await?
        .into_iter()
        .map(|improvement| {
            let project = projects.iter().find(|p| p.id == improvement.project_id);
            json!({
                "id": improvement.id,
                "project": project.map(|p| p.name.clone()),
                "kind": improvement.kind,
                "provider": improvement.provider,
                "reference": improvement.reference,
                "title": improvement.title,
                "state": improvement.state,
                "hidden": improvement.hidden.len(),
                "agent_run_id": improvement.agent_run_id,
                "created_at": improvement.created_at,
            })
        })
        .collect();
    Ok(inertia::render("Improvements/Index", props! { improvements }))
}

pub async fn show(Authenticated(user): Authenticated<User>, improvement: Improvement) -> laravel::Result<Page> {
    user.authorize(ImprovementPolicy::view, &improvement).await?;
    let project = Project::find_or_fail(improvement.project_id).await?;
    let rules = rules::combine(&rules::in_force(&project).await?)?;
    let paths: Vec<_> = rules
        .improvement_paths(improvement.kind)
        .iter()
        .map(|(level, paths)| json!({ "level": level, "paths": paths }))
        .collect();
    let agents: Vec<&str> = Agent::NAMES
        .into_iter()
        .filter(|agent| rules.allows_agent(agent))
        .collect();
    let can_start = improvement.state == ImprovementState::Proposed
        && !paths.is_empty()
        && user.can(ImprovementPolicy::decide, &improvement).await?;
    let decided_by = match improvement.decided_by_id {
        Some(id) => User::find(id).await?.map(|user| user.name),
        None => None,
    };
    Ok(inertia::render(
        "Improvements/Show",
        props! {
            improvement,
            project => json!({ "id": project.id, "name": project.name }),
            paths,
            agents,
            canStart => can_start,
            decidedBy => decided_by,
        },
    ))
}
