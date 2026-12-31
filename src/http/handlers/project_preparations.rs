use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::project_suggestions::Place;
use crate::actions::{preparations, runs};
use crate::integrations::accounts;
use crate::models::{CodeHost, Organization, OrganizationPolicy, Preparation, ProjectSuggestion, User};

#[laravel::input]
#[validate(authorize(OrganizationPolicy::add_projects, route))]
pub struct Prepare {
    host: Option<CodeHost>,
    /// The account on that code host it is read through, where there are several.
    integration_id: Option<u64>,
    /// A folder's path on this computer, or the repository on its code host.
    #[validate(max_length(1024))]
    repo: Option<String>,
    /// What there is of it already, to go on from.
    suggestion_id: Option<u64>,
}

/// Has the person's own Claude Code work out how a project is checked. Nothing is added by that.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<Prepare>,
) -> laravel::Result<Redirect> {
    let again = match form.suggestion_id {
        Some(id) => {
            let open = ProjectSuggestion::id.eq(id)
                & ProjectSuggestion::organization_id.eq(organization.id)
                & ProjectSuggestion::project_id.is_null();
            match ProjectSuggestion::first_where(open).await? {
                Some(suggestion) => Some(suggestion),
                None => invalid!(claude => "It isn’t on this page any more."),
            }
        }
        None => None,
    };
    let repo = form.repo.as_deref().map(str::trim).unwrap_or_default().to_string();
    let place = match (&again, form.host) {
        (Some(suggestion), _) => match suggestion.place() {
            Some(place) => place,
            None => invalid!(claude => "Connect the account it is read through on the Integrations page first."),
        },
        (None, _) if repo.is_empty() => invalid!(claude => "Say where the project is."),
        (None, None | Some(CodeHost::Local)) => Place::Folder(repo),
        (None, Some(host)) => {
            let connected = accounts::of_organization(organization.id).await?;
            match accounts::for_repository(&connected, host, &repo, form.integration_id) {
                Ok(account) => Place::Hosted {
                    host,
                    account: account.id,
                    repo,
                },
                Err(problem) => invalid!(claude => problem),
            }
        }
    };
    // A page that is closed meanwhile takes nothing along.
    let started =
        runs::carry_out(async move { preparations::start(&organization, &user, &place, again.as_ref()).await });
    match started.await? {
        Ok(name) => Ok(Redirect::to("/projects").with(
            "status",
            format!("Claude has the task for {name}. You can close this page meanwhile."),
        )),
        Err(why) => invalid!(claude => why),
    }
}

/// Stops it, or takes one that ended off the page.
pub async fn destroy(Authenticated(user): Authenticated<User>, preparation: Preparation) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(preparation.organization_id).await?;
    user.authorize(OrganizationPolicy::add_projects, &organization).await?;
    preparations::stop(preparation).await?;
    Ok(Redirect::to("/projects"))
}
