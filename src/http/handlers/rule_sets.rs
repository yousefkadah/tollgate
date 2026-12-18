use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::models::{Membership, RuleSet, RuleSetPolicy, RuleVersion, User};

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let organizations: Vec<u64> = Membership::of(&user).await?.iter().map(|m| m.organization_id).collect();
    let rule_sets = RuleSet::query()
        .filter(RuleSet::organization_id.is_in(organizations))
        .order_by(RuleSet::level.asc())
        .order_by(RuleSet::name.asc())
        .get()
        .await?;

    Ok(inertia::render("RuleSets/Index", props! { ruleSets => rule_sets }))
}

pub async fn show(user: Authenticated<User>, rule_set: RuleSet) -> laravel::Result<Page> {
    user.authorize(RuleSetPolicy::view, &rule_set).await?;

    let versions = RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(rule_set.id))
        .order_by(RuleVersion::number.desc())
        .get()
        .await?;
    let can_propose = user.can(RuleSetPolicy::propose, &rule_set).await?;

    Ok(inertia::render(
        "RuleSets/Show",
        props! { ruleSet => &rule_set, versions, canPropose => can_propose },
    ))
}
