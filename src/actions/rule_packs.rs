use laravel::model::create;
use serde::{Deserialize, Serialize};

use crate::actions::rules;
use crate::models::{Organization, RuleDocument, RuleLevel, RuleSet, RuleVersion, User};

/// A ready-made set of organization rules for a kind of work.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RulePack {
    #[serde(default)]
    pub slug: String,
    pub name: String,
    pub summary: String,
    pub rules: RuleDocument,
}

const PACKS: [(&str, &str); 4] = [
    ("payments", include_str!("../../resources/rule-packs/payments.json")),
    ("healthcare", include_str!("../../resources/rule-packs/healthcare.json")),
    (
        "infrastructure",
        include_str!("../../resources/rule-packs/infrastructure.json"),
    ),
    (
        "open-source",
        include_str!("../../resources/rule-packs/open-source.json"),
    ),
];

/// Every pack. They ship in the binary, and a test parses and combines each one.
pub fn all() -> laravel::Result<Vec<RulePack>> {
    PACKS
        .iter()
        .map(|(slug, json)| {
            let pack: RulePack = serde_json::from_str(json)?;
            Ok(RulePack {
                slug: (*slug).to_string(),
                ..pack
            })
        })
        .collect()
}

pub fn find(slug: &str) -> laravel::Result<Option<RulePack>> {
    Ok(all()?.into_iter().find(|pack| pack.slug == slug))
}

/// Adds a pack as an organization rule set of its own and proposes it. Like any rule
/// change it does nothing until a second admin approves it, and because rule sets only
/// ever add restrictions, it can never loosen the organization's other rules.
pub async fn add(organization: &Organization, user: &User, pack: RulePack) -> laravel::Result<RuleVersion> {
    let set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: format!("{} pack", pack.name),
    })
    .await?;
    rules::propose(&set, user, pack.rules, false).await
}
