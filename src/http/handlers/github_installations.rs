use laravel::prelude::*;

use crate::actions::github_connection;
use crate::http::handlers::integrations;
use crate::models::{IntegrationPolicy, Organization, User};

/// Where GitHub sends the person once they chose the repositories. The address says which
/// installation it was, but anyone can write an address, so it isn't read: GitHub is asked.
pub async fn show(Authenticated(user): Authenticated<User>, organization: Organization) -> laravel::Result<Redirect> {
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    let connected = match github_connection::under_way(&organization).await? {
        Some(setup) => github_connection::finish(&organization, setup).await?,
        None => true,
    };
    Ok(Redirect::route(integrations::index, ()).with(
        "status",
        if connected {
            "GitHub is connected."
        } else {
            "Almost there: choose on GitHub which repositories Tollgate may use."
        },
    ))
}
