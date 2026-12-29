use laravel::prelude::*;
use laravel::validation::ValidRequest;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::slack_connection::{Attempt, Shared};
use crate::http::handlers::notifications;
use crate::integrations::secret_app::{App, Service};
use crate::models::{NotificationChannelPolicy, NotificationEvent, Organization, User};

#[laravel::input]
#[validate(authenticated)]
pub struct StartSlackSignIn {
    /// The organization that shares the channel. Left out for a channel of the person's own.
    organization_id: Option<u64>,
    /// Left empty for the name the channel has at Slack.
    #[validate(max_length(100))]
    name: Option<String>,
    #[validate(max_length(100))]
    team: Option<String>,
    #[serde(default)]
    #[validate(max_items(20))]
    events: Vec<NotificationEvent>,
}

/// What Slack adds to the address it sends the person back to.
#[laravel::query]
pub struct Answered {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// Starts connecting a channel: the page at Slack where the person chooses it.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    form: ValidRequest<StartSlackSignIn>,
) -> laravel::Result<Json<Value>> {
    let shared = match form.organization_id {
        Some(organization_id) => {
            let organization = Organization::find_or_fail(organization_id).await?;
            user.authorize(NotificationChannelPolicy::manage, &organization).await?;
            let events = NotificationEvent::shared(&form.events);
            if events.is_empty() {
                invalid!(events => "Pick at least one event.");
            }
            Some(Shared {
                organization_id,
                name: given(&form.name),
                team: given(&form.team),
                events,
            })
        }
        None => None,
    };
    let origin = form.request().origin();
    let Some(app) = App::at(Service::Slack, &origin) else {
        invalid!(slack => "Paste a channel's address instead. Slack can't send you back here.");
    };
    let url = Attempt::begin(&user, &app, &origin, shared).await?;
    Ok(Json(json!({ "url": url })))
}

/// Where Slack sends the person once they chose a channel, or didn't.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    Query(answer): Query<Answered>,
    request: Request,
) -> laravel::Result<Redirect> {
    let back = Redirect::route(notifications::index, ());
    let asked = Attempt::answered_by(answer.state.as_deref(), request.path(), &user).await?;
    let Some(attempt) = asked else {
        return Ok(back.with(
            "problem",
            "That answer is not from a connection you started. Start again.",
        ));
    };
    if let Some(organization) = attempt.organization().await? {
        user.authorize(NotificationChannelPolicy::manage, &organization).await?;
    }
    // It works once, whatever comes of it.
    Attempt::forget(&user).await?;
    let finished = match answer.code.filter(|code| !code.is_empty()) {
        Some(code) => attempt.finish(&user, &code).await?,
        None if answer.error.as_deref() == Some("access_denied") => {
            Err("Nothing was connected, because it wasn't allowed at Slack.".to_string())
        }
        None => Err("Slack didn't accept the sign-in. Connect it again.".to_string()),
    };
    Ok(match finished {
        Ok(said) => back.with("status", said),
        Err(problem) => back.with("problem", problem),
    })
}

fn given(value: &Option<String>) -> Option<String> {
    let value = value.as_deref()?.trim();
    (!value.is_empty()).then(|| value.to_string())
}
