use laravel::prelude::*;

use crate::actions::policy_repository;
use crate::http::handlers::rule_sets;
use crate::models::{Organization, OrganizationPolicy, PolicyRepository, User};

/// Reads the policy repository now rather than at the next scheduled check.
pub async fn store(Authenticated(user): Authenticated<User>, organization: Organization) -> laravel::Result<Redirect> {
    user.authorize(OrganizationPolicy::propose_rules, &organization).await?;
    let link = PolicyRepository::query()
        .filter(PolicyRepository::organization_id.eq(organization.id))
        .first()
        .await?
        .or_abort(404)?;

    let status = match policy_repository::check(link).await {
        Ok(0) => "Checked. Nothing new to draft.".to_string(),
        Ok(1) => "Checked. One rule set has a new draft.".to_string(),
        Ok(drafted) => format!("Checked. {drafted} rule sets have new drafts."),
        Err(_) => "Tollgate couldn't read the repository. The rules page says why.".to_string(),
    };
    Ok(redirect!(rule_sets::index).with("status", status))
}
