use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::organization::access;
use crate::models::{Organization, Role, User};

/// A repository Tollgate runs agents on.
#[model]
pub struct Project {
    pub id: u64,
    pub organization_id: u64,
    pub name: String,
    pub team: Option<String>,
    pub code_host: CodeHost,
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
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

impl Project {
    pub async fn load_organization(&self) -> laravel::Result<Organization> {
        Organization::find_or_fail(self.organization_id).await
    }
}

pub struct ProjectPolicy;

#[policy]
impl ProjectPolicy {
    pub async fn start_run(user: &User, project: &Project) -> laravel::Result<Access> {
        access(user, project.organization_id, Role::starts_runs).await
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
