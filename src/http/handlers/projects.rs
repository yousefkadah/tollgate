use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};
use tollgate_core::solo::Source;

use crate::actions::project_suggestions;
use crate::actions::projects::{self, Found, NewProject, Refused, Settings};
use crate::integrations::Connection;
use crate::integrations::code_host::browse::{self, Repository};
use crate::models::{
    CodeHost, Integration, Membership, Organization, OrganizationPolicy, Project, ProjectPolicy, ProjectUse, User,
};

/// What to read on the page that adds a project.
#[laravel::query]
pub struct Look {
    #[validate(max_length(1024))]
    folder: Option<String>,
    /// The code host a repository is on: GitHub, unless it says so.
    host: Option<CodeHost>,
    #[validate(max_length(255))]
    repository: Option<String>,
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

#[laravel::input]
#[validate(authorize(ProjectPolicy::change, route))]
pub struct ChangeProject {
    #[validate(required, max_length(100))]
    name: String,
    #[validate(required, max_length(255))]
    branch: String,
    #[validate(required, max_length(255))]
    image: String,
}

/// Every project of the person's organizations, and which uses which.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let mut organizations = Vec::new();
    let mut prepares = false;
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        let projects = Project::query()
            .filter(Project::organization_id.eq(organization.id))
            .order_by(Project::name.asc())
            .get()
            .await?;
        let (projects, removed): (Vec<Project>, Vec<Project>) =
            projects.into_iter().partition(|project| project.removed_at.is_none());
        let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
        let uses = ProjectUse::query()
            .filter(ProjectUse::project_id.is_in(ids.clone()) & ProjectUse::used_project_id.is_in(ids))
            .order_by(ProjectUse::id.asc())
            .get()
            .await?;
        let may_add = user.can(OrganizationPolicy::add_projects, &organization).await?;
        let folders = may_add && organization.may_add_project(Source::Folder).await?.is_ok();
        prepares |= folders;
        organizations.push(json!({
            "id": organization.id,
            "name": organization.name,
            "projects": projects,
            "removed": removed,
            "uses": uses,
            "may_link": user.can(OrganizationPolicy::propose_rules, &organization).await?,
            "may_add": may_add,
            "suggestions": if folders { suggestions(&organization).await? } else { Vec::new() },
        }));
    }
    // Whether their Claude Code has the skill that prepares projects, for whoever may add them.
    let skill = if prepares {
        Some(project_suggestions::skill_standing()?)
    } else {
        None
    };
    Ok(inertia::render("Projects/Index", props! { organizations, skill }))
}

/// The projects someone's own Claude Code prepared, with everything adding one would do.
async fn suggestions(organization: &Organization) -> laravel::Result<Vec<Value>> {
    let hosts = connected(organization).await?;
    let mut shown = Vec::new();
    for suggestion in project_suggestions::open(organization).await? {
        let document = &suggestion.document;
        let on_host = suggestion
            .code_host
            .zip(suggestion.host_repo.as_deref())
            .map(|(host, repo)| json!({ "host": host, "repo": repo, "connected": hosts.contains(&host) }));
        let here = json!({ "host": CodeHost::Local, "repo": suggestion.folder, "connected": true });
        shown.push(json!({
            "id": suggestion.id,
            "folder": suggestion.folder,
            "name": suggestion.name,
            "about": suggestion.about,
            "why_here": suggestion.why_here,
            "branch": suggestion.branch,
            "dockerfile": suggestion.dockerfile,
            "image": suggestion.image,
            // Each is one line for `sh`, as its file gave it.
            "checks": document.checks.iter().map(|check| json!({
                "name": check.name,
                "command": check.command.last(),
            })).collect::<Vec<_>>(),
            "services": document.services.iter().map(|service| {
                service.image.split('@').next().unwrap_or(&service.image)
            }).collect::<Vec<_>>(),
            "protected": document.protected,
            "sensitive": document.review.as_ref().map(|review| review.sensitive.clone()).unwrap_or_default(),
            "wait_for": document.request.as_ref().map(|request| request.checks.clone()).unwrap_or_default(),
            "watch_out": suggestion.watch_out,
            "uses": suggestion.uses,
            "trial": suggestion.trial,
            "doing": suggestion.under_way(),
            "proven": suggestion.proven(),
            "seen": suggestion.fingerprint()?,
            "places": on_host.into_iter().chain([here]).collect::<Vec<_>>(),
        }));
    }
    Ok(shown)
}

