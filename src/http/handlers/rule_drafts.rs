use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::models::{
    Organization, PolicyRepository, RuleDraft, RuleDraftPolicy, RuleSet, RuleStatus, RuleVersion, User,
};
use crate::support::diff;

/// A draft read from the policy repository, beside the version in force it would replace.
pub async fn show(user: Authenticated<User>, rule_draft: RuleDraft) -> laravel::Result<Page> {
    user.authorize(RuleDraftPolicy::view, &rule_draft).await?;

    let rule_set = RuleSet::find_or_fail(rule_draft.rule_set_id).await?;
    let current = RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(rule_set.id) & RuleVersion::status.eq(RuleStatus::Active))
        .first()
        .await?;
    let before = current.as_ref().map(|version| &version.document);
    let changes = diff::lines(
        &before
            .map(serde_json::to_string_pretty)
            .transpose()?
            .unwrap_or_default(),
        &serde_json::to_string_pretty(&rule_draft.document)?,
    );
    let repository = PolicyRepository::query()
        .filter(PolicyRepository::organization_id.eq(rule_set.organization_id))
        .first()
        .await?;
    let can_propose = user.can(RuleDraftPolicy::propose, &rule_draft).await?;

    Ok(inertia::render(
        "RuleDrafts/Show",
        props! {
            ruleSet => &rule_set,
            draft => &rule_draft,
            current => current.as_ref().map(|version| version.number),
            before,
            after => &rule_draft.document,
            changes,
            repository => repository.map(|link| serde_json::json!({ "repo": link.repo, "branch": link.branch })),
            canPropose => can_propose,
            alone => Organization::people_of(rule_set.organization_id).await?.alone(),
        },
    ))
}
