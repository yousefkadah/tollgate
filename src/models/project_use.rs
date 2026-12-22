use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::organization::access;
use crate::models::{Project, Role, User};

/// One project using another of the same organization: its API, its package, its data.
#[model]
pub struct ProjectUse {
    pub id: u64,
    /// The project that uses the other.
    pub project_id: u64,
    pub used_project_id: u64,
    /// What it uses it for, in a person's words.
    pub how: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub project: BelongsTo<Project>,
}

pub struct ProjectUsePolicy;

#[policy]
impl ProjectUsePolicy {
    pub async fn remove(user: &User, link: &ProjectUse) -> laravel::Result<Access> {
        let project = Project::find_or_fail(link.project_id).await?;
        access(user, project.organization_id, Role::proposes_rules).await
    }
}
