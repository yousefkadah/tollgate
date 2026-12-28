use laravel::prelude::*;
use laravel::validation::ValidRequest;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::connections::{Attempt, Finished, Next};
use crate::http::handlers::integrations;
use crate::integrations::sign_in::{self, Service};
use crate::integrations::{datadog, jira};
use crate::models::{IntegrationPolicy, Organization, Provider, User};

/// Where a person's session keeps the sign-in under way.
pub const SESSION_KEY: &str = "integration_sign_in";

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
    if url.is_some_and(|url| !url.starts_with("https://")) {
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
    let site = site.flatten();
    let service = match Service::find(form.provider, site.as_deref().or(url)).await {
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
    let way = service.way(&client_id, &origin);
    let started = Attempt::begin(
        &user,
        &organization,
        service,
        client_id,
        way,
        redirect_uri,
        form.integration_id,
    );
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
        invalid!(provider => "No sign-in is under way. Connect it again.");
    };
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    if !attempt.is_from(&user, &organization) {
        invalid!(provider => "That took too long. Connect it again.");
    }
    // Their code worked once already, and the page asks them something else now.
    if attempt.question().is_some() {
        return Ok(Json(json!({ "allowed": true })));
    }
    let finished = match attempt.ask(&user, &organization).await? {
        Ok(None) => return Ok(Json(json!({ "allowed": false }))),
        Ok(Some(finished)) => finished,
        Err(problem) => {
            session.forget(SESSION_KEY);
            invalid!(provider => problem)
        }
    };
    match finished {
        Finished::Connected(_) => session.forget(SESSION_KEY),
        Finished::Asks(attempt) => session.put(SESSION_KEY, &attempt),
    }
    Ok(Json(json!({ "allowed": true })))
}

/// Gives up on a sign-in under way.
pub async fn destroy(Authenticated(_user): Authenticated<User>, session: Session) -> laravel::Result<Redirect> {
    session.forget(SESSION_KEY);
    Ok(Redirect::route(integrations::index, ()))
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
        // The page asks them.
        Ok(Finished::Asks(attempt)) => {
            session.put(SESSION_KEY, &attempt);
            back
        }
        Err(problem) => back.with("problem", problem),
    })
}

/// The sign-in that waits for `user` to say which of the places it reaches is meant.
pub async fn asking(session: &Session, user: &User) -> laravel::Result<Option<(Attempt, Organization)>> {
    let asks = |(attempt, organization): &(Attempt, Organization)| {
        attempt.question().is_some() && attempt.is_from(user, organization)
    };
    Ok(under_way(session).await?.filter(asks))
}

async fn under_way(session: &Session) -> laravel::Result<Option<(Attempt, Organization)>> {
    let Some(attempt) = session.get::<Attempt>(SESSION_KEY) else {
        return Ok(None);
    };
    let organization = Organization::find(attempt.organization_id()).await?;
    Ok(organization.map(|organization| (attempt, organization)))
}
