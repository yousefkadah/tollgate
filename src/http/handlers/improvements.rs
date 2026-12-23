use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::project_choice::Choice;
use crate::actions::{improvements, rules};
use crate::http::handlers::autopilot::startable_agents;
use crate::integrations::OutcomeState;
use crate::models::{AgentRun, Improvement, ImprovementPolicy, ImprovementState, Membership, Project, User};

pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let organizations: Vec<u64> = Membership::of(&user).await?.iter().map(|m| m.organization_id).collect();
    let projects = Project::kept()
        .filter(Project::organization_id.is_in(organizations))
        .order_by(Project::name.asc())
        .get()
        .await?;
    let projects = choice.among(projects);
    let improvements: Vec<_> = Improvement::query()
        .filter(Improvement::project_id.is_in(projects.iter().map(|p| p.id).collect::<Vec<_>>()))
        .latest(Improvement::created_at)
        .limit(200)
        .get()
        .await?;
    let runs = AgentRun::query()
        .filter(AgentRun::id.is_in(improvements.iter().filter_map(|i| i.agent_run_id).collect::<Vec<_>>()))
        .get()
        .await?;
    let improvements: Vec<_> = improvements
        .into_iter()
        .map(|improvement| {
            let project = projects.iter().find(|p| p.id == improvement.project_id);
            let run = runs.iter().find(|run| Some(run.id) == improvement.agent_run_id);
            let merged = run
                .and_then(|run| run.outcome.as_ref())
                .is_some_and(|outcome| outcome.0.state == OutcomeState::Merged);
            json!({
                "id": improvement.id,
                "project": project.map(|p| p.name.clone()),
                "project_id": improvement.project_id,
                "kind": improvement.kind,
                "provider": improvement.provider,
                "reference": improvement.reference,
                "title": improvement.title,
                "state": improvement.state,
                "hidden": improvement.hidden.len(),
                "agent_run_id": improvement.agent_run_id,
                "run_status": run.map(|run| run.status),
                "merged": merged,
                "outcome": improvement.outcome,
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
    let agents = startable_agents(&project, &rules);
    let can_start = improvement.state == ImprovementState::Proposed
        && !paths.is_empty()
        && user.can(ImprovementPolicy::decide, &improvement).await?;
    let decided_by = match improvement.decided_by_id {
        Some(id) => User::find(id).await?.map(|user| user.name),
        None => None,
    };
    let merged_at = match improvement.agent_run_id {
        Some(id) => AgentRun::find(id)
            .await?
            .and_then(|run| run.outcome)
            .and_then(|outcome| (outcome.0.state == OutcomeState::Merged).then_some(outcome.0.at)),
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
            mergedAt => merged_at,
            followUpDays => improvements::FOLLOW_UP_DAYS,
        },
    ))
}
