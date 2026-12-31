use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};
use tollgate_core::solo::Source;

use crate::actions::project_suggestions::{self, Place as Repo};
use crate::actions::projects::{self, Found, NewProject, Refused, Settings};
use crate::actions::proposal_rules::Outlook;
use crate::actions::{claude_code, improvements, preparations};
use crate::integrations::code_host::browse::{self, Repository};
use crate::integrations::signals::{self, Place, SOURCES};
use crate::integrations::{Connection, accounts};
use crate::models::{
    CodeHost, Improvement, ImprovementState, Integration, IntegrationPolicy, Membership, Organization,
    OrganizationPolicy, Project, ProjectPerson, ProjectPolicy, ProjectUse, Provider, RuleLevel, RuleSet, RuleSetPolicy,
    User,
};

/// What to read on the page that adds a project.
#[laravel::query]
pub struct Look {
    #[validate(max_length(1024))]
    folder: Option<String>,
    /// The code host a repository is on: GitHub, unless it says so.
    host: Option<CodeHost>,
    /// The account there it goes through, where there are several.
    integration_id: Option<u64>,
    #[validate(max_length(255))]
    repository: Option<String>,
}

/// What someone is about to choose on a project's page.
#[laravel::query]
pub struct Choosing {
    /// The service whose places are listed.
    signals: Option<Provider>,
}

#[laravel::input]
#[validate(authorize(OrganizationPolicy::add_projects, route))]
pub struct AddProject {
    #[validate(required)]
    host: CodeHost,
    /// The account on that code host it goes through, where there are several.
    integration_id: Option<u64>,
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
    let mut all = Project::all_of(&user).await?;
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        let (projects, removed): (Vec<Project>, Vec<Project>) = all
            .extract_if(.., |project| project.organization_id == organization.id)
            .partition(|project| project.removed_at.is_none());
        let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
        let uses = ProjectUse::query()
            .filter(ProjectUse::project_id.is_in(ids.clone()) & ProjectUse::used_project_id.is_in(ids))
            .order_by(ProjectUse::id.asc())
            .get()
            .await?;
        let may_add = user.can(OrganizationPolicy::add_projects, &organization).await?;
        let folders = may_add && organization.may_add_project(Source::Folder).await?.is_ok();
        prepares |= folders;
        let (preparing, busy) = match folders {
            true => preparations::shown(&organization).await?,
            false => Default::default(),
        };
        organizations.push(json!({
            "id": organization.id,
            "name": organization.name,
            "projects": projects,
            "removed": removed,
            "accounts": of_code_hosts(&accounts::of_organization(organization.id).await?),
            "uses": uses,
            "may_link": user.can(OrganizationPolicy::propose_rules, &organization).await?,
            "may_add": may_add,
            "preparations": preparing,
            "suggestions": if folders { suggestions(&organization, &busy).await? } else { Vec::new() },
            // Whether their Claude Code can go on with one by itself.
            "claude": folders && preparations::why_not(&organization, &user).await?.is_none(),
        }));
    }
    // Whether their Claude Code has the skill that prepares projects, for whoever may add them.
    let skill = if prepares { Some(claude_code::skills()?) } else { None };
    Ok(inertia::render("Projects/Index", props! { organizations, skill }))
}

/// The projects someone's own Claude Code prepared, with everything adding one would do, but for
/// those it is `busy` with.
async fn suggestions(organization: &Organization, busy: &[u64]) -> laravel::Result<Vec<Value>> {
    let connected = accounts::of_organization(organization.id).await?;
    let mut shown = Vec::new();
    for suggestion in project_suggestions::open(organization).await? {
        if busy.contains(&suggestion.id) {
            continue;
        }
        let document = &suggestion.document;
        let on_host = suggestion
            .code_host
            .zip(suggestion.host_repo.as_deref())
            .map(|(host, repo)| places(&connected, host, repo))
            .unwrap_or_default();
        let here = suggestion
            .folder
            .as_ref()
            .map(|folder| json!({ "host": CodeHost::Local, "repo": folder, "connected": true }));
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
            "places": on_host.into_iter().chain(here).collect::<Vec<_>>(),
        }));
    }
    Ok(shown)
}

/// Where a project at `repo` on `host` could be added: once for each account it could go
/// through, which is named where there are several.
fn places(connected: &[Integration], host: CodeHost, repo: &str) -> Vec<Value> {
    let there: Vec<&Integration> = host
        .provider()
        .map(|provider| accounts::candidates(connected, provider, Some(repo)))
        .unwrap_or_default()
        .into_iter()
        .filter(|one| one.carries(one.organization_id, host, repo).is_ok())
        .collect();
    if there.is_empty() {
        return vec![json!({ "host": host, "repo": repo, "connected": false })];
    }
    let place = |one: &Integration| json!({ "host": host, "repo": repo, "connected": true, "integration_id": one.id, "account": one.called() });
    there.into_iter().map(place).collect()
}

