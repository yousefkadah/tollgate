use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::rule_packs;
use crate::models::{Membership, Organization, RuleSet, RuleSetPolicy, RuleVersion, User};

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let memberships = Membership::of(&user).await?;
    let organizations: Vec<u64> = memberships.iter().map(|m| m.organization_id).collect();
    let rule_sets = RuleSet::query()
        .filter(RuleSet::organization_id.is_in(organizations))
        .order_by(RuleSet::level.asc())
        .order_by(RuleSet::name.asc())
        .get()
        .await?;
    // Where this person may propose rules, and so add a pack.
    let proposing: Vec<u64> = memberships
        .iter()
        .filter(|m| m.role.proposes_rules())
        .map(|m| m.organization_id)
        .collect();
    let organizations = if proposing.is_empty() {
        Vec::new()
    } else {
        Organization::query()
            .filter(Organization::id.is_in(proposing))
            .order_by(Organization::name.asc())
            .get()
            .await?
    };

    Ok(inertia::render(
        "RuleSets/Index",
        props! { ruleSets => rule_sets, packs => rule_packs::all()?, organizations },
    ))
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
