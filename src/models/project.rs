use laravel::auth::{Access, policy};
use laravel::db::{Builder, Json};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::people;
use tollgate_core::rules::DataClass;
use tollgate_core::solo::Source;

use crate::models::organization::{access, access_in};
use crate::models::{Membership, Organization, Provider, Role, User};

/// A repository Tollgate runs agents on.
#[model]
pub struct Project {
    pub id: u64,
    pub organization_id: u64,
    pub name: String,
    pub team: Option<String>,
    pub code_host: CodeHost,
    /// The account its code goes through on its code host. None for a folder, and once that
    /// account is disconnected: nothing takes its place until a person says what.
    pub integration_id: Option<u64>,
    /// The server that account was on, once it is disconnected. Only an account there takes
    /// the project up by itself: a repository of the same name elsewhere is another one.
    pub waits_on: Option<String>,
    /// For `local`, a path on the Tollgate host; otherwise `owner/name`.
    pub repo: String,
    pub default_branch: String,
    pub data_class: String,
    /// The pinned image agents and checks run in.
    pub image: String,
    /// What starts the agent: the whole command for `command` and `acp` runs, and the
    /// CLI's program, in place of its own name, for `claude-code` and `codex` runs.
    pub agent_command: Json<Vec<String>>,
    /// The project's slug in the organization's Sentry, whose resolved errors Tollgate
    /// reads to propose regression tests.
    pub sentry_project: Option<String>,
    /// The ID of the PagerDuty service whose resolved incidents Tollgate reads to propose
    /// alerts and runbooks.
    pub pagerduty_service: Option<String>,
    /// What that service is called, where a person chose it from PagerDuty's own list.
    pub pagerduty_service_name: Option<String>,
    /// The tag, such as `service:api`, that marks the project's Datadog monitors, which
    /// Tollgate reads to propose runbooks for those that fired.
    pub datadog_monitor_tag: Option<String>,
    /// When someone removed it. Nothing starts in it from then on, but its runs, rules and
    /// journal stay, and it can be brought back.
    pub removed_at: Option<Timestamp>,
    /// Whether only the people it names see it, besides those whose role sees every project.
    #[default]
    pub limited: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

impl Project {
    /// What it hears from at `service` about what goes wrong in production, if anything.
    pub fn hears_from(&self, service: Provider) -> Option<&str> {
        match service {
            Provider::Sentry => self.sentry_project.as_deref(),
            Provider::Pagerduty => self.pagerduty_service.as_deref(),
            Provider::Datadog => self.datadog_monitor_tag.as_deref(),
            _ => None,
        }
    }

    /// Every project nobody removed.
    pub fn kept() -> Builder<Project> {
        Project::query().filter(Project::removed_at.is_null())
    }

    /// Every project `user` may see, removed ones too, by name.
    pub async fn all_of(user: &User) -> laravel::Result<Vec<Project>> {
        Project::those_of(user, Project::query()).await
    }

    /// Every project `user` may see that nobody removed, by name.
    pub async fn kept_of(user: &User) -> laravel::Result<Vec<Project>> {
        Project::those_of(user, Project::kept()).await
    }

    /// The ids of every project `user` may see, removed ones too.
    pub async fn ids_seen_by(user: &User) -> laravel::Result<Vec<u64>> {
        Ok(Project::all_of(user).await?.iter().map(|project| project.id).collect())
    }

    async fn those_of(user: &User, projects: Builder<Project>) -> laravel::Result<Vec<Project>> {
        let memberships = Membership::of(user).await?;
        let organizations: Vec<u64> = memberships.iter().map(|m| m.organization_id).collect();
        if organizations.is_empty() {
            return Ok(Vec::new());
        }
        let mut projects = projects
            .filter(Project::organization_id.is_in(organizations))
            .order_by(Project::name.asc())
            .get()
            .await?;
        let named = ProjectPerson::projects_of(user.id).await?;
        projects.retain(|project| {
            memberships
                .iter()
                .find(|membership| membership.organization_id == project.organization_id)
                .is_some_and(|membership| {
                    let named = named.contains(&project.id);
                    people::sees_project(membership.role.sees_every_project(), project.limited, named)
                })
        });
        Ok(projects)
    }

    /// Those of `organization_id` that `user` may see and nobody removed, by name.
    pub async fn kept_in(organization_id: u64, user: &User) -> laravel::Result<Vec<Project>> {
        let mut projects = Project::kept_of(user).await?;
        projects.retain(|project| project.organization_id == organization_id);
        Ok(projects)
    }

    /// Whether `user`, who has `role` in its organization, sees this project.
    pub async fn seen_by(&self, user: &User, role: Role) -> laravel::Result<bool> {
        self.is_seen_by(user.id, role).await
    }

