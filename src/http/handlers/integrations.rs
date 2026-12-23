use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::solo::Source;

use crate::actions::{connections, github_connection};
use crate::integrations::reach::{self, About};
use crate::integrations::{datadog, sentry, sign_in};
use crate::models::{
    GithubAppSetup, Integration, IntegrationPolicy, Membership, Organization, OrganizationPolicy, Provider, User,
};

#[laravel::input]
#[validate(authenticated)]
pub struct SaveIntegration {
    #[validate(required)]
    organization_id: u64,
    #[validate(required)]
    provider: Provider,
    #[validate(max_length(2048))]
    url: Option<String>,
    /// Only for a GitHub Enterprise or GitLab server whose API is not at the usual path.
    #[validate(max_length(2048))]
    api_url: Option<String>,
    /// Jira Cloud signs in with an email address and an API token.
    #[validate(max_length(255))]
    email: Option<String>,
    /// A GitHub App signs in with its private key, given as the token, instead of a token.
    #[validate(max_length(32))]
    app_id: Option<String>,
    #[validate(max_length(32))]
    installation_id: Option<String>,
    /// Sentry puts the organization's slug in every path, and Bitbucket the workspace's.
    #[validate(max_length(100))]
    organization: Option<String>,
    /// Left empty to keep the stored token.
    #[validate(max_length(4096))]
    token: Option<String>,
    /// Datadog signs in with an API key, given as the token, and an application key.
    #[validate(max_length(128))]
    application_key: Option<String>,
}

pub const AZURE_DEVOPS_ADDRESS: &str = "Give your organization's address, such as https://dev.azure.com/contoso.";

