use laravel::db::Json;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;
use tollgate_core::glob::normalize_path;

use crate::actions::{journal, policy_repository};
use crate::http::handlers::rule_sets;
use crate::integrations::accounts;
use crate::models::{CodeHost, Organization, OrganizationPolicy, PolicyRepository, User};

#[laravel::input]
#[validate(authenticated)]
pub struct LinkRepository {
    #[validate(required, max_length(32))]
    code_host: String,
    /// The account there it is read with, where there are several.
    integration_id: Option<u64>,
    #[validate(required, max_length(200))]
    repo: String,
    #[validate(required, max_length(200))]
    branch: String,
    #[serde(default)]
    #[validate(max_length(200))]
    directory: Option<String>,
}

/// Links the organization's policy repository, or points the link somewhere else, and
/// reads it once. Reading drafts rules; it puts none in force.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<LinkRepository>,
) -> laravel::Result<Redirect> {
    user.authorize(OrganizationPolicy::propose_rules, &organization).await?;

    let code_host = match form.code_host.as_str() {
        "github" => CodeHost::Github,
        "gitlab" => CodeHost::Gitlab,
        "azure_devops" => CodeHost::AzureDevops,
        "bitbucket" => CodeHost::Bitbucket,
        _ => invalid!(code_host => "Choose GitHub, GitLab, Azure DevOps or Bitbucket."),
    };
    let repo = form.repo.trim().trim_matches('/').to_string();
    if !valid_repo(&repo) {
        invalid!(repo => "Name the repository as the code host does, such as acme/policy.");
    }
    let connected = accounts::of_organization(organization.id).await?;
    let account = match accounts::for_repository(&connected, code_host, &repo, form.integration_id) {
        Ok(account) => account,
        Err(problem) => invalid!(code_host => problem),
    };
    let branch = form.branch.trim().to_string();
    if !valid_branch(&branch) {
        invalid!(branch => "This is not a branch name.");
    }
    let directory = match form.directory.as_deref().map(str::trim).unwrap_or_default() {
        "" | "." | "/" => String::new(),
        directory => match normalize_path(directory) {
            Ok(directory) => directory,
            Err(_) => {
                invalid!(directory => "Give a folder inside the repository, such as tollgate, or leave it empty.")
            }
        },
    };

    let existing = PolicyRepository::query()
        .filter(PolicyRepository::organization_id.eq(organization.id))
        .first()
        .await?;
    let link = match existing {
        Some(mut link) => {
            update!(link {
                code_host,
                integration_id: Some(account.id),
                waits_on: None::<String>,
                repo,
                branch,
                directory,
                last_commit: None::<String>,
                files: Json(Default::default()),
                problems: Json(Vec::new()),
                error: None::<String>,
                checked_at: None::<laravel::time::Timestamp>,
                linked_by_id: Some(user.id),
            })
            .await?;
            link
        }
        None => {
            create!(PolicyRepository {
                organization_id: organization.id,
                code_host,
                integration_id: Some(account.id),
                repo,
                branch,
                directory,
                files: Json(Default::default()),
                problems: Json(Vec::new()),
                linked_by_id: user.id,
            })
            .await?
        }
    };
    journal::record_organization(
        organization.id,
        "policy_repository.linked",
        serde_json::json!({
            "code_host": link.code_host,
            "account": account.named(),
            "repo": link.repo,
            "branch": link.branch,
            "directory": link.directory,
            "by": { "id": user.id, "name": user.name },
        }),
    )
    .await?;

    let status = match policy_repository::check(link).await {
        Ok(_) => "Linked. Tollgate drafts rules from the branch; none take effect until two admins act.",
        Err(_) => "Linked, but Tollgate couldn't read the repository yet. The rules page says why.",
    };
    Ok(redirect!(rule_sets::index).with("status", status))
}

/// Unlinks the policy repository. Drafts already read, and versions proposed from them,
/// stay.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
) -> laravel::Result<Redirect> {
    user.authorize(OrganizationPolicy::propose_rules, &organization).await?;
    let removed = PolicyRepository::query()
        .filter(PolicyRepository::organization_id.eq(organization.id))
        .delete()
        .await?;
    if removed > 0 {
        journal::record_organization(
            organization.id,
            "policy_repository.unlinked",
            serde_json::json!({ "by": { "id": user.id, "name": user.name } }),
        )
        .await?;
    }
    Ok(redirect!(rule_sets::index).with("status", "Unlinked. Tollgate no longer reads the policy repository."))
}

/// `owner/name`, or deeper for GitLab groups and Azure DevOps projects: no empty, `.`
/// or `..` segment, nothing that could pass Git an option, and nothing that means
/// something else in a URL.
fn valid_repo(repo: &str) -> bool {
    let segments: Vec<&str> = repo.split('/').collect();
    segments.len() >= 2
        && !repo.starts_with('-')
        && !repo.chars().any(|c| c.is_control() || "\\?#%@:".contains(c))
        && segments
            .iter()
            .all(|segment| !segment.trim().is_empty() && *segment != "." && *segment != "..")
}

/// Git checks the name again when it fetches; this catches the obvious mistakes first.
fn valid_branch(branch: &str) -> bool {
    !branch.is_empty()
        && !branch.starts_with('-')
        && !branch.contains("..")
        && !branch
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "~^:?*[\\".contains(c))
}
