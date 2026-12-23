use laravel::prelude::*;

use crate::actions::github_connection;
use crate::http::handlers::integrations;
use crate::models::{IntegrationPolicy, Organization, User};

/// Where GitHub sends the person once they chose the repositories. The address says which
/// installation it was, but anyone can write an address, so it isn't read: GitHub is asked.
pub async fn show(Authenticated(user): Authenticated<User>, organization: Organization) -> laravel::Result<Redirect> {
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    let back = Redirect::route(integrations::index, ());
    let Some(setup) = github_connection::under_way(&organization).await? else {
        return Ok(back.with("status", "GitHub is connected."));
    };
    Ok(match github_connection::finish(&organization, &user, setup).await? {
        Ok(Some(kept)) => back.with("status", kept.says()),
        Ok(None) => back.with(
            "status",
            "Almost there: choose on GitHub which repositories Tollgate may use.",
        ),
        Err(refused) => back.with("problem", refused.says()),
    })
}
