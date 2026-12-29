use laravel::prelude::*;
use laravel::validation::ValidRequest;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::connections::{App, Attempt, Finished, Next, Question};
use crate::http::handlers::integrations;
use crate::integrations::sign_in::{self, Service};
use crate::integrations::{datadog, jira, sentry};
use crate::models::{IntegrationPolicy, Organization, Provider, User};

/// Where a person's session keeps the sign-in under way.
const SESSION_KEY: &str = "integration_sign_in";

#[laravel::input]
#[validate(authenticated)]
pub struct StartSignIn {
    #[validate(required)]
    organization_id: u64,
    #[validate(required)]
    provider: Provider,
    /// Azure DevOps' organization, Datadog's site, which Jira if they have several, or a server
    /// of their own.
    #[validate(max_length(2048))]
    url: Option<String>,
    /// The organization at Sentry they want, if they know it.
    #[validate(max_length(100))]
    organization: Option<String>,
    /// The ID of the app they made for Tollgate, where Tollgate has none.
    #[validate(max_length(200))]
    client_id: Option<String>,
    /// The connection this renews. Left out to connect one more account.
    integration_id: Option<u64>,
}

/// What the service adds to the address it sends the person back to.
#[laravel::query]
pub struct Answered {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// Starts connecting a service: the page there where the person allows Tollgate.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    form: ValidRequest<StartSignIn>,
) -> laravel::Result<Json<Next>> {
    let organization = Organization::find_or_fail(form.organization_id).await?;
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    let url = form.url.as_deref().map(str::trim).filter(|url| !url.is_empty());
    if form.provider != Provider::Jira && url.is_some_and(|url| !url.starts_with("https://")) {
        invalid!(url => "Use an https:// address.");
    }
    if form.provider == Provider::AzureDevops && !url.is_some_and(integrations::names_an_organization) {
        invalid!(url => integrations::AZURE_DEVOPS_ADDRESS);
    }
    if form.provider == Provider::Datadog && !url.is_none_or(datadog::signs_in_at) {
        invalid!(url => "Choose one of Datadog's sites. For any other address, use keys instead.");
    }
    let site = url.filter(|_| form.provider == Provider::Jira).map(jira::site_of);
    if site == Some(None) {
        invalid!(url => "Give your Jira's address, such as https://your-company.atlassian.net.");
    }
    let organization_there = form
        .organization
        .as_deref()
        .map(str::trim)
        .filter(|slug| form.provider == Provider::Sentry && !slug.is_empty());
    if organization_there.is_some_and(|slug| !sentry::is_slug(slug)) {
        invalid!(organization => integrations::SENTRY_ORGANIZATION);
    }
    let named = site.flatten().or(organization_there.map(String::from));
    let service = match Service::find(form.provider, url).await {
        Ok(Some(service)) => service,
        Ok(None) => invalid!(provider => format!("{} takes only a token.", form.provider.label())),
        Err(problem) => invalid!(provider => problem),
    };
    let origin = form.request().origin();
    let redirect_uri = sign_in::comes_back_to(form.provider, &origin);
    let client_id = if service.takes_apps_in() {
        match service.introduce(&redirect_uri).await {
            Ok(client_id) => client_id,
            Err(problem) => invalid!(provider => problem),
        }
    } else {
        let Some(client_id) = service.client_id(form.client_id.as_deref(), &origin) else {
            invalid!(client_id => format!("Give the ID of the app you made on {}.", form.provider.label()));
        };
        client_id
    };
    if !sign_in::is_client_id(&client_id) {
        invalid!(client_id => "That isn't an app's ID: it is letters and digits.");
    }
    let app = App {
        way: service.way(&client_id, &origin),
        client_id,
        redirect_uri,
    };
    let started = Attempt::begin(&user, &organization, service, app, named, form.integration_id);
    let (attempt, next) = match started.await {
        Ok(started) => started,
        Err(problem) => invalid!(provider => problem),
    };
    session.put(SESSION_KEY, &attempt);
    Ok(Json(next))
}

/// Asks whether the person allowed the code they were shown.
pub async fn update(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Json<Value>> {
    let Some((attempt, organization)) = under_way(&session).await? else {
        // Their code worked, and they missed that the page asks them something else now.
        if Question::open(&user).await?.is_some() {
            return Ok(Json(json!({ "allowed": true })));
        }
        invalid!(provider => "No sign-in is under way. Connect it again.");
    };
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    if !attempt.is_from(&user, &organization) {
        invalid!(provider => "That took too long. Connect it again.");
    }
    let finished = attempt.ask(&user, &organization).await?;
    if let Ok(None) = finished {
        return Ok(Json(json!({ "allowed": false })));
    }
    // A code works once, whatever comes of it.
    session.forget(SESSION_KEY);
    if let Err(problem) = finished {
        invalid!(provider => problem);
    }
    Ok(Json(json!({ "allowed": true })))
}

/// Where the service sends the person once they allowed it, or didn't.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Query(answer): Query<Answered>,
) -> laravel::Result<Redirect> {
    let back = Redirect::route(integrations::index, ());
    let asked = under_way(&session)
        .await?
        .filter(|(attempt, organization)| attempt.answered_by(answer.state.as_deref(), &user, organization));
    let Some((attempt, organization)) = asked else {
        return Ok(back.with(
            "problem",
            "That answer is not from a connection you started. Start again.",
        ));
    };
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    // It works once, whatever comes of it.
    session.forget(SESSION_KEY);
    let name = attempt.provider().label();
    let finished = match answer.code.filter(|code| !code.is_empty()) {
        Some(code) => attempt.exchange(&user, &organization, &code).await?,
        None if answer.error.as_deref() == Some("access_denied") => {
            Err(format!("Nothing was connected, because it wasn't allowed at {name}."))
        }
        None => Err(format!("{name} didn't accept the sign-in. Connect it again.")),
    };
    Ok(match finished {
        Ok(Finished::Connected(said)) => back.with("status", said),
        Ok(Finished::Asks) => back,
        Err(problem) => back.with("problem", problem),
    })
}

async fn under_way(session: &Session) -> laravel::Result<Option<(Attempt, Organization)>> {
    let Some(attempt) = session.get::<Attempt>(SESSION_KEY) else {
        return Ok(None);
    };
    let organization = Organization::find(attempt.organization_id()).await?;
    Ok(organization.map(|organization| (attempt, organization)))
}