/// The accounts on code hosts among `connected`, for a person to pick one.
pub fn of_code_hosts(connected: &[Integration]) -> Vec<Value> {
    connected
        .iter()
        .filter(|one| one.provider.is_code_host())
        .map(|one| json!({ "id": one.id, "host": one.provider, "account": one.called() }))
        .collect()
}

pub async fn create(
    user: Authenticated<User>,
    organization: Organization,
    Query(look): Query<Look>,
) -> laravel::Result<Page> {
    user.authorize(OrganizationPolicy::add_projects, &organization).await?;
    let folders = organization.may_add_project(Source::Folder).await?.is_ok();
    let connected = accounts::of_organization(organization.id).await?;
    let host = look.host.unwrap_or(CodeHost::Github);
    let mut account = look.integration_id;
    let given = |asked: &Option<String>| asked.clone().filter(|asked| !asked.trim().is_empty());
    let looked = if folders && let Some(folder) = given(&look.folder) {
        Some(projects::look(&folder).await?)
    } else if connected.iter().any(|one| Some(one.provider) == host.provider())
        && let Some(repository) = given(&look.repository)
    {
        match accounts::for_repository(&connected, host, repository.trim(), look.integration_id) {
            Ok(through) => {
                account = Some(through.id);
                Some(look_on(host, through, &repository).await)
            }
            Err(problem) => Some(Err(problem)),
        }
    } else {
        None
    };
    let (found, problem) = match looked {
        Some(Ok(found)) => (Some(found), None),
        Some(Err(problem)) => (None, Some(problem)),
        None => (None, None),
    };

    let from = connected
        .iter()
        .find(|one| Some(one.provider) == host.provider() && account.is_none_or(|id| id == one.id))
        .cloned();
    let prepared = match &found {
        Some(found) => prepared(&organization, host, look.folder.is_some(), &found.repo).await?,
        None => None,
    };
    let why_not = preparations::why_not(&organization, &user).await?;
    Ok(inertia::render(
        "Projects/Create",
        props! {
            organization => &organization,
            folders,
            folder => look.folder,
            repository => look.repository,
            host,
            integration_id => account,
            found,
            prepared,
            // Whether their own Claude Code can fill the form in.
            claude => json!({
                "may": why_not.is_none(),
                "why_not": why_not,
                "allowed": preparations::allowed(&organization).await?,
            }),
            // Said beside the field, unlike the `problem` every page shares.
            unread => problem,
            accounts => of_code_hosts(&connected),
            offered => inertia::optional(async move || offered(host, from).await),
        },
    ))
}

