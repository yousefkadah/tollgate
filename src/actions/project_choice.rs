//! The project a person narrowed the pages to. The page's address names it, and the
//! session remembers it for pages opened without one. It only picks among the projects
//! they may see: no policy, rule or approval reads it.

use std::collections::{BTreeMap, BTreeSet};

use laravel::prelude::*;
use serde::Serialize;

use crate::actions::{progress, waiting};
use crate::models::{CodeHost, Organization, Project, ProjectPolicy, User};

/// Where the session keeps the project's ID.
const REMEMBERED: &str = "project";

/// What an address says to show every project.
const ALL: &str = "all";

#[laravel::query]
struct Asked {
    project: Option<String>,
}

#[derive(Debug, Default)]
pub struct Choice {
    pub project: Option<Project>,
    /// Whether the address names a project this person can't narrow to: someone else's, a
    /// removed one, or none at all. Which of those it is stays unsaid.
    pub missing: bool,
    /// Whether the address said anything about it.
    asked: bool,
}

impl Choice {
    /// What the page of `request` is narrowed to for `user`.
    pub async fn of(request: &Request, user: &User) -> laravel::Result<Choice> {
        let asked = match request.query::<Asked>().await {
            Ok(asked) => asked.project,
            // The page says what is wrong with its own fields.
            Err(_) => None,
        };
        let Some(asked) = asked else {
            let remembered = request.session()?.get::<u64>(REMEMBERED);
            let project = match remembered {
                Some(id) => seen(id, user).await?,
                None => None,
            };
            return Ok(Choice {
                project,
                ..Choice::default()
            });
        };
        if asked == ALL {
            return Ok(Choice {
                asked: true,
                ..Choice::default()
            });
        }
        let project = match asked.parse() {
            Ok(id) => seen(id, user).await?,
            Err(_) => None,
        };
        Ok(Choice {
            missing: project.is_none(),
            project,
            asked: true,
        })
    }

    /// Keeps what the address asked for, for the pages after this one. A page that only
    /// refreshes a part of itself keeps nothing, or a tab in the background would switch
    /// the others.
    pub fn remember(&self, request: &Request) -> laravel::Result<()> {
        if !self.asked || request.header("x-inertia-partial-data").is_some() {
            return Ok(());
        }
        let session = request.session()?;
        match &self.project {
            Some(project) => session.put(REMEMBERED, project.id),
            None => session.forget(REMEMBERED),
        };
        Ok(())
    }

    pub fn id(&self) -> Option<u64> {
        self.project.as_ref().map(|project| project.id)
    }

    /// Those of `projects` the page is about.
    pub fn among(&self, mut projects: Vec<Project>) -> Vec<Project> {
        if let Some(chosen) = self.id() {
            projects.retain(|project| project.id == chosen);
        }
        projects
    }
}

/// The project `id`, if it is still there and `user` may see it.
async fn seen(id: u64, user: &User) -> laravel::Result<Option<Project>> {
    let Some(project) = Project::kept().filter(Project::id.eq(id)).first().await? else {
        return Ok(None);
    };
    Ok(user.can(ProjectPolicy::view, &project).await?.then_some(project))
}

/// One project in the switcher.
#[derive(Debug, Serialize)]
pub struct Listed {
    pub id: u64,
    pub name: String,
    pub organization_id: u64,
    pub organization: String,
    pub team: Option<String>,
    pub code_host: CodeHost,
    /// It can't be chosen any more, but its runs are still listed and keep their mark.
    pub removed: bool,
    /// What waits in it for this person, as on their dashboard.
    pub waiting: usize,
    /// Whether there is more in it than was looked at.
    pub more: bool,
    /// Its runs under way.
    pub running: usize,
}

/// Every project of `user`, in the order they were added, which their marks go by.
pub async fn listed(user: &User) -> laravel::Result<Vec<Listed>> {
    let mut projects = Project::all_of(user).await?;
    if projects.is_empty() {
        return Ok(Vec::new());
    }
    projects.sort_by_key(|project| project.id);
    let organizations: BTreeSet<u64> = projects.iter().map(|project| project.organization_id).collect();
    let names: BTreeMap<u64, String> = Organization::query()
        .filter(Organization::id.is_in(organizations))
        .get()
        .await?
        .into_iter()
        .map(|organization| (organization.id, organization.name))
        .collect();
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let kept: Vec<Project> = projects
        .iter()
        .filter(|project| project.removed_at.is_none())
        .cloned()
        .collect();
    let found = Box::pin(waiting::of(user, &kept, &names)).await?;
    let waiting: Vec<u64> = found.for_you.iter().filter_map(|item| item.project).collect();
    let running = progress::projects_among(&ids, &progress::IN_PROGRESS).await?;
    let count = |all: &[u64], id: u64| all.iter().filter(|one| **one == id).count();
    Ok(projects
        .into_iter()
        .map(|project| Listed {
            waiting: count(&waiting, project.id),
            more: found.more.contains(&project.id) && waiting.contains(&project.id),
            running: count(&running, project.id),
            organization: names.get(&project.organization_id).cloned().unwrap_or_default(),
            removed: project.removed_at.is_some(),
            id: project.id,
            name: project.name,
            organization_id: project.organization_id,
            team: project.team,
            code_host: project.code_host,
        })
        .collect())
}
