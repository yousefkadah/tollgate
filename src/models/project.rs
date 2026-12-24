use laravel::auth::{Access, policy};
use laravel::db::{Builder, Json};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::solo::Source;

use crate::models::organization::access;
use crate::models::{Membership, Organization, Role, User};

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
    /// The tag, such as `service:api`, that marks the project's Datadog monitors, which
    /// Tollgate reads to propose runbooks for those that fired.
    pub datadog_monitor_tag: Option<String>,
    /// When someone removed it. Nothing starts in it from then on, but its runs, rules and
    /// journal stay, and it can be brought back.
    pub removed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

impl Project {
    /// Every project nobody removed.
    pub fn kept() -> Builder<Project> {
        Project::query().filter(Project::removed_at.is_null())
    }

    /// Every project `user` may start runs on, by organization and name.
    pub async fn startable_by(user: &User) -> laravel::Result<Vec<Project>> {
        let mut projects = Vec::new();
        for membership in Membership::of(user).await? {
            if !membership.role.starts_runs() {
                continue;
            }
            let owned = Project::kept()
                .filter(Project::organization_id.eq(membership.organization_id))
                .order_by(Project::name.asc())
                .get()
                .await?;
            projects.extend(owned);
        }
        Ok(projects)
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

/// Why nothing starts in a project someone removed.
pub const REMOVED: &str = "This project was removed. Bring it back on the Projects page first.";

pub struct ProjectPolicy;

#[policy]
impl ProjectPolicy {
    pub async fn start_run(user: &User, project: &Project) -> laravel::Result<Access> {
        if project.removed_at.is_some() {
            return Ok(Access::deny(REMOVED));
        }
        access(user, project.organization_id, Role::starts_runs).await
    }

    /// What every agent on the project is told is for the people who approve its changes.
    pub async fn write_lessons(user: &User, project: &Project) -> laravel::Result<Access> {
        if project.removed_at.is_some() {
            return Ok(Access::deny(REMOVED));
        }
        access(user, project.organization_id, Role::approves_changes).await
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
