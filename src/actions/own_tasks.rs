//! The tasks in a system the organization built itself, for whoever picks one to start a run
//! from.

use std::collections::BTreeMap;

use laravel::db::{self, Json, col};
use serde::Serialize;

use crate::integrations::own_system::{self, Task};
use crate::integrations::{Connection, TicketSource};
use crate::models::{Integration, Project, Provider, RunStatus, User};

/// How many of the last runs are looked through for the tasks they started from.
const LOOKED_THROUGH: u64 = 500;

/// A system that is connected, as the start page offers it.
#[derive(Clone, Serialize)]
pub struct System {
    /// What people know it by.
    pub name: String,
    pub lists: Vec<String>,
}

/// The tasks on one of its lists that aren't done.
#[derive(Serialize)]
pub struct Open {
    pub tasks: Vec<OpenTask>,
    /// Whether the system has more than it gives at once.
    pub more: bool,
}

#[derive(Serialize)]
pub struct OpenTask {
    #[serde(flatten)]
    task: Task,
    /// The last run that started from it, if one did.
    run: Option<StartedRun>,
}

#[derive(Clone, Serialize)]
struct StartedRun {
    id: u64,
    status: RunStatus,
}

/// The system each of `projects` can get a task from, by the project's ID.
pub async fn systems(projects: &[Project]) -> laravel::Result<BTreeMap<u64, System>> {
    let organizations: Vec<u64> = projects.iter().map(|project| project.organization_id).collect();
    let connected = Integration::query()
        .filter(Integration::provider.eq(Provider::OwnSystem) & Integration::organization_id.is_in(organizations))
        .get()
        .await?;
    let systems: BTreeMap<u64, System> = connected
        .iter()
        .map(|own| {
            let connection = Connection::new(own.provider, &own.settings, None);
            let system = System {
                name: own_system::name(&connection.web_url).to_string(),
                lists: connection.lists.into_iter().map(|list| list.name).collect(),
            };
            (own.organization_id, system)
        })
        .collect();
    let of = |project: &Project| Some((project.id, systems.get(&project.organization_id)?.clone()));
    Ok(projects.iter().filter_map(of).collect())
}

/// The open tasks on the list called `name`, for `user` to pick one for `project`.
pub async fn open(user: &User, project: &Project, name: &str) -> laravel::Result<Open> {
    let connection = Connection::for_ticket(project, Provider::OwnSystem, name).await?;
    let (tasks, more) = own_system::open(&connection, name).await?;
    let started = started(user, project).await?;
    let tasks = tasks
        .into_iter()
        .map(|task| OpenTask {
            run: started.get(&task.reference).cloned(),
            task,
        })
        .collect();
    Ok(Open { tasks, more })
}

/// The last run that each task was given to, among those of the organization `user` may see.
async fn started(user: &User, project: &Project) -> laravel::Result<BTreeMap<String, StartedRun>> {
    let seen: Vec<u64> = Project::kept_of(user)
        .await?
        .into_iter()
        .filter(|one| one.organization_id == project.organization_id)
        .map(|one| one.id)
        .collect();
    let runs: Vec<(u64, RunStatus, Json<TicketSource>)> = db::table("agent_runs")
        .filter(col("project_id").is_in(seen) & col("team_run_id").is_null() & col("ticket_source").is_not_null())
        .order_by(col("id").desc())
        .limit(LOOKED_THROUGH)
        .select(["id", "status", "ticket_source"])
        .get()
        .await?;
    let mut started = BTreeMap::new();
    for (id, status, source) in runs {
        if source.0.provider == Provider::OwnSystem {
            started.entry(source.0.reference).or_insert(StartedRun { id, status });
        }
    }
    Ok(started)
}
