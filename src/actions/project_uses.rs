//! Projects that use each other. A change to one may need another in the others, so its
//! run's page names them, its guide is asked what the change means for each, and a person
//! starts the run that follows there with one click. Nothing starts by itself.

use tollgate_core::guide::Related;

use crate::actions::{guides, reviewers, waiting};
use crate::models::{AgentRun, Project, ProjectUse};

/// The projects that use `project_id`, each with the link, by name.
pub async fn users_of(project_id: u64) -> laravel::Result<Vec<(Project, ProjectUse)>> {
    let links = ProjectUse::query()
        .filter(ProjectUse::used_project_id.eq(project_id))
        .get()
        .await?;
    let mut users = Vec::new();
    for link in links {
        let project = Project::find_or_fail(link.project_id).await?;
        if project.removed_at.is_none() {
            users.push((project, link));
        }
    }
    users.sort_by(|(a, _), (b, _)| a.name.cmp(&b.name));
    Ok(users)
}

/// The projects that `project_id` uses, each with the link, by name.
pub async fn used_by(project_id: u64) -> laravel::Result<Vec<(Project, ProjectUse)>> {
    let links = ProjectUse::query()
        .filter(ProjectUse::project_id.eq(project_id))
        .get()
        .await?;
    let mut used = Vec::new();
    for link in links {
        let project = Project::find_or_fail(link.used_project_id).await?;
        if project.removed_at.is_none() {
            used.push((project, link));
        }
    }
    used.sort_by(|(a, _), (b, _)| a.name.cmp(&b.name));
    Ok(used)
}

/// Those that use `run`'s project, as the guide's writer is told them.
pub async fn related(run: &AgentRun) -> laravel::Result<Vec<Related>> {
    Ok(users_of(run.project_id)
        .await?
        .into_iter()
        .map(|(project, link)| Related {
            name: project.name,
            how: link.how,
        })
        .collect())
}

/// The task that brings `project` up to date with `run`'s change, for a person to read,
/// change and start. `None` unless `project` uses the one `run` changed.
pub async fn follow_on(run: &AgentRun, project: &Project) -> laravel::Result<Option<String>> {
    // What a part makes is delivered only with the rest of its team's change.
    if run.is_part() {
        return Ok(None);
    }
    let Some(link) =
        ProjectUse::first_where(ProjectUse::project_id.eq(project.id) & ProjectUse::used_project_id.eq(run.project_id))
            .await?
    else {
        return Ok(None);
    };
    let changed = Project::find_or_fail(run.project_id).await?;
    let changes = if run.delivery.is_some() {
        "changed"
    } else {
        "is about to change"
    };
    // The first line names the request on the code host, which may be public, so the other
    // project's name comes after it.
    let mut task = format!(
        "Keep up with a change in a project this one uses\n\n{} {changes}, and this project uses it",
        changed.name
    );
    if let Some(how) = &link.how {
        task.push_str(&format!(" ({how})"));
    }
    task.push_str(&format!(".\n\nThe change: {}\n", waiting::title(run)));
    let guide = guides::writer(run)
        .await?
        .and_then(|writer| reviewers::guide_of(&writer).ok());
    if let Some(guide) = guide {
        task.push_str(&format!("What it does: {}\n", guide.summary));
        for affected in guide
            .affects
            .iter()
            .flatten()
            .filter(|affected| affected.project == project.name)
        {
            task.push_str(&format!("What it may mean here: {}\n", affected.text));
        }
    }
    if let Some(delivery) = &run.delivery {
        task.push_str(&format!("Where it is: {}\n", delivery.0.url));
    }
    task.push_str("\nCheck what this project needs to keep working with that change, and change only that.");
    Ok(Some(task))
}
