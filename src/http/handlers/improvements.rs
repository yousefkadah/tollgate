use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::project_choice::Choice;
use crate::actions::{improvements, proposal_rules, rules};
use crate::http::handlers::autopilot::startable_agents;
use crate::integrations::OutcomeState;
use crate::models::{
    AgentRun, Improvement, ImprovementPolicy, ImprovementState, Membership, Project, RuleSetPolicy, User,
};

pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let projects = choice.among(Project::kept_of(&user).await?);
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
    // Whether any of these projects' own pages opens for them, where someone says what it hears
    // from.
    let memberships = Membership::of(&user).await?;
    let may_choose = projects.iter().any(|project| {
        memberships
            .iter()
            .any(|member| member.organization_id == project.organization_id && member.role.proposes_rules())
    });
    Ok(inertia::render(
        "Improvements/Index",
        props! { improvements, mayChoose => may_choose },
    ))
}

pub async fn show(Authenticated(user): Authenticated<User>, improvement: Improvement) -> laravel::Result<Page> {
    user.authorize(ImprovementPolicy::view, &improvement).await?;
    let project = Project::find_or_fail(improvement.project_id).await?;
    let levels = rules::in_force(&project).await?;
    let rules = rules::combine(&levels)?;
    let paths: Vec<_> = rules
        .improvement_paths(improvement.kind)
        .iter()
        .map(|(level, paths)| json!({ "level": level, "paths": paths }))
        .collect();
    let agents = startable_agents(&project, &rules);
    let undecided = improvement.state == ImprovementState::Proposed;
    let mut blocked = match undecided && !paths.is_empty() {
        true => proposal_rules::in_the_way(&levels, improvement.kind)?,
        false => None,
    };
    let can_dismiss = undecided && user.can(ImprovementPolicy::decide, &improvement).await?;
    let can_start = can_dismiss && !paths.is_empty() && blocked.is_none();
    // Only whoever may change the rules is led to them.
    if let Some(blocked) = &mut blocked
        && let Some((set, _)) = levels.iter().find(|(set, _)| Some(set.id) == blocked.rule_set)
        && !user.can(RuleSetPolicy::propose, set).await?
    {
        blocked.rule_set = None;
    }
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
            blocked,
            agents,
            canStart => can_start,
            canDismiss => can_dismiss,
            decidedBy => decided_by,
            mergedAt => merged_at,
            followUpDays => improvements::FOLLOW_UP_DAYS,
        },
    ))
}