/// What Claude Code prepared for the repository someone is about to fill the form in for.
async fn prepared(
    organization: &Organization,
    host: CodeHost,
    in_folder: bool,
    repo: &str,
) -> laravel::Result<Option<Value>> {
    let place = match in_folder {
        true => Repo::Folder(repo.to_string()),
        // Which account it is read through makes no difference to what it is.
        false => Repo::Hosted {
            host,
            repo: repo.to_string(),
            account: 0,
        },
    };
    let prepared = project_suggestions::prepared(organization, &place.known_as().await?).await?;
    Ok(prepared.map(|suggestion| json!({ "name": suggestion.name, "ready": suggestion.proven() })))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<AddProject>,
) -> laravel::Result<Redirect> {
    let (repo, integration_id) = if form.host == CodeHost::Local {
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
        (found.repo, None)
    } else {
        let connected = accounts::of_organization(organization.id).await?;
        if !connected.iter().any(|one| Some(one.provider) == form.host.provider()) {
            invalid!(host => "Connect this code host on the Integrations page first.");
        }
        let repo = form.repo.trim().to_string();
        if !projects::hosted_repository(&repo, form.host) {
            invalid!(repo => format!("That isn't a repository's path: {}", projects::REPOSITORY_FORMS));
        }
        if !projects::is_branch(&form.branch) {
            invalid!(branch => "That isn't a branch's name.");
        }
        match accounts::for_repository(&connected, form.host, &repo, form.integration_id) {
            Ok(account) => (repo, Some(account.id)),
            Err(problem) => invalid!(host => problem),
        }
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
        integration_id,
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
pub async fn look_on(host: CodeHost, account: &Integration, repository: &str) -> Result<Found, String> {
    let looked = async {
        let connection = Connection::of(account).await?;
        projects::look_on(host, &connection, repository).await
    };
    looked.await.unwrap_or_else(|error: laravel::Error| {
        tracing::warn!(%error, "a repository on a code host could not be read");
        Err(format!(
            "{} didn't answer. Try again in a moment.",
            account.provider.label()
        ))
    })
}

/// The repositories of an account on `host` to pick from.
#[derive(Serialize)]
struct Offered {
    host: CodeHost,
    integration_id: Option<u64>,
    repositories: Vec<Repository>,
}

/// The path can always be typed instead, so a host that doesn't answer offers none.
async fn offered(host: CodeHost, account: Option<Integration>) -> laravel::Result<Offered> {
    let mut repositories = Vec::new();
    if let Some(account) = &account
        && let Ok(connection) = Connection::of(account).await
    {
        repositories = browse::repositories(&connection).await.unwrap_or_default();
        repositories.retain(|repository| projects::hosted_repository(&repository.name, host));
    }
    Ok(Offered {
        host,
        integration_id: account.map(|account| account.id),
        repositories,
    })
}

/// The project's settings, for someone who may change them, and how to remove it.
pub async fn edit(
    user: Authenticated<User>,
    project: Project,
    Query(choosing): Query<Choosing>,
) -> laravel::Result<Page> {
    user.authorize(ProjectPolicy::remove, &project).await?;
    let organization = project.load_organization().await?;
    let refusal = organization.may_add_project(project.source()).await?.err();
    // An image with the packages the project has now, for a folder Tollgate can read.
    let build = if refusal.is_none() && project.code_host == CodeHost::Local {
        projects::look(&project.repo).await?.ok().and_then(|found| found.build)
    } else {
        None
    };
    let mut there = accounts::of_organization(organization.id).await?;
    let hears = hears(&user, &project, &there).await?;
    there.retain(|one| Some(one.provider) == project.code_host.provider());
    let may_choose = user.can(IntegrationPolicy::manage, &organization).await?;
    let source = choosing.signals.filter(|source| may_choose && SOURCES.contains(source));
    Ok(inertia::render(
        "Projects/Edit",
        props! {
            project => &project,
            // The accounts on its code host, one of which its code goes through.
            accounts => of_code_hosts(&there),
            mayChooseAccount => may_choose,
            // Why it takes the command line, where it does.
            refusal => refusal.map(|refusal| refusal.to_string()),
            build,
            sees => who_sees(&user, &project).await?,
            signals => hears,
            offered => inertia::optional(async move || listed(organization.id, source).await),
        },
    ))
}

/// What the project hears from about what goes wrong in production, what is still missing
/// before anything is proposed from there, and the rules where `user` can ask for it.
async fn hears(user: &User, project: &Project, connected: &[Integration]) -> laravel::Result<Value> {
    let outlook = Outlook::of(project).await?;
    let waiting: Vec<Provider> = Improvement::query()
        .filter(Improvement::project_id.eq(project.id) & Improvement::state.eq(ImprovementState::Proposed))
        .pluck(Improvement::provider)
        .await?;
    let sources = SOURCES.map(|source| {
        let there = connected.iter().find(|one| one.provider == source);
        json!({
            "source": source,
            "connected": there.is_some(),
            "problem": there.map(|one| &one.settings["problem"]),
            "place": project.hears_from(source),
            "called": project.pagerduty_service_name.as_ref().filter(|_| source == Provider::Pagerduty),
            "rules": outlook.about(source),
            "waiting": waiting.iter().filter(|from| **from == source).count(),
        })
    });
    // Its own rules change nothing for any other project.
    let sets = RuleSet::query()
        .filter(
            RuleSet::organization_id.eq(project.organization_id)
                & (RuleSet::project_id.eq(project.id) | RuleSet::level.eq(RuleLevel::Org)),
        )
        .order_by(RuleSet::id.asc())
        .get()
        .await?;
    let mut rule_set = None;
    if let Some(set) = sets.iter().find(|set| set.project_id.is_some()).or(sets.first())
        && user.can(RuleSetPolicy::propose, set).await?
    {
        rule_set = Some(set.id);
    }
    let looked = improvements::looked(project).await;
    Ok(json!({ "sources": sources, "rule_set": rule_set, "looked": looked }))
}

/// What a service lists for the project to hear from, for a person to pick one.
#[derive(Serialize)]
struct Listed {
    source: Option<Provider>,
    places: Vec<Place>,
    problem: Option<String>,
}

async fn listed(organization_id: u64, source: Option<Provider>) -> laravel::Result<Listed> {
    let (places, problem) = match source {
        Some(source) => match signals::offered(organization_id, source).await {
            Ok((_, places)) => (places, None),
            Err(problem) => (Vec::new(), Some(problem)),
        },
        None => (Vec::new(), None),
    };
    Ok(Listed {
        source,
        places,
        problem,
    })
}

/// Everyone in its organization, and whether each sees the project.
async fn who_sees(user: &User, project: &Project) -> laravel::Result<Value> {
    let named = ProjectPerson::of(project.id).await?;
    let mut people = Vec::new();
    for membership in Membership::query()
        .filter(Membership::organization_id.eq(project.organization_id))
        .order_by(Membership::id.asc())
        .get()
        .await?
    {
        let person = User::find_or_fail(membership.user_id).await?;
        people.push(json!({
            "id": person.id,
            "name": person.name,
            "role": membership.role,
            "always": membership.role.sees_every_project(),
            "named": named.contains(&person.id),
        }));
    }
    Ok(json!({
        "limited": project.limited,
        "may_limit": user.can(ProjectPolicy::limit, project).await?,
        "people": people,
    }))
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
