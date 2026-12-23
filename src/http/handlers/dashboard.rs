use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use tollgate_core::own_computer::{PlanUse, Window};

use crate::actions::budgets::current_month;
use crate::actions::{live_map, own_computer, plans, progress, waiting};
use crate::http::handlers::runs;
use crate::models::{AgentRun, Budget, CodeHost, Membership, ModelRoutePolicy, Organization, Project, RunStatus, User};

/// The days the history covers, today included, and one more: the browser's today may
/// start up to a day before ours.
const HISTORY_DAYS: i64 = 15;

/// Where people land: what waits for them, what is under way, and what became of the rest.
#[laravel::auth::page(home)]
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let mut organizations = Vec::new();
    let mut can_start = false;
    for membership in Membership::of(&user).await? {
        can_start = can_start || membership.role.starts_runs();
        organizations.push(Organization::find_or_fail(membership.organization_id).await?);
    }
    let names: BTreeMap<u64, String> = organizations.iter().map(|o| (o.id, o.name.clone())).collect();
    let projects = Project::query()
        .filter(Project::organization_id.is_in(names.keys().copied().collect::<Vec<_>>()))
        .get()
        .await?;
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    // A removed project's changes still count, but it is no longer on the map.
    let kept: Vec<Project> = projects
        .iter()
        .filter(|project| project.removed_at.is_none())
        .cloned()
        .collect();
    let since = (laravel::now() - HISTORY_DAYS.days()).timestamp();

    Ok(inertia::render(
        "Dashboard",
        props! {
            waiting => waiting::of(&user, &projects, &names).await?,
            counts => progress::counts(&ids).await?,
            map => live_map::of(&organizations, &kept).await?,
            running => running(&projects, &ids).await?,
            delivered => delivered(&projects, &ids).await?,
            history => progress::history(&ids, since).await?,
            usage => usage(&user, &organizations).await?,
            addProject => runs::where_to_add(&user).await?,
            canStart => can_start && !kept.is_empty(),
        },
    ))
}

/// The runs under way, newest first, with how far each has got.
async fn running(projects: &[Project], ids: &[u64]) -> laravel::Result<Vec<Value>> {
    let runs = AgentRun::whole()
        .filter(AgentRun::project_id.is_in(ids.to_vec()) & AgentRun::status.is_in(progress::IN_PROGRESS))
        .latest(AgentRun::id)
        .limit(6)
        .get()
        .await?;
    let hosts: BTreeMap<u64, CodeHost> = projects.iter().map(|p| (p.id, p.code_host)).collect();
    let mut steps = progress::of_each(&runs, &hosts).await?;
    Ok(runs
        .iter()
        .map(|run| {
            let mut shown = shown(run, projects);
            shown["steps"] = json!(steps.remove(&run.id));
            shown
        })
        .collect())
}

/// The changes delivered last, with the pull request each became and how it ended.
async fn delivered(projects: &[Project], ids: &[u64]) -> laravel::Result<Vec<Value>> {
    let runs = AgentRun::query()
        .filter(AgentRun::project_id.is_in(ids.to_vec()) & AgentRun::status.eq(RunStatus::Delivered))
        .latest(AgentRun::id)
        .limit(5)
        .get()
        .await?;
    Ok(runs
        .iter()
        .map(|run| {
            let delivery = run.delivery.as_ref().map(|delivery| &delivery.0);
            let mut shown = shown(run, projects);
            shown["provider"] = json!(delivery.map(|delivery| delivery.provider));
            shown["url"] = json!(delivery.map(|delivery| &delivery.url));
            shown["number"] = json!(delivery.and_then(|delivery| delivery.number));
            shown["outcome"] = json!(run.outcome.as_ref().map(|outcome| outcome.state));
            shown
        })
        .collect())
}

fn shown(run: &AgentRun, projects: &[Project]) -> Value {
    let project = projects.iter().find(|project| project.id == run.project_id);
    json!({
        "id": run.id,
        "title": waiting::title(run),
        "project": project.map(|project| &project.name),
        "agent": run.agent,
        "status": run.status,
        "attempt": run.attempt,
        "created_at": run.created_at,
        "updated_at": run.updated_at,
    })
}

/// What is used of the person's own plans this week, and of the month's budget in each
/// organization whose budget they manage.
async fn usage(user: &User, organizations: &[Organization]) -> laravel::Result<Value> {
    let claude = own_computer::account(user.id).await?.map(|account| {
        let (week, hours) = (account.used(Window::Week), account.used(Window::FiveHours));
        json!({
            "week_used_percent": week.map(PlanUse::percent),
            "week_limit_percent": account.week_limit_percent,
            "week_resets_at": week.and(account.week_resets_at),
            "five_hour_used_percent": hours.map(PlanUse::percent),
            "five_hour_limit_percent": account.five_hour_limit_percent,
            "five_hour_resets_at": hours.and(account.five_hour_resets_at),
        })
    });
    let chatgpt = match plans::account(user.id).await? {
        Some(account) => Some(json!({
            "week_used": plans::week_used(user.id).await?,
            "weekly_token_limit": account.weekly_token_limit,
        })),
        None => None,
    };
    let mut budgets = Vec::new();
    for organization in organizations {
        if !user.can(ModelRoutePolicy::manage, organization).await? {
            continue;
        }
        let month =
            Budget::first_where(Budget::organization_id.eq(organization.id) & Budget::month.eq(current_month()))
                .await?;
        if let Some(budget) = month {
            budgets.push(json!({
                "organization": organization.name,
                "spent_cents": budget.spent_cents,
                "reserved_cents": budget.reserved_cents,
                "limit_cents": budget.limit_cents,
            }));
        }
    }
    Ok(json!({ "claude": claude, "chatgpt": chatgpt, "budgets": budgets }))
}
