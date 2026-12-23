use laravel::db;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::projects as actions;
use crate::http::handlers::projects::{self, look_on};
use crate::integrations::accounts;
use crate::models::{IntegrationPolicy, Project, User, project::REMOVED};

#[laravel::input]
#[validate(authenticated)]
pub struct ChooseAccount {
    #[validate(required)]
    integration_id: u64,
}

/// Sends a project's code through another account on its code host, once that account shows
/// it can read the repository.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut project: Project,
    Valid(form): Valid<ChooseAccount>,
) -> laravel::Result<Redirect> {
    let organization = project.load_organization().await?;
    user.authorize(IntegrationPolicy::manage, &organization).await?;
    if project.removed_at.is_some() {
        return Err(laravel::abort_with(409, REMOVED));
    }
    let connected = accounts::of_organization(organization.id).await?;
    let account = accounts::for_repository(&connected, project.code_host, &project.repo, Some(form.integration_id));
    let account = match account {
        Ok(account) => account,
        Err(problem) => invalid!(integration_id => problem),
    };
    let back = redirect!(projects::edit, &project);
    if project.integration_id == Some(account.id) {
        return Ok(back.with("status", "Nothing changed: it goes through that account already."));
    }
    if let Err(problem) = look_on(project.code_host, account, &project.repo).await {
        invalid!(integration_id => format!("{} can't use it. {problem}", account.named()));
    }
    let before = connected.iter().find(|one| Some(one.id) == project.integration_id);
    db::transaction(async |_tx| actions::go_through(&mut project, Some(account), before, &user).await).await?;
    Ok(back.with(
        "status",
        format!(
            "{} now goes through {} on {}.",
            project.name,
            account.named(),
            account.provider.label()
        ),
    ))
}
