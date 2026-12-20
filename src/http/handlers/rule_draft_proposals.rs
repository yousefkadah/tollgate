use laravel::prelude::*;

use crate::actions::policy_repository;
use crate::http::handlers::rule_versions;
use crate::models::{RuleDraft, RuleDraftPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct ProposeDraft {
    #[serde(default)]
    shadow: bool,
}

/// Proposes a draft as a rule version, exactly as the repository wrote it. A second
/// admin must still approve the version.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    rule_draft: RuleDraft,
    Valid(form): Valid<ProposeDraft>,
) -> laravel::Result<Redirect> {
    user.authorize(RuleDraftPolicy::propose, &rule_draft).await?;
    let version = policy_repository::propose(rule_draft, &user, form.shadow).await?;
    Ok(redirect!(rule_versions::show, &version).with("status", "Proposed. A second admin must approve it."))
}
