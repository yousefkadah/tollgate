use laravel::prelude::*;

use crate::actions::rules;
use crate::http::handlers::rule_versions;
use crate::models::{RuleVersion, RuleVersionPolicy, User};

pub async fn store(Authenticated(user): Authenticated<User>, rule_version: RuleVersion) -> laravel::Result<Redirect> {
    user.authorize(RuleVersionPolicy::approve, &rule_version).await?;

    let version = rules::activate(rule_version, &user).await?;

    Ok(redirect!(rule_versions::show, &version).with("status", "Approved and activated."))
}
