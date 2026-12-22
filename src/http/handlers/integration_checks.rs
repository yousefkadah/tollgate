use laravel::prelude::*;

use crate::actions::connections;
use crate::models::{Integration, IntegrationPolicy, Organization, User};

/// Asks the service whether the connection still works.
pub async fn store(Authenticated(user): Authenticated<User>, integration: Integration) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(integration.organization_id).await?;
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    let service = integration.provider.label();
    let said = match connections::check(integration).await? {
        Ok(_) => format!("{service} works: it answered just now."),
        Err(problem) => problem.says,
    };
    Ok(Redirect::back().with("status", said))
}
