use laravel::prelude::*;

use crate::actions::{policy_repository, rules};
use crate::http::handlers::rule_versions;
use crate::models::{RuleDraft, RuleDraftPolicy, RuleSet, User};

#[laravel::input]
#[validate(authenticated)]
pub struct ProposeDraft {
    #[serde(default)]
    shadow: bool,
}

/// Proposes a draft as a rule version, exactly as the repository wrote it. The version
/// must still be approved like any other.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    rule_draft: RuleDraft,
    Valid(form): Valid<ProposeDraft>,
) -> laravel::Result<Redirect> {
    user.authorize(RuleDraftPolicy::propose, &rule_draft).await?;
    let set = RuleSet::find_or_fail(rule_draft.rule_set_id).await?;
    let version = policy_repository::propose(rule_draft, &user, form.shadow).await?;
    let next = rules::what_next(set.organization_id).await?;
    Ok(redirect!(rule_versions::show, &version).with("status", next))
}
