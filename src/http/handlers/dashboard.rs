use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};
use tollgate_core::own_computer::{PlanUse, Window};

use crate::actions::budgets::current_month;
use crate::actions::project_choice::Choice;
use crate::actions::waiting::Waiting;
use crate::actions::{lessons, live_map, own_computer, plans, progress, project_uses, restorations, rules, waiting};
use crate::http::handlers::runs;
use crate::models::{
    AgentRun, Budget, CodeHost, Membership, ModelRoutePolicy, Organization, OrganizationPolicy, Project, ProjectUse,
    RestorationPolicy, RunStatus, User,
};

/// The days the history covers, today included, and one more: the browser's today may
/// start up to a day before ours.
const HISTORY_DAYS: i64 = 15;

/// Where people land: what waits for them, what is under way, and what became of the rest.
#[laravel::auth::page(home)]
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let mut organizations = Vec::new();
    let mut can_start = false;
    for membership in Membership::of(&user).await? {
        if choice
            .project
            .as_ref()
            .is_none_or(|project| project.organization_id == membership.organization_id)
        {
            can_start = can_start || membership.role.starts_runs();
        }
        organizations.push(Organization::find_or_fail(membership.organization_id).await?);
    }
    let projects = choice.among(Project::all_of(&user).await?);
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    // A removed project's changes still count, but it is no longer on the map.
    let kept: Vec<Project> = projects
        .iter()
        .filter(|project| project.removed_at.is_none())
        .cloned()
        .collect();
    // The organization's connections and budget are the chosen project's too.
    let organizations: Vec<Organization> = organizations
        .into_iter()
        .filter(|one| {
            choice
                .project
                .as_ref()
                .is_none_or(|project| project.organization_id == one.id)
        })
        .collect();
    let names: BTreeMap<u64, String> = organizations.iter().map(|o| (o.id, o.name.clone())).collect();
    let waiting = Box::pin(waiting::of(&user, &projects, &names)).await?;
    let overview = match &choice.project {
        None if kept.len() > 1 => overview(&kept, &waiting).await?,
        _ => Vec::new(),
    };
    let home = match &choice.project {
        Some(project) => Some(Box::pin(home(&user, project)).await?),
        None => None,
    };
    let since = (laravel::now() - HISTORY_DAYS.days()).timestamp();

    Ok(inertia::render(
        "Dashboard",
        props! {
            putBack => put_back(&user).await?,
            waiting,
            overview,
            home,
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

/// The backup this Tollgate was put back from, while it waits for someone in charge to let it
/// go on.
async fn put_back(user: &User) -> laravel::Result<Option<Value>> {
    let Some(waiting) = restorations::waiting().await? else {
        return Ok(None);
    };
    Ok(Some(json!({
        "id": waiting.id,
        "version": waiting.version,
        "made_at": waiting.made_at,
        "can_go_on": user.can(RestorationPolicy::go_on, &waiting).await?,
    })))
}

/// A card for each project: what waits in it for this person, what is under way and what
/// happened last. The one that needs them comes first, then the busiest.
async fn overview(projects: &[Project], waiting: &Waiting) -> laravel::Result<Vec<Value>> {
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let running = progress::projects_among(&ids, &progress::IN_PROGRESS).await?;
    let mut cards = Vec::new();
    for project in projects {
        // What went out is still read about, so what happened last isn't what was written to last.
        let recent = AgentRun::whole()
            .filter(AgentRun::project_id.eq(project.id))
            .latest(AgentRun::id)
            .limit(10)
            .get()
            .await?;
        let happened = progress::last_happened(&recent).await?;
        let last = recent
            .into_iter()
            .map(|run| (happened[&run.id], run))
            .max_by_key(|(at, run)| (*at, run.id));
        let for_you = waiting
            .for_you
            .iter()
            .filter(|item| item.project == Some(project.id))
            .count();
        let running = running.iter().filter(|id| **id == project.id).count();
        cards.push((for_you, running, last, project));
    }
    cards.sort_by(|(a_waits, a_runs, a_last, a), (b_waits, b_runs, b_last, b)| {
        let at = |last: &Option<(Timestamp, AgentRun)>| last.as_ref().map(|(at, _)| *at);
        (b_waits, b_runs, at(b_last))
            .cmp(&(a_waits, a_runs, at(a_last)))
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(cards
        .into_iter()
        .map(|(_, running, last, project)| {
            json!({
                "id": project.id,
                "running": running,
                "last": last.map(|(at, run)| json!({
                    "id": run.id,
                    "title": waiting::title(&run),
                    "status": run.status,
                    "at": at,
                })),
            })
        })
        .collect())
}

/// What a project's own dashboard says about it before its work: where it is, which
/// projects it works with and which rules hold for it.
async fn home(user: &User, project: &Project) -> laravel::Result<Value> {
    let seen: Vec<u64> = Project::kept_of(user).await?.iter().map(|project| project.id).collect();
    let related = |links: Vec<(Project, ProjectUse)>| -> Vec<Value> {
        links
            .into_iter()
            .filter(|(project, _)| seen.contains(&project.id))
            .map(|(project, link)| json!({ "id": project.id, "name": project.name, "how": link.how }))
            .collect()
    };
    let organization = project.load_organization().await?;
    Ok(json!({
        "id": project.id,
        "name": project.name,
        "code_host": project.code_host,
        "repo": project.repo,
        "default_branch": project.default_branch,
        "team": project.team,
        "uses": related(project_uses::used_by(project.id).await?),
        "used_by": related(project_uses::users_of(project.id).await?),
        "rules": rules::in_force(project)
            .await?
            .iter()
            .map(|(set, version)| json!({
                "id": set.id,
                "name": set.name,
                "level": set.level,
                "version": version.number,
            }))
            .collect::<Vec<_>>(),
        // How many lessons every agent on it is told, unless its rules turn them off.
        "lessons": match lessons::on(project).await? {
            Some(true) => Some(lessons::for_the_next_run(project.id).await?.len()),
            _ => None,
        },
        "may_change": user.can(OrganizationPolicy::propose_rules, &organization).await?,
    }))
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
    let happened = progress::last_happened(&runs).await?;
    Ok(runs
        .iter()
        .map(|run| {
            let delivery = run.delivery.as_ref().map(|delivery| &delivery.0);
            let mut shown = shown(run, projects);
            shown["provider"] = json!(delivery.map(|delivery| delivery.provider));
            shown["url"] = json!(delivery.map(|delivery| &delivery.url));
            shown["number"] = json!(delivery.and_then(|delivery| delivery.number));
            shown["outcome"] = json!(run.outcome.as_ref().map(|outcome| outcome.state));
            shown["at"] = json!(happened[&run.id]);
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
        "project_id": run.project_id,
        "agent": run.agent,
        "status": run.status,
        "attempt": run.attempt,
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
