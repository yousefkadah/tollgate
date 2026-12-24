use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::rules;
use crate::models::{Project, RuleSet, RuleVersion, RuleVersionPolicy, User};

pub async fn show(user: Authenticated<User>, rule_version: RuleVersion) -> laravel::Result<Page> {
    user.authorize(RuleVersionPolicy::view, &rule_version).await?;

    let rule_set = RuleSet::find_or_fail(rule_version.rule_set_id).await?;
    let replays = rules::replay(&rule_version, &Project::ids_seen_by(&user).await?).await?;

    Ok(inertia::render(
        "RuleVersions/Replay",
        props! { ruleSet => &rule_set, version => &rule_version, replays },
    ))
}
