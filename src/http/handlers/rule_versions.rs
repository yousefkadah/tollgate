use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{metrics, rules};
use crate::http::handlers::rule_sets;
use crate::models::{RuleDocument, RuleSet, RuleSetPolicy, RuleStatus, RuleVersion, RuleVersionPolicy, User};
use crate::support::diff;

#[laravel::input]
#[validate(authorize(RuleSetPolicy::propose, route))]
pub struct ProposeRules {
    /// The rule document as JSON.
    #[validate(required, max_length(65536))]
    document: String,
    #[serde(default)]
    shadow: bool,
}

pub async fn create(user: Authenticated<User>, rule_set: RuleSet) -> laravel::Result<Page> {
    user.authorize(RuleSetPolicy::propose, &rule_set).await?;

    let current = current(&rule_set).await?.map(|v| v.document).unwrap_or_default();
    let document = serde_json::to_string_pretty(&current)?;

    Ok(inertia::render(
        "RuleVersions/Create",
        props! { ruleSet => &rule_set, document },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    rule_set: RuleSet,
    Valid(form): Valid<ProposeRules>,
) -> laravel::Result<Redirect> {
    let document: RuleDocument = match serde_json::from_str(&form.document) {
        Ok(document) => document,
        Err(error) => invalid!(document => format!("This is not a valid rule document: {error}")),
    };
    rules::propose(&rule_set, &user, document, form.shadow).await?;

    Ok(redirect!(rule_sets::show, &rule_set).with("status", "Proposed. A second admin must approve it."))
}

pub async fn show(user: Authenticated<User>, rule_version: RuleVersion) -> laravel::Result<Page> {
    user.authorize(RuleVersionPolicy::view, &rule_version).await?;

    let rule_set = RuleSet::find_or_fail(rule_version.rule_set_id).await?;
    let compared = compared_with(&rule_set, &rule_version).await?;
    let before = match &compared {
        Some(version) => serde_json::to_string_pretty(&version.document)?,
        None => String::new(),
    };
    let after = serde_json::to_string_pretty(&rule_version.document)?;
    let changes = diff::lines(&before, &after);
    let can_approve =
        user.can(RuleVersionPolicy::approve, &rule_version).await? && rule_version.status == RuleStatus::Pending;
    let shadow = match rule_version.status {
        RuleStatus::Shadow => Some(metrics::shadow_report(&rule_version).await?),
        _ => None,
    };

    Ok(inertia::render(
        "RuleVersions/Show",
        props! {
            ruleSet => &rule_set,
            version => &rule_version,
            comparedWith => compared.map(|v| v.number),
            changes,
            intact => rule_version.is_intact(),
            canApprove => can_approve,
            shadow,
        },
    ))
}

/// A pending version is compared with the one it would replace; any other with the
/// last version that took effect before it.
async fn compared_with(rule_set: &RuleSet, version: &RuleVersion) -> laravel::Result<Option<RuleVersion>> {
    if version.status == RuleStatus::Pending {
        return current(rule_set).await;
    }
    RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(rule_set.id))
        .filter(RuleVersion::number.lt(version.number))
        .filter(RuleVersion::activated_at.is_not_null())
        .order_by(RuleVersion::number.desc())
        .first()
        .await
}

async fn current(rule_set: &RuleSet) -> laravel::Result<Option<RuleVersion>> {
    RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(rule_set.id))
        .filter(RuleVersion::status.eq(RuleStatus::Active))
        .first()
        .await
}
