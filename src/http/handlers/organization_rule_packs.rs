use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{rule_packs, rules};
use crate::http::handlers::rule_versions;
use crate::models::{Organization, OrganizationPolicy, RuleSet, User};

#[laravel::input]
#[validate(authenticated)]
pub struct AddPack {
    #[validate(required, max_length(64))]
    pack: String,
}

/// Proposes a rule pack as a new organization rule set.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<AddPack>,
) -> laravel::Result<Redirect> {
    user.authorize(OrganizationPolicy::propose_rules, &organization).await?;
    let Some(pack) = rule_packs::find(&form.pack)? else {
        invalid!(pack => "There is no rule pack with that name.");
    };
    let name = format!("{} pack", pack.name);
    if RuleSet::query()
        .filter(RuleSet::organization_id.eq(organization.id) & RuleSet::name.eq(&name))
        .exists()
        .await?
    {
        invalid!(pack => format!("{} already has the {name}.", organization.name));
    }
    let version = rule_packs::add(&organization, &user, pack).await?;
    let next = rules::what_next(organization.id).await?;
    Ok(redirect!(rule_versions::show, &version).with("status", next))
}