/// Whether an Azure DevOps address says whose it is.
pub fn names_an_organization(url: &str) -> bool {
    let url = url.trim().trim_end_matches('/');
    url.trim_start_matches("https://")
        .split_once('/')
        .is_some_and(|(host, organization)| !host.is_empty() && !organization.is_empty())
        || url.ends_with(".visualstudio.com")
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let mut managed = Vec::new();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        if user.can(IntegrationPolicy::manage, &organization).await? {
            managed.push(organization);
        }
    }

    let mut integrations = Vec::new();
    let mut github_setups: Vec<GithubAppSetup> = Vec::new();
    // Where this person may add a project from what they just connected.
    let mut adds_projects = Vec::new();
    for organization in &managed {
        github_setups.extend(github_connection::under_way(organization).await?);
        if user.can(OrganizationPolicy::add_projects, organization).await?
            && organization.may_add_project(Source::CodeHost).await?.is_ok()
        {
            adds_projects.push(organization.id);
        }
        let rows = Integration::query()
            .filter(Integration::organization_id.eq(organization.id))
            .order_by(Integration::id.asc())
            .get()
            .await?;
        let providers: Vec<Provider> = rows.iter().map(|row| row.provider).collect();
        let uses = connections::uses(organization, &providers).await?;
        integrations.extend(rows.iter().zip(uses).map(|(row, uses)| {
            json!({
                "id": row.id,
                "organization_id": row.organization_id,
                "provider": row.provider,
                "settings": row.settings,
                "has_token": row.token.is_some(),
                "uses": uses,
            })
        }));
    }

    Ok(inertia::render(
        "Integrations/Index",
        props! {
            organizations => managed,
            integrations,
            github_setups,
            adds_projects,
            // The services Tollgate has an app with, so connecting them is one press.
            registered => sign_in::registered(),
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveIntegration>,
) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(form.organization_id).await?;
    user.authorize(IntegrationPolicy::manage, &organization).await?;

    for value in [&form.url, &form.api_url].into_iter().flatten() {
        if !value.trim().is_empty() && !value.trim().starts_with("https://") {
            laravel::validation::invalid!(url => "Use an https:// address.");
        }
    }
    // Azure DevOps has no default address: every organization has its own.
    if form.provider == Provider::AzureDevops && !form.url.as_deref().is_some_and(names_an_organization) {
        laravel::validation::invalid!(url => AZURE_DEVOPS_ADDRESS);
    }
    let cloud = |url: &Option<String>| {
        url.as_deref()
            .map(|url| url.trim().trim_end_matches('/'))
            .is_none_or(|url| url.is_empty() || url == "https://bitbucket.org")
    };
    if form.provider == Provider::Bitbucket && !cloud(&form.url) {
        laravel::validation::invalid!(url => "Tollgate supports Bitbucket Cloud only: leave the address empty.");
    }
    let named = form
        .organization
        .as_deref()
        .map(str::trim)
        .filter(|slug| !slug.is_empty());
    if form.provider == Provider::Sentry && !named.is_some_and(sentry::is_slug) {
        laravel::validation::invalid!(organization => "Give your Sentry organization's slug, such as acme.");
    }
    // Bitbucket lists repositories a workspace at a time.
    if form.provider == Provider::Bitbucket && !named.is_some_and(sentry::is_slug) {
        laravel::validation::invalid!(organization => "Give your workspace's short name, such as acme.");
    }
    let token = if form.provider == Provider::Datadog {
        let given = |value: &Option<String>| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        match (given(&form.token), given(&form.application_key)) {
            (None, None) => None,
            (Some(api_key), Some(application_key))
                if datadog::is_key(&api_key) && datadog::is_key(&application_key) =>
            {
                Some(format!("{api_key}:{application_key}"))
            }
            (Some(api_key), _) if !datadog::is_key(&api_key) => {
                laravel::validation::invalid!(token => "A Datadog API key is letters and digits.")
            }
            _ => laravel::validation::invalid!(
                application_key => "Give the application key with the API key: letters and digits."
            ),
        }
    } else {
        form.token.clone()
    };
    let token = token.filter(|token| !token.is_empty());
    let existing = Integration::query()
        .filter(Integration::organization_id.eq(organization.id))
        .filter(Integration::provider.eq(form.provider))
        .first()
        .await?;
    let mut settings = json!({
        "url": form.url,
        "api_url": form.api_url,
        "email": form.email,
        "app_id": form.app_id,
        "installation_id": form.installation_id,
        "organization": named,
    });
    if form.provider == Provider::Github {
        match (&token, &existing) {
            // An app's settings only mean something next to its key.
            (Some(token), _) if !token.contains("PRIVATE KEY") => {
                settings["app_id"] = Value::Null;
                settings["installation_id"] = Value::Null;
            }
            (None, Some(existing)) if existing.settings["app_id"].is_string() => {
                settings = existing.settings.clone();
            }
            _ => {}
        }
    }

    // A connection is kept only once its service said yes, so what worked before stays.
    let secret = token.clone().or_else(|| {
        // A sign-in isn't a token to keep: a pasted one takes its place.
        let existing = existing.as_ref().filter(|kept| !sign_in::is_one(&kept.settings))?;
        existing.token.as_ref().map(|token| token.to_string())
    });
    let Some(secret) = secret else {
        laravel::validation::invalid!(token => "Paste the token here.");
    };
    match reach::ask_with(form.provider, &settings, &secret).await {
        Ok(reach) => {
            connections::note(&mut settings, &reach);
            connections::made(&mut settings);
        }
        Err(problem) => match problem.about {
            About::Token => laravel::validation::invalid!(token => problem.says),
            About::Address => laravel::validation::invalid!(url => problem.says),
            About::Organization => laravel::validation::invalid!(organization => problem.says),
        },
    }
    if form.provider == Provider::Github && token.is_some() {
        github_connection::give_up(&organization).await?;
    }

    match existing {
        Some(mut integration) => {
            update!(integration { settings }).await?;
            if let Some(token) = &token {
                update!(integration { token: token }).await?;
            }
        }
        None => {
            create!(Integration {
                organization_id: organization.id,
                provider: form.provider,
                settings,
                token,
            })
            .await?;
        }
    }

    Ok(Redirect::back().with("status", format!("{} is connected.", form.provider.label())))
}

/// Forgets a connection and its token. Projects on that host stay, and need it again.
pub async fn destroy(Authenticated(user): Authenticated<User>, integration: Integration) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(integration.organization_id).await?;
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    let service = integration.provider.label();
    if integration.provider == Provider::Github {
        github_connection::give_up(&organization).await?;
    }
    integration.delete().await?;
    Ok(Redirect::back().with("status", format!("{service} is disconnected and its token is deleted.")))
}