pub async fn create(
    user: Authenticated<User>,
    organization: Organization,
    Query(look): Query<Look>,
) -> laravel::Result<Page> {
    user.authorize(OrganizationPolicy::add_projects, &organization).await?;
    let folders = organization.may_add_project(Source::Folder).await?.is_ok();
    let hosts = connected(&organization).await?;
    let host = look.host.unwrap_or(CodeHost::Github);
    let given = |asked: &Option<String>| asked.clone().filter(|asked| !asked.trim().is_empty());
    let looked = if folders && let Some(folder) = given(&look.folder) {
        Some(projects::look(&folder).await?)
    } else if hosts.contains(&host)
        && let Some(repository) = given(&look.repository)
    {
        Some(look_on(organization.id, host, &repository).await)
    } else {
        None
    };
    let (found, problem) = match looked {
        Some(Ok(found)) => (Some(found), None),
        Some(Err(problem)) => (None, Some(problem)),
        None => (None, None),
    };

    let id = organization.id;
    Ok(inertia::render(
        "Projects/Create",
        props! {
            organization => &organization,
            folders,
            folder => look.folder,
            repository => look.repository,
            host,
            found,
            // Said beside the field, unlike the `problem` every page shares.
            unread => problem,
            hosts,
            offered => inertia::optional(async move || offered(id, host).await),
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
        if !projects::has_branch(&found.repo, &form.branch).await? {
            invalid!(branch => format!("The repository has no branch named {}.", form.branch));
        }
        found.repo
    } else {
        if !connected(&organization).await?.contains(&form.host) {
            invalid!(host => "Connect this code host on the Integrations page first.");
        }
        if !projects::hosted_repository(form.repo.trim(), form.host) {
            invalid!(repo => format!("That isn't a repository's path: {}", projects::REPOSITORY_FORMS));
        }
        if !projects::is_branch(&form.branch) {
            invalid!(branch => "That isn't a branch's name.");
        }
        form.repo.trim().to_string()
    };
    let name = form.name.trim();
    let taken = Project::first_where(Project::organization_id.eq(organization.id) & Project::name.eq(name)).await?;
    if let Some(taken) = taken {
        invalid!(name => projects::name_taken(&taken));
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
    let project = match projects::add_with_rules(&organization, &user, new, projects::rules_for(check, protected)).await
    {
        // The one thing left the trust core can refuse is a pattern it can't read.
        Err(error) if error.status().as_u16() == 422 => invalid!(protected => error.to_string()),
        added => added?,
    };

    let others = Project::kept()
        .filter(Project::organization_id.eq(project.organization_id) & Project::id.ne(project.id))
        .exists()
        .await?;
    if others {
        return Ok(Redirect::to("/projects").with(
            "status",
            format!(
                "{} is ready. If it uses another project, or another uses it, link them here.",
                project.name
            ),
        ));
    }
    Ok(Redirect::to(format!("/runs/create?project_id={}", project.id)).with(
        "status",
        format!("{} is ready. Give its first run a task.", project.name),
    ))
}

/// Reads a repository on its code host. One that doesn't answer is a problem like any
/// other, so the page still opens.
async fn look_on(organization_id: u64, host: CodeHost, repository: &str) -> Result<Found, String> {
    let Some(provider) = host.provider() else {
        return Err("That isn't a code host.".to_string());
    };
    let looked = async {
        let connection = Connection::for_organization(organization_id, provider).await?;
        projects::look_on(host, &connection, repository).await
    };
    looked.await.unwrap_or_else(|error: laravel::Error| {
        tracing::warn!(%error, "a repository on a code host could not be read");
        Err(format!("{} didn't answer. Try again in a moment.", provider.label()))
    })
}

/// The repositories on `host` to pick from.
#[derive(Serialize)]
struct Offered {
    host: CodeHost,
    repositories: Vec<Repository>,
}

/// The path can always be typed instead, so a host that doesn't answer offers none.
async fn offered(organization_id: u64, host: CodeHost) -> laravel::Result<Offered> {
    let mut repositories = Vec::new();
    if let Some(provider) = host.provider()
        && let Ok(connection) = Connection::for_organization(organization_id, provider).await
    {
        repositories = browse::repositories(&connection).await.unwrap_or_default();
        repositories.retain(|repository| projects::hosted_repository(&repository.name, host));
    }
    Ok(Offered { host, repositories })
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

/// The project's settings, for someone who may change them, and how to remove it.
pub async fn edit(user: Authenticated<User>, project: Project) -> laravel::Result<Page> {
    user.authorize(ProjectPolicy::remove, &project).await?;
    let organization = project.load_organization().await?;
    let refusal = organization.may_add_project(project.source()).await?.err();
    // An image with the packages the project has now, for a folder Tollgate can read.
    let build = if refusal.is_none() && project.code_host == CodeHost::Local {
        projects::look(&project.repo).await?.ok().and_then(|found| found.build)
    } else {
        None
    };
    Ok(inertia::render(
        "Projects/Edit",
        props! {
            project,
            // Why it takes the command line, where it does.
            refusal => refusal.map(|refusal| refusal.to_string()),
            build,
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut project: Project,
    Valid(form): Valid<ChangeProject>,
) -> laravel::Result<Redirect> {
    let branch = form.branch.trim();
    if !projects::is_branch(branch) {
        invalid!(branch => "That isn't a branch's name.");
    }
    if project.code_host == CodeHost::Local
        && branch != project.default_branch
        && !projects::has_branch(&project.repo, branch).await?
    {
        invalid!(branch => format!("The repository has no branch named {branch}."));
    }
    let image = match projects::pin(&form.image).await? {
        Ok(image) => image,
        Err(problem) => invalid!(image => problem),
    };
    let settings = Settings {
        name: form.name.trim().to_string(),
        default_branch: branch.to_string(),
        image,
        ..Settings::of(&project)
    };
    let changed = match projects::change(&mut project, settings, Some(&user)).await? {
        Ok(changed) => changed,
        Err(Refused::Name(reason)) => invalid!(name => reason),
        Err(Refused::Branch(reason)) => invalid!(branch => reason),
    };
    let said = match changed {
        true => format!(
            "{} is changed. Its next runs use what you set; those under way keep their image.",
            project.name
        ),
        false => "Nothing changed: it was set to that already.".to_string(),
    };
    Ok(redirect!(edit, &project).with("status", said))
}

/// Removes the project from everything agents may work on. It can be brought back.
pub async fn destroy(Authenticated(user): Authenticated<User>, mut project: Project) -> laravel::Result<Redirect> {
    user.authorize(ProjectPolicy::remove, &project).await?;
    if let Err(problem) = projects::remove(&mut project, Some(&user)).await? {
        return Err(laravel::abort_with(409, problem));
    }
    Ok(Redirect::to("/projects").with(
        "status",
        format!(
            "{} is removed. Its runs and records stay, and you can bring it back here.",
            project.name
        ),
    ))
}
