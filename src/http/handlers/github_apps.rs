use laravel::prelude::*;
use laravel::validation::ValidRequest;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::github_connection::{self, Attempt};
use crate::http::handlers::integrations;
use crate::integrations::github_app;
use crate::models::{IntegrationPolicy, Organization, User};

/// Where a person's session keeps the connection under way.
const SESSION_KEY: &str = "github_app";

#[laravel::input]
#[validate(authenticated)]
pub struct MakeApp {
    /// The GitHub organization that has the repositories. Left out for the person's own.
    #[validate(max_length(100))]
    owner: Option<String>,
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
    let here = format!("{}/organizations/{}", form.request().origin(), organization.id);
    let attempt = Attempt::begin(&user, &organization);
    session.put(SESSION_KEY, &attempt);
    Ok(Json(json!({
        "url": github_app::new_app_url(owner, &attempt.state),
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
        .get::<Attempt>(SESSION_KEY)
        .is_some_and(|attempt| attempt.answered_by(answer.state.as_deref(), &user, &organization));
    let Some(code) = answer.code.filter(|code| asked && !code.is_empty()) else {
        return Ok(back.with(
            "problem",
            "That answer from GitHub is not from a connection you started. Start again.",
        ));
    };
    session.forget(SESSION_KEY);
    let Some(app) = github_app::collect(&code).await? else {
        return Ok(back.with("problem", "GitHub did not hand over the app. Start again."));
    };
    let setup = github_connection::keep(&organization, app).await?;
    Ok(Redirect::to(github_app::install_url(&setup.slug)))
}
