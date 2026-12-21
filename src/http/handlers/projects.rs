use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use tollgate_core::solo::Source;

use crate::actions::projects::{self, Found, NewProject};
use crate::integrations::{Connection, github_app};
use crate::models::{CodeHost, Integration, Organization, OrganizationPolicy, Project, Provider, User};

/// The folder to read on the page that adds a project.
#[laravel::query]
pub struct Look {
    #[validate(max_length(1024))]
    folder: Option<String>,
}

#[laravel::input]
#[validate(authorize(OrganizationPolicy::add_projects, route))]
pub struct AddProject {
    #[validate(required)]
    host: CodeHost,
    /// A folder's path on this computer, or the repository on its code host.
    #[validate(required, max_length(1024))]
    repo: String,
    #[validate(required, max_length(100))]
    name: String,
    #[validate(required, max_length(255))]
    branch: String,
    /// The command every change must pass, as one line for `sh`.
    #[validate(required, max_length(2000))]
    check: String,
    /// Patterns, one per line.
    #[validate(max_length(4000))]
    protected: Option<String>,
    #[validate(required, max_length(255))]
    image: String,
}

pub async fn create(
    user: Authenticated<User>,
    organization: Organization,
    Query(look): Query<Look>,
) -> laravel::Result<Page> {
    user.authorize(OrganizationPolicy::add_projects, &organization).await?;
    let folders = organization.may_add_project(Source::Folder).await?.is_ok();
    let (mut found, mut problem): (Option<Found>, Option<String>) = (None, None);
    if folders && let Some(folder) = look.folder.as_deref().filter(|folder| !folder.trim().is_empty()) {
        match projects::look(folder).await? {
            Ok(read) => found = Some(read),
            Err(error) => problem = Some(error),
        }
    }

    let id = organization.id;
    Ok(inertia::render(
        "Projects/Create",
        props! {
            organization => &organization,
            folders,
            folder => look.folder,
            found,
            problem,
            hosts => connected(&organization).await?,
            repositories => inertia::optional(async move || offered(id).await),
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<AddProject>,
) -> laravel::Result<Redirect> {
    let repo = if form.host == CodeHost::Local {
        if let Err(refusal) = organization.may_add_project(Source::Folder).await? {
            return Err(laravel::abort_with(403, refusal.to_string()));
        }
        let found = match projects::look(&form.repo).await? {
            Ok(found) => found,
            Err(problem) => invalid!(repo => problem),
        };
        if !projects::has_branch(&found.folder, &form.branch).await? {
            invalid!(branch => format!("The repository has no branch named {}.", form.branch));
        }
        found.folder
    } else {
        if !connected(&organization).await?.contains(&form.host) {
            invalid!(host => "Connect this code host on the Integrations page first.");
        }
        if !projects::hosted_repository(form.repo.trim(), form.host) {
            invalid!(repo => format!("That isn't a repository's path: {}", projects::REPOSITORY_FORMS));
        }
        // It becomes part of a Git command, like the path.
        if form.branch.starts_with('-')
            || form
                .branch
                .contains(|c: char| c.is_whitespace() || ":~^?*[\\".contains(c))
        {
            invalid!(branch => "That isn't a branch's name.");
        }
        form.repo.trim().to_string()
    };
    let name = form.name.trim();
    if Project::query()
        .filter(Project::organization_id.eq(organization.id) & Project::name.eq(name))
        .exists()
        .await?
    {
        invalid!(name => format!("You already have a project named {name}."));
    }
    let check = form.check.trim();
    if check.is_empty() {
        invalid!(check => "Give the command every change must pass.");
    }
    let image = match projects::pin(&form.image).await? {
        Ok(image) => image,
        Err(problem) => invalid!(image => problem),
    };
    let protected = form
        .protected
        .as_deref()
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|pattern| !pattern.is_empty())
        .map(String::from)
        .collect();

    let new = NewProject {
        name: name.to_string(),
        code_host: form.host,
        repo,
        default_branch: form.branch,
        data_class: "internal".to_string(),
        image,
        agent_command: Vec::new(),
        sentry_project: None,
    };
    let project = match projects::add_with_rules(&organization, &user, new, check, protected).await {
        // The one thing left the trust core can refuse is a pattern it can't read.
        Err(error) if error.status().as_u16() == 422 => invalid!(protected => error.to_string()),
        added => added?,
    };

    Ok(Redirect::to(format!("/runs/create?project_id={}", project.id)).with(
        "status",
        format!("{} is ready. Give its first run a task.", project.name),
    ))
}

/// The GitHub repositories to pick from. The path can always be typed instead, so a
/// GitHub that doesn't answer offers none.
async fn offered(organization_id: u64) -> laravel::Result<Vec<github_app::Repository>> {
    let connection = Connection::for_organization(organization_id, Provider::Github).await;
    Ok(match connection {
        Ok(connection) => github_app::repositories(&connection).await.unwrap_or_default(),
        Err(_) => Vec::new(),
    })
}

/// The code hosts the organization has a credential for.
async fn connected(organization: &Organization) -> laravel::Result<Vec<CodeHost>> {
    let integrations = Integration::query()
        .filter(Integration::organization_id.eq(organization.id))
        .get()
        .await?;
    Ok([
        CodeHost::Github,
        CodeHost::Gitlab,
        CodeHost::AzureDevops,
        CodeHost::Bitbucket,
    ]
    .into_iter()
    .filter(|host| integrations.iter().any(|i| Some(i.provider) == host.provider()))
    .collect())
}
