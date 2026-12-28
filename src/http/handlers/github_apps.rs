use laravel::prelude::*;
use laravel::validation::ValidRequest;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::github_connection::{self, Attempt};
use crate::http::handlers::integrations;
use crate::integrations::github_app::{self, GITHUB};
use crate::integrations::server_address;
use crate::models::{IntegrationPolicy, Organization, User};

/// Where a person's session keeps the connection under way.
const SESSION_KEY: &str = "github_app";

/// The connection under way, and the GitHub that was asked to make the app.
#[derive(Serialize, Deserialize)]
struct Asked {
    attempt: Attempt,
    server: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct MakeApp {
    /// The GitHub organization that has the repositories. Left out for the person's own.
    #[validate(max_length(100))]
    owner: Option<String>,
    /// The GitHub their company has of its own, such as `https://github.example.com`. Left
    /// out for github.com.
    #[validate(max_length(255))]
    server: Option<String>,
}

/// What GitHub adds to the address it sends the person back to.
#[laravel::query]
pub struct Made {
    code: Option<String>,
    state: Option<String>,
}

/// Starts connecting GitHub: the form the person's browser takes there, for them to allow.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    session: Session,
    form: ValidRequest<MakeApp>,
) -> laravel::Result<Json<Value>> {
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    let owner = form.owner.as_deref().map(str::trim).filter(|owner| !owner.is_empty());
    if owner.is_some_and(|owner| !github_app::is_login(owner)) {
        invalid!(owner => "That isn't a GitHub organization's name. It is the part after github.com/ in its address.");
    }
    let named = form
        .server
        .as_deref()
        .map(str::trim)
        .filter(|server| !server.is_empty());
    let Some(server) = server_address(named.unwrap_or(GITHUB)) else {
        invalid!(server => "Give only the server's address, such as https://github.example.com.");
    };
    // Otherwise the person makes an app there whose key Tollgate can't collect.
    if server != GITHUB && !github_app::answers(&server).await {
        invalid!(server => github_app::out_of_reach(&server));
    }
    let here = format!("{}/organizations/{}", form.request().origin(), organization.id);
    let attempt = Attempt::begin(&user, &organization);
    let url = github_app::new_app_url(&server, owner, &attempt.state);
    session.put(SESSION_KEY, &Asked { attempt, server });
    Ok(Json(json!({
        "url": url,
        "manifest": github_app::manifest(&here).to_string(),
    })))
}

/// Where GitHub sends the person once it made the app, to choose its repositories next.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    session: Session,
    Query(answer): Query<Made>,
) -> laravel::Result<Redirect> {
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    let back = Redirect::route(integrations::index, ());
    let asked = session
        .get::<Asked>(SESSION_KEY)
        .filter(|asked| asked.attempt.answered_by(answer.state.as_deref(), &user, &organization));
    let Some((asked, code)) = asked.zip(answer.code.filter(|code| !code.is_empty())) else {
        return Ok(back.with(
            "problem",
            "That answer from GitHub is not from a connection you started. Start again.",
        ));
    };
    session.forget(SESSION_KEY);
    let app = match github_app::collect(&asked.server, &code).await {
        Ok(app) => app,
        Err(problem) => return Ok(back.with("problem", problem)),
    };
    let setup = github_connection::keep(&organization, app).await?;
    Ok(Redirect::to(setup.install_url()))
}