    /// [`seen_by`](Self::seen_by), for a person's id.
    pub async fn is_seen_by(&self, user_id: u64, role: Role) -> laravel::Result<bool> {
        let named = self.limited && ProjectPerson::projects_of(user_id).await?.contains(&self.id);
        Ok(people::sees_project(role.sees_every_project(), self.limited, named))
    }

    /// Every project `user` may start runs on, by organization and name.
    pub async fn startable_by(user: &User) -> laravel::Result<Vec<Project>> {
        let starting: Vec<u64> = Membership::of(user)
            .await?
            .iter()
            .filter(|membership| membership.role.starts_runs())
            .map(|membership| membership.organization_id)
            .collect();
        let mut projects = Project::kept_of(user).await?;
        projects.retain(|project| starting.contains(&project.organization_id));
        projects.sort_by_key(|project| project.organization_id);
        Ok(projects)
    }

    /// How sensitive its code is. What can't be read counts as the most sensitive.
    pub fn class(&self) -> DataClass {
        DataClass::parse(&self.data_class).unwrap_or(DataClass::Restricted)
    }

    pub async fn load_organization(&self) -> laravel::Result<Organization> {
        Organization::find_or_fail(self.organization_id).await
    }

    /// Where its repository is, as the trust core asks.
    pub fn source(&self) -> Source {
        match self.code_host {
            CodeHost::Local => Source::Folder,
            _ => Source::CodeHost,
        }
    }
}

/// Someone a limited project names.
#[model]
pub struct ProjectPerson {
    pub id: u64,
    pub project_id: u64,
    pub user_id: u64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl ProjectPerson {
    /// The projects that name `user_id`.
    pub async fn projects_of(user_id: u64) -> laravel::Result<Vec<u64>> {
        ProjectPerson::query()
            .filter(ProjectPerson::user_id.eq(user_id))
            .pluck(ProjectPerson::project_id)
            .await
    }

    /// The people `project_id` names.
    pub async fn of(project_id: u64) -> laravel::Result<Vec<u64>> {
        ProjectPerson::query()
            .filter(ProjectPerson::project_id.eq(project_id))
            .pluck(ProjectPerson::user_id)
            .await
    }
}

/// Why nothing starts in a project someone removed.
pub const REMOVED: &str = "This project was removed. Bring it back on the Projects page first.";

/// `access`, unless somebody removed `project`. That it was removed is said only to whoever
/// sees it.
fn kept(project: &Project, access: Access) -> laravel::Result<Access> {
    Ok(match access.allowed() && project.removed_at.is_some() {
        true => Access::deny(REMOVED),
        false => access,
    })
}

pub struct ProjectPolicy;

#[policy]
impl ProjectPolicy {
    pub async fn view(user: &User, project: &Project) -> laravel::Result<Access> {
        access_in(user, project, |_| true).await
    }

    /// Who sees it is for whoever manages people.
    pub async fn limit(user: &User, project: &Project) -> laravel::Result<Access> {
        access(user, project.organization_id, Role::manages_people).await
    }

    pub async fn start_run(user: &User, project: &Project) -> laravel::Result<Access> {
        kept(project, access_in(user, project, Role::starts_runs).await?)
    }

    /// What every agent on the project is told is for the people who approve its changes.
    pub async fn write_lessons(user: &User, project: &Project) -> laravel::Result<Access> {
        kept(project, access_in(user, project, Role::approves_changes).await?)
    }

    /// Whether `user` may change what the project runs in and where its runs start: for
    /// someone alone, like adding it.
    pub async fn change(user: &User, project: &Project) -> laravel::Result<Access> {
        let role = access(user, project.organization_id, Role::proposes_rules).await?;
        if !role.allowed() {
            return Ok(role);
        }
        let organization = project.load_organization().await?;
        Ok(match organization.may_add_project(project.source()).await? {
            Ok(()) => Access::allow(),
            Err(refusal) => Access::deny(refusal.to_string()),
        })
    }

    /// The account its code goes through and what it hears from in production are for whoever
    /// connects the organization's services.
    pub async fn connect(user: &User, project: &Project) -> laravel::Result<Access> {
        access(user, project.organization_id, Role::manages_integrations).await
    }

    /// Removing a project, or bringing it back, changes nothing about how its changes are
    /// judged, so it doesn't take someone alone.
    pub async fn remove(user: &User, project: &Project) -> laravel::Result<Access> {
        access(user, project.organization_id, Role::proposes_rules).await
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum CodeHost {
    Local,
    Github,
    Gitlab,
    AzureDevops,
    Bitbucket,
}

#[factory(Project)]
pub struct ProjectFactory;

impl ProjectFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Project> {
        create!(Project {
            organization: Organization::factory(),
            name: fake.unique().slug(),
            code_host: CodeHost::Local,
            repo: "/srv/repos/example",
            default_branch: "main",
            data_class: "internal",
            image: "busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028",
            agent_command: vec!["true".to_string()],
        })
    }
}
