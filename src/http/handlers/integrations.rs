use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::solo::Source;

use crate::actions::connections::{self, Answered, NotKept, Place, Question};
use crate::actions::github_connection;
use crate::http::handlers::people;
use crate::integrations::reach::{self, About};
use crate::integrations::{accounts, datadog, own_system, sentry, sign_in};
use crate::models::{
    Door, Integration, IntegrationPolicy, Membership, Organization, OrganizationPolicy, Project, Provider, User,
};

#[laravel::input]
#[validate(authenticated)]
pub struct SaveIntegration {
    #[validate(required)]
    organization_id: u64,
    #[validate(required)]
    provider: Provider,
    /// The connection this renews. Left out to connect one more account.
    integration_id: Option<u64>,
    /// That it may be of another account from now on, with everything that goes through it.
    other_account: Option<bool>,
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
pub const SENTRY_ORGANIZATION: &str = "Give your Sentry organization's slug, such as acme.";
pub const BITBUCKET_CLOUD: &str = "Tollgate supports Bitbucket Cloud only: leave the address empty.";
pub const SYSTEM_ADDRESS: &str = "Give the address where your system describes its API, such as https://crm.example.com/openapi.json, or of its \
     server for AI tools.";
pub const BITBUCKET_WORKSPACE: &str = "Give your workspace's short name, such as acme.";

/// Whether an Azure DevOps address says whose it is.
pub fn names_an_organization(url: &str) -> bool {
    let url = url.trim().trim_end_matches('/');
    url.trim_start_matches("https://")
        .split_once('/')
        .is_some_and(|(host, organization)| !host.is_empty() && !organization.is_empty())
        || url.ends_with(".visualstudio.com")
}

pub fn is_bitbucket_cloud(url: &str) -> bool {
    url.trim().trim_end_matches('/') == "https://bitbucket.org"
}

/// This page, at the organization something was just connected for.
pub fn back_to(organization: &Organization) -> Redirect {
    Redirect::to(format!("/integrations?organization={}", organization.id))
}

pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let origin = request.origin();
    let mut managed = Vec::new();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        if user.can(IntegrationPolicy::manage, &organization).await? {
            managed.push(organization);
        }
    }

    let mut integrations = Vec::new();
    let mut github_setups = Vec::new();
    // Where this person may add a project from what they just connected.
    let mut adds_projects = Vec::new();
    // Where this person may let people sign in with Microsoft or GitHub, and whether that is on.
    let mut sign_ins = Vec::new();
    // Whose account was disconnected, or never connected.
    let mut without_account = Vec::new();
    for organization in &managed {
        if let Some(setup) = github_connection::under_way(organization).await? {
            github_setups.push(json!({
                "id": setup.id,
                "organization_id": setup.organization_id,
                "slug": setup.slug,
                "owner": setup.owner,
                "install_url": setup.install_url(),
            }));
        }
        if user.can(OrganizationPolicy::add_projects, organization).await?
            && organization.may_add_project(Source::CodeHost).await?.is_ok()
        {
            adds_projects.push(organization.id);
        }
        if user.can(OrganizationPolicy::manage_people, organization).await? {
            for door in Door::ALL {
                if let Some(state) = people::state_of(organization, door).await? {
                    sign_ins.push(json!({ "organization_id": organization.id, "door": door, "state": state }));
                }
            }
        }
        let waiting = Project::kept()
            .filter(Project::organization_id.eq(organization.id) & Project::integration_id.is_null())
            .order_by(Project::id.asc())
            .get()
            .await?;
        without_account.extend(waiting.iter().filter_map(|project| {
            Some(json!({
                "id": project.id,
                "name": project.name,
                "organization_id": organization.id,
                "provider": project.code_host.provider()?,
                "repo": project.repo,
            }))
        }));
        let rows = accounts::of_organization(organization.id).await?;
        let uses = connections::uses(organization, &rows).await?;
        integrations.extend(rows.iter().zip(uses).map(|(row, uses)| {
            json!({
                "id": row.id,
                "organization_id": row.organization_id,
                "provider": row.provider,
                "account": row.called(),
                "settings": row.settings,
                "has_token": row.token.is_some(),
                "uses": uses,
            })
        }));
    }

    // Which of the places a sign-in reaches is meant, while they haven't said yet.
    let question = Question::open(&user)
        .await?
        .filter(|(_, organization)| managed.iter().any(|one| one.id == organization.id))
        .map(|(question, _)| question.shown());

    Ok(inertia::render(
        "Integrations/Index",
        props! {
            organizations => managed,
            integrations,
            github_setups,
            question,
            adds_projects,
            without_account,
            sign_ins,
            // The services Tollgate needs no app's ID for, so connecting them is one press,
            // and whether they send the person back or show a code.
            one_press => sign_in::one_press(&origin),
            // What to tell the others, where they ask for it.
            comes_back_to => sign_in::all_come_back_to(&origin),
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveIntegration>,
) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(form.organization_id).await?;
    user.authorize(IntegrationPolicy::manage, &organization).await?;

    let mut typed = form.url.clone();
    if form.provider == Provider::OwnSystem {
        typed = own_system::meant(typed.as_deref());
        if typed.is_none() {
            laravel::validation::invalid!(url => SYSTEM_ADDRESS);
        }
    }
    for value in [&typed, &form.api_url].into_iter().flatten() {
        if !value.trim().is_empty() && !value.trim().starts_with("https://") {
            laravel::validation::invalid!(url => "Use an https:// address.");
        }
    }
    // Azure DevOps has no default address: every organization has its own.
    if form.provider == Provider::AzureDevops && !typed.as_deref().is_some_and(names_an_organization) {
        laravel::validation::invalid!(url => AZURE_DEVOPS_ADDRESS);
    }
    let url = typed.as_deref().filter(|url| !url.trim().is_empty());
    if form.provider == Provider::Bitbucket && !url.is_none_or(is_bitbucket_cloud) {
        laravel::validation::invalid!(url => BITBUCKET_CLOUD);
    }
    let named = form
        .organization
        .as_deref()
        .map(str::trim)
        .filter(|slug| !slug.is_empty());
    if form.provider == Provider::Sentry && !named.is_some_and(sentry::is_slug) {
        laravel::validation::invalid!(organization => SENTRY_ORGANIZATION);
    }
    // Bitbucket lists repositories a workspace at a time.
    if form.provider == Provider::Bitbucket && !named.is_some_and(sentry::is_slug) {
        laravel::validation::invalid!(organization => BITBUCKET_WORKSPACE);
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
    let connected = accounts::of_organization(organization.id).await?;
    let mut there = connected.into_iter().filter(|one| one.provider == form.provider);
    let existing = match form.integration_id {
        Some(id) => {
            let Some(renewed) = there.find(|one| one.id == id) else {
                laravel::validation::invalid!(token => NotKept::Gone.says());
            };
            Some(renewed)
        }
        // Saving without a token changes the one there is.
        None if token.is_none() || !form.provider.is_code_host() => there.next().filter(|_| there.next().is_none()),
        None => None,
    };
    let mut settings = json!({
        "url": typed,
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
    let place = match &existing {
        Some(renewed) => Place::Of {
            id: renewed.id,
            any_account: form.other_account.unwrap_or(false),
        },
        None => Place::New,
    };
    let new = Answered {
        provider: form.provider,
        settings,
        token: secret,
    };
    let kept = match connections::keep(&organization, &user, new, place).await? {
        Ok(kept) => kept,
        Err(refused @ NotKept::AnotherAccount { .. }) => {
            laravel::validation::invalid!(other_account => refused.says())
        }
        Err(refused) => laravel::validation::invalid!(token => refused.says()),
    };
    if form.provider == Provider::Github && token.is_some() {
        github_connection::give_up_for(&kept.integration).await?;
    }
    Ok(Redirect::back().with("status", kept.says()))
}

/// Forgets a connection and its token. Projects that went through it stay, and need an
/// account again.
pub async fn destroy(Authenticated(user): Authenticated<User>, integration: Integration) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(integration.organization_id).await?;
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    let service = integration.provider.label();
    if integration.provider == Provider::Github {
        github_connection::give_up_for(&integration).await?;
    }
    let others = accounts::of_organization(organization.id).await?;
    let one_of_several = others.iter().filter(|one| one.provider == integration.provider).count() > 1;
    let named = match integration.called().filter(|_| one_of_several) {
        Some(account) => format!("{account}'s {service}"),
        None => service.to_string(),
    };
    connections::disconnect(integration, &user).await?;
    Ok(Redirect::back().with("status", format!("{named} is disconnected and its token is deleted.")))
}
