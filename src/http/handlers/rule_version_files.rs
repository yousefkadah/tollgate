use laravel::prelude::*;

use crate::actions::policy_repository::RuleFile;
use crate::models::{RuleSet, RuleVersion, RuleVersionPolicy, User};

/// Downloads a rule version as the file a policy repository keeps for its rule set.
pub async fn show(user: Authenticated<User>, rule_version: RuleVersion) -> laravel::Result<Response> {
    user.authorize(RuleVersionPolicy::view, &rule_version).await?;
    let rule_set = RuleSet::find_or_fail(rule_version.rule_set_id).await?;
    let file = serde_json::to_string_pretty(&RuleFile::of(&rule_set, &rule_version))? + "\n";
    Ok(file
        .with_header("content-type", "application/json")
        .with_header(
            "content-disposition",
            format!("attachment; filename=\"tollgate-rule-set-{}.json\"", rule_set.id).as_str(),
        )
        .into_response())
}
