//! Adding the repositories agents work on.
//!
//! Someone alone does it in the console: Tollgate reads a folder's committed files to
//! suggest the checks, the paths to protect and an image, and pins the image by digest.
//! The project comes with a rule set of its own, in force at once as their own approval.
//! In a team, whoever runs Tollgate adds projects with `tollgate:project`.
//!
//! Changing a project follows the same rule, since the image decides what the checks run
//! in. Removing one only stops new work: its runs, rules and journal stay, so it can be
//! brought back.

use std::path::{Path, PathBuf};
use std::process::Command;

use laravel::model::{create, update};
use laravel::{db, task};
use serde::{Deserialize, Serialize};
use tollgate_core::sandbox::Image;

use crate::actions::own_computer::word;
use crate::actions::{journal, rules};
use crate::integrations::Connection;
use crate::integrations::code_host::browse;
use crate::integrations::signals::Place;
use crate::models::{
    AgentRun, CheckSpec, CodeHost, Integration, Membership, Organization, Project, ProjectPerson, Provider,
    RuleDocument, RuleLevel, RuleSet, RunStatus, User,
};
use crate::support::{docker, slug_or};

pub struct NewProject {
    pub name: String,
    pub code_host: CodeHost,
    /// The account its code goes through on its code host.
    pub integration_id: Option<u64>,
    /// A path for a local repository, otherwise the repository on its code host.
    pub repo: String,
    pub default_branch: String,
    pub data_class: String,
    /// Pinned by digest.
    pub image: String,
    pub agent_command: Vec<String>,
    pub sentry_project: Option<String>,
}

/// Adds a project and records it in the organization's journal, as `by` or, without one,
/// as whoever runs Tollgate. Callers check what they were given.
pub async fn add(organization: &Organization, new: NewProject, by: Option<&User>) -> laravel::Result<Project> {
    let project = create!(Project {
        organization_id: organization.id,
        name: new.name,
        code_host: new.code_host,
        integration_id: new.integration_id,
        repo: new.repo,
        default_branch: new.default_branch,
        data_class: new.data_class,
        image: new.image,
        agent_command: new.agent_command,
        sentry_project: new.sentry_project,
    })
    .await?;
    let account = match project.integration_id {
        Some(id) => Some(Integration::find_or_fail(id).await?.named()),
        None => None,
    };
    journal::record_organization(
        organization.id,
        "project.added",
        serde_json::json!({
            "project": {
                "id": project.id,
                "name": project.name,
                "code_host": project.code_host,
                "repo": project.repo,
                "account": account,
                "default_branch": project.default_branch,
                "data_class": project.data_class,
                "image": project.image,
            },
            "by": by.map(|user| serde_json::json!({ "id": user.id, "name": user.name })),
        }),
    )
    .await?;
    Ok(project)
}

/// Says who sees a project: everyone in its organization, or only the `people` it names
/// besides those whose role sees every project. Returns whether anything changed.
pub async fn limit(project: &mut Project, limited: bool, people: &[u64], by: &User) -> laravel::Result<bool> {
    let mut named = if limited {
        Membership::query()
            .filter(
                Membership::organization_id.eq(project.organization_id) & Membership::user_id.is_in(people.to_vec()),
            )
            .pluck(Membership::user_id)
            .await?
    } else {
        Vec::new()
    };
    named.sort_unstable();
    let mut before = ProjectPerson::of(project.id).await?;
    before.sort_unstable();
    if project.limited == limited && before == named {
        return Ok(false);
    }
    db::transaction(async |_tx| {
        ProjectPerson::query()
            .filter(ProjectPerson::project_id.eq(project.id))
            .delete()
            .await?;
        for user_id in &named {
            create!(ProjectPerson {
                project_id: project.id,
                user_id: *user_id,
            })
            .await?;
        }
        update!(project { limited }).await?;
        let known = User::query().filter(User::id.is_in(named.clone())).get().await?;
        journal::record_organization(
            project.organization_id,
            "project.people",
            serde_json::json!({
                "project": { "id": project.id, "name": project.name },
                "limited": limited,
                "people": known.iter().map(crate::actions::people::named).collect::<Vec<_>>(),
                "by": crate::actions::people::named(by),
            }),
        )
        .await?;
        Ok(true)
    })
    .await
}

/// What can change about a project. The repository can't: another one is another project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Settings {
    pub name: String,
    pub default_branch: String,
    pub data_class: String,
    /// Pinned by digest.
    pub image: String,
}

impl Settings {
    pub fn of(project: &Project) -> Settings {
        Settings {
            name: project.name.clone(),
            default_branch: project.default_branch.clone(),
            data_class: project.data_class.clone(),
            image: project.image.clone(),
        }
    }
}

/// Changes a project and records what it was before, as `by` or, without one, as whoever
/// runs Tollgate. Runs that started keep the image they started with. Callers check what
/// they were given, except for what this returns as `Err`, for whoever asked.
pub async fn change(
    project: &mut Project,
    settings: Settings,
    by: Option<&User>,
) -> laravel::Result<Result<bool, Refused>> {
    let before = Settings::of(project);
    if before == settings {
        return Ok(Ok(false));
    }
    let taken = Project::first_where(
        Project::organization_id.eq(project.organization_id)
            & Project::name.eq(&settings.name)
            & Project::id.ne(project.id),
    )
    .await?;
    if let Some(taken) = taken {
        return Ok(Err(Refused::Name(name_taken(&taken))));
    }
    if before.default_branch != settings.default_branch {
        let open = open_changes(project).await?;
        if open > 0 {
            return Ok(Err(Refused::Branch(format!(
                "{} to {}. Approve, decline or stop {} first.",
                changes(open, "still goes", "still go"),
                before.default_branch,
                if open == 1 { "it" } else { "them" },
            ))));
        }
    }
    db::transaction(async |_tx| {
        update!(project {
            name: settings.name.clone(),
            default_branch: settings.default_branch.clone(),
            data_class: settings.data_class.clone(),
            image: settings.image.clone(),
        })
        .await?;
        // The rule set it came with has its name.
        update!(RuleSet::query().filter(RuleSet::project_id.eq(project.id) & RuleSet::name.eq(&before.name)) {
            name: settings.name.clone(),
        })
        .await?;
        record(
            project,
            "project.changed",
            by,
            serde_json::json!({ "before": before, "after": settings }),
        )
        .await
    })
    .await?;
    Ok(Ok(true))
}

/// The projects whose code goes through `account`, with those someone removed.
pub async fn through(account: &Integration) -> laravel::Result<Vec<Project>> {
    Project::query()
        .filter(Project::integration_id.eq(account.id))
        .order_by(Project::id.asc())
        .get()
        .await
}

/// Sends `project`'s code through `account` from now on, or through none, and records it as
/// `by`'s doing. `before` is the account it went through until now.
pub async fn go_through(
    project: &mut Project,
    account: Option<&Integration>,
    before: Option<&Integration>,
    by: &User,
) -> laravel::Result<()> {
    update!(project {
        integration_id: account.map(|account| account.id),
        waits_on: before.filter(|_| account.is_none()).map(Integration::server),
    })
    .await?;
    let said = serde_json::json!({
        "before": { "account": before.map(Integration::named) },
        "after": { "account": account.map(Integration::named) },
    });
    record(project, "project.changed", Some(by), said).await
}

/// What a project hears from about what goes wrong in production, at each service.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signals {
    /// The project's slug.
    pub sentry: Option<String>,
    /// The service's ID.
    pub pagerduty: Option<String>,
    /// What people call it.
    pub pagerduty_name: Option<String>,
    /// The tag on the monitors.
    pub datadog: Option<String>,
}

impl Signals {
    pub fn of(project: &Project) -> Signals {
        Signals {
            sentry: project.sentry_project.clone(),
            pagerduty: project.pagerduty_service.clone(),
            pagerduty_name: project.pagerduty_service_name.clone(),
            datadog: project.datadog_monitor_tag.clone(),
        }
    }

    /// The same with `place` at `service`, or with nothing there.
    pub fn with(mut self, service: Provider, place: Option<Place>) -> Signals {
        let (id, name) = place.map(|place| (place.id, place.name)).unzip();
        match service {
            Provider::Sentry => self.sentry = id,
            Provider::Pagerduty => (self.pagerduty, self.pagerduty_name) = (id, name),
            Provider::Datadog => self.datadog = id,
            _ => {}
        }
        self
    }
}

/// Has `project` hear from `signals` and nothing else, and records it as `by`'s doing or,
/// without one, as whoever runs Tollgate did. Callers check what they were given.
pub async fn hear_from(project: &mut Project, signals: Signals, by: Option<&User>) -> laravel::Result<()> {
    let before = Signals::of(project);
    if before == signals {
        return Ok(());
    }
    db::transaction(async |_tx| {
        update!(project {
            sentry_project: signals.sentry.clone(),
            pagerduty_service: signals.pagerduty.clone(),
            pagerduty_service_name: signals.pagerduty_name.clone(),
            datadog_monitor_tag: signals.datadog.clone(),
        })
        .await?;
        let said = serde_json::json!({ "before": before, "after": signals });
        record(project, "project.changed", by, said).await
    })
    .await
}

/// Why a project can't change as asked, for the field it is about.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Name(String),
    Branch(String),
}

impl Refused {
    pub fn reason(self) -> String {
        match self {
            Refused::Name(reason) | Refused::Branch(reason) => reason,
        }
    }
}

/// Why a project can't have the name `taken` has.
pub fn name_taken(taken: &Project) -> String {
    match taken.removed_at {
        Some(_) => format!(
            "A project you removed is named {}. Bring it back on the Projects page, or choose another name.",
            taken.name
        ),
        None => format!("You already have a project named {}.", taken.name),
    }
}

/// Removes a project: nothing starts in it any more, and it leaves every list of what
/// agents may work on. `Err` says what is still under way. Callers authorize.
pub async fn remove(project: &mut Project, by: Option<&User>) -> laravel::Result<Result<(), String>> {
    if project.removed_at.is_some() {
        return Ok(Ok(()));
    }
    let open = open_changes(project).await?;
    if open > 0 {
        return Ok(Err(format!(
            "{} open in {}. Approve, decline or stop {} first.",
            changes(open, "is", "are"),
            project.name,
            if open == 1 { "it" } else { "them" },
        )));
    }
    db::transaction(async |_tx| {
        update!(project {
            removed_at: Some(laravel::now())
        })
        .await?;
        record(project, "project.removed", by, serde_json::json!({})).await
    })
    .await?;
    Ok(Ok(()))
}

/// Brings a removed project back as it was. Callers authorize.
pub async fn restore(project: &mut Project, by: Option<&User>) -> laravel::Result<()> {
    if project.removed_at.is_none() {
        return Ok(());
    }
    db::transaction(async |_tx| {
        update!(project { removed_at: None }).await?;
        record(project, "project.restored", by, serde_json::json!({})).await
    })
    .await
}

async fn record(project: &Project, kind: &str, by: Option<&User>, mut said: serde_json::Value) -> laravel::Result<()> {
    said["project"] = serde_json::json!({ "id": project.id, "name": project.name });
    said["by"] = serde_json::json!(by.map(|user| serde_json::json!({ "id": user.id, "name": user.name })));
    journal::record_organization(project.organization_id, kind, said).await?;
    Ok(())
}

/// How many of the project's runs haven't ended.
async fn open_changes(project: &Project) -> laravel::Result<u64> {
    let open = [
        RunStatus::Queued,
        RunStatus::Running,
        RunStatus::AwaitingPlan,
        RunStatus::AwaitingApproval,
    ];
    AgentRun::whole()
        .filter(AgentRun::project_id.eq(project.id) & AgentRun::status.is_in(open))
        .count()
        .await
}

fn changes(count: u64, one: &str, more: &str) -> String {
    match count {
        1 => format!("1 change {one}"),
        _ => format!("{count} changes {more}"),
    }
}

/// The rules of a project someone adds by hand: the one check its changes must pass and the
/// paths no agent may change.
pub fn rules_for(check: &str, protected: Vec<String>) -> RuleDocument {
    RuleDocument {
        protected,
        checks: vec![CheckSpec {
            name: "tests".into(),
            command: vec!["sh".into(), "-c".into(), check.into()],
        }],
        ..RuleDocument::default()
    }
}

/// [`add`]s a project with a rule set of its own, all or nothing. The rules go in force as
/// `person`'s own approval, which the trust core allows only someone alone.
pub async fn add_with_rules(
    organization: &Organization,
    person: &User,
    new: NewProject,
    document: RuleDocument,
) -> laravel::Result<Project> {
    db::transaction(async |_tx| {
        let project = add(organization, new, Some(person)).await?;
        let set = create!(RuleSet {
            organization_id: organization.id,
            level: RuleLevel::Repo,
            project_id: project.id,
            name: &project.name,
        })
        .await?;
        let version = rules::propose(&set, person, document, false).await?;
        rules::activate(version, person).await?;
        Ok(project)
    })
    .await
}

/// What a repository holds, as a start for the form.
#[derive(Debug, Serialize)]
pub struct Found {
    /// Its path on its code host, or its own folder here, which the given one may be inside.
    pub repo: String,
    pub name: String,
    pub branch: String,
    /// What it is written with, such as `node`, if a file says so.
    pub stack: Option<&'static str>,
    pub image: Option<&'static str>,
    pub check: Option<&'static str>,
    /// Only for a folder, which Docker can read the packages' list from.
    pub build: Option<Build>,
    pub protected: Vec<String>,
    pub files: usize,
    /// Whether that is all of them: a code host lists only part of a very large repository.
    pub complete: bool,
}

impl Found {
    fn of(repo: String, name: String, branch: String, files: &[&str]) -> Found {
        let stack = Stack::of(files);
        Found {
            repo,
            name,
            branch,
            stack: stack
                .map(|stack| stack.name)
                .or_else(|| files.contains(&UNGUESSED.0).then_some(UNGUESSED.1)),
            image: stack.map(|stack| stack.image),
            check: stack.map(|stack| stack.check),
            build: None,
            protected: worth_protecting(files),
            files: files.len(),
            complete: true,
        }
    }
}

/// Reads the repository `repo` names on `host`, from what the host lists of it. `Err` says
/// what is wrong, for whoever named it.
pub async fn look_on(host: CodeHost, connection: &Connection, repo: &str) -> laravel::Result<Result<Found, String>> {
    let repo = repo.trim();
    if !hosted_repository(repo, host) {
        return Ok(Err(format!(
            "That isn't a repository's path. Use {}.",
            repository_form(host)
        )));
    }
    let contents = match browse::contents(connection, repo).await? {
        Ok(contents) => contents,
        Err(problem) => return Ok(Err(problem)),
    };
    let name = contents.repo.rsplit('/').next().unwrap_or("project").to_string();
    let files: Vec<&str> = contents.files.iter().map(String::as_str).collect();
    let mut found = Found::of(contents.repo.clone(), name, contents.branch, &files);
    if !contents.complete {
        found.complete = false;
        for usual in USUAL_PLACES {
            if usual.starts_with(".github") && host != CodeHost::Github {
                continue;
            }
            if !found.protected.iter().any(|pattern| pattern == usual) {
                found.protected.push(usual.to_string());
            }
        }
    }
    Ok(Ok(found))
}

/// Reads the repository at `folder`: which branch, and the names of its committed files.
/// `Err` says what is wrong with the folder, for whoever typed it.
pub async fn look(folder: &str) -> laravel::Result<Result<Found, String>> {
    let folder = expanded(folder.trim());
    if !folder.is_absolute() {
        return Ok(Err("Give the folder's whole path, starting with / or ~/.".to_string()));
    }
    task::spawn_blocking(move || Ok(look_at(&folder))).await?
}

fn look_at(folder: &Path) -> Result<Found, String> {
    if !folder.is_dir() {
        return Err(format!("There is no folder at {}.", folder.display()));
    }
    let top = git(folder, &["rev-parse", "--show-toplevel"])
        .map_err(|error| format!("That folder isn't in a Git repository Tollgate can read: {error}"))?;
    let top = PathBuf::from(top.trim_end_matches('\n'));
    let Some(path) = top.to_str() else {
        return Err("The folder's path isn't valid UTF-8.".to_string());
    };
    let listed = git(&top, &["ls-tree", "-r", "--name-only", "-z", "HEAD"])
        .map_err(|_| "The repository has no commits yet. Tollgate works from what is committed.".to_string())?;
    let files: Vec<&str> = listed.split('\0').filter(|file| !file.is_empty()).collect();
    let name = top
        .file_name()
        .map_or_else(|| "project".to_string(), |name| name.to_string_lossy().into_owned());
    let build = Stack::of(&files).and_then(|stack| build(&top, &name, stack));
    Ok(Found {
        build,
        ..Found::of(path.to_string(), name, default_branch(&top), &files)
    })
}

/// What a file at the top of a repository says about it: an image and a command to check it
/// with, and what puts its packages in that image, as the sandbox has no network to fetch
/// them. Each was tried under the sandbox's own limits.
struct Stack {
    sign: &'static str,
    name: &'static str,
    image: &'static str,
    check: &'static str,
    packages: Option<&'static str>,
}

impl Stack {
    fn of(files: &[&str]) -> Option<&'static Stack> {
        if files.contains(&UNGUESSED.0) {
            return None;
        }
        STACKS.iter().find(|stack| files.contains(&stack.sign))
    }
}

const fn stack(
    sign: &'static str,
    name: &'static str,
    image: &'static str,
    check: &'static str,
    packages: Option<&'static str>,
) -> Stack {
    Stack {
        sign,
        name,
        image,
        check,
        packages,
    }
}

const NODE: &str = "node:24-bookworm-slim";
const PYTHON: &str = "python:3-slim-bookworm";
// Go runs the tests it builds, which `/tmp` in the sandbox doesn't allow.
const GO_TEST: &str = "GOTMPDIR=$PWD go test ./...";
const COMPOSER: &str = "WORKDIR /deps\nCOPY composer.* ./\nRUN composer install --no-scripts --no-interaction";

/// The sign and the name of an app that no official image has the tools for. A `package.json` beside
/// it is for something else, so its tests aren't the ones that count.
const UNGUESSED: (&str, &str) = ("pubspec.yaml", "flutter");

/// The first whose file is there wins, so a lock file comes before the manifest it is for.
/// Node finds packages in a folder above the project's, and PHP needs them in it.
static STACKS: [Stack; 12] = [
    stack(
        "Cargo.toml",
        "rust",
        "rust:1-slim-bookworm",
        "cargo test --offline",
        Some("WORKDIR /deps\nCOPY . .\nRUN cargo fetch"),
    ),
    stack(
        "go.mod",
        "go",
        "golang:1-bookworm",
        GO_TEST,
        Some("WORKDIR /deps\nCOPY go.* ./\nRUN go mod download"),
    ),
    stack(
        "artisan",
        "php",
        "composer:2",
        "cp -r /deps/vendor . && php artisan test",
        Some(COMPOSER),
    ),
    stack(
        "composer.json",
        "php",
        "composer:2",
        "cp -r /deps/vendor . && vendor/bin/phpunit",
        Some(COMPOSER),
    ),
    stack(
        "Gemfile",
        "ruby",
        "ruby:3-slim-bookworm",
        "bundle exec rake test",
        Some("WORKDIR /deps\nCOPY Gemfile* ./\nRUN bundle install"),
    ),
    stack(
        "requirements.txt",
        "python",
        PYTHON,
        "python -m pytest",
        Some("COPY requirements.txt /\nRUN pip install --no-cache-dir pytest -r /requirements.txt"),
    ),
    // Installing it would put a copy of the project itself in the image, and its tests
    // could then pass on that copy.
    stack("pyproject.toml", "python", PYTHON, "python -m pytest", None),
    stack(
        "pnpm-lock.yaml",
        "node",
        NODE,
        "npm test",
        Some(
            "RUN npm install --global pnpm\nWORKDIR /\nCOPY package.json pnpm-*.yaml ./\n\
             RUN pnpm install --frozen-lockfile",
        ),
    ),
    stack(
        "yarn.lock",
        "node",
        NODE,
        "yarn test",
        Some("WORKDIR /\nCOPY package.json yarn.lock ./\nRUN yarn install --frozen-lockfile"),
    ),
    stack(
        "package-lock.json",
        "node",
        NODE,
        "npm test",
        Some("WORKDIR /\nCOPY package*.json ./\nRUN npm ci"),
    ),
    stack(
        "package.json",
        "node",
        NODE,
        "npm test",
        Some("WORKDIR /\nCOPY package.json ./\nRUN npm install"),
    ),
    stack("Makefile", "make", "debian:bookworm-slim", "make test", None),
];

/// An image with the project's packages, for whoever adds it to build.
#[derive(Debug, Serialize)]
pub struct Build {
    /// What to call it.
    pub image: String,
    /// The command that builds it, for a terminal.
    pub command: String,
}

fn build(folder: &Path, name: &str, stack: &Stack) -> Option<Build> {
    let image = format!("{}-checks", slug_or(name, "project"));
    let command = format!(
        "docker build -t {image} -f - {} <<'EOF'\nFROM {}\n{}\nEOF",
        word(folder),
        stack.image,
        stack.packages?
    );
    Some(Build { image, command })
}

/// Where tests and pipelines usually are, for what a listing left out.
const USUAL_PLACES: [&str; 4] = [".github/**", "tests/**", "test/**", "**/*.test.*"];

/// Patterns for the tests and the pipelines the repository has, which an agent would
/// otherwise be able to change to make its own work pass.
fn worth_protecting(files: &[&str]) -> Vec<String> {
    let mut patterns = Vec::new();
    if files.iter().any(|file| file.starts_with(".github/")) {
        patterns.push(".github/**".to_string());
    }
    for pipeline in [".gitlab-ci.yml", "azure-pipelines.yml", "bitbucket-pipelines.yml"] {
        if files.contains(&pipeline) {
            patterns.push(pipeline.to_string());
        }
    }
    for folder in ["tests", "test", "spec", "__tests__"] {
        if files
            .iter()
            .any(|file| file.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/')))
        {
            patterns.push(format!("{folder}/**"));
        }
        if files.iter().any(|file| file.contains(&format!("/{folder}/"))) {
            patterns.push(format!("**/{folder}/**"));
        }
    }
    for (mark, pattern) in [
        (".test.", "**/*.test.*"),
        (".spec.", "**/*.spec.*"),
        ("_test.go", "**/*_test.go"),
    ] {
        let named = |file: &&str| file.rsplit('/').next().is_some_and(|name| name.contains(mark));
        if files.iter().any(named) {
            patterns.push(pattern.to_string());
        }
    }
    patterns
}

/// The branch the remote calls its default if it is here too, or else the one checked out.
fn default_branch(repo: &Path) -> String {
    let named = |args: &[&str]| git(repo, args).ok().map(|name| name.trim().to_string());
    named(&["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"])
        .and_then(|name| name.strip_prefix("origin/").map(String::from))
        .filter(|name| has_branch_at(repo, name))
        .or_else(|| named(&["symbolic-ref", "--quiet", "--short", "HEAD"]))
        .unwrap_or_else(|| "main".to_string())
}

/// Whether the repository at `folder` has the branch.
pub async fn has_branch(folder: &str, branch: &str) -> laravel::Result<bool> {
    let (folder, branch) = (PathBuf::from(folder), branch.to_string());
    task::spawn_blocking(move || Ok(has_branch_at(&folder, &branch))).await?
}

/// The branches of the repository at `folder`, the one changed last first.
pub fn branches(folder: &Path) -> laravel::Result<Vec<String>> {
    let listed = git(
        folder,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:lstrip=2)",
            "refs/heads",
        ],
    )
    .map_err(laravel::Error::msg)?;
    Ok(listed.lines().map(String::from).collect())
}

fn has_branch_at(repo: &Path, branch: &str) -> bool {
    let reference = format!("refs/heads/{branch}");
    git(repo, &["show-ref", "--verify", "--quiet", &reference]).is_ok()
}

/// Whether `name` can be a branch's: it becomes part of a Git command.
pub fn is_branch(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && !name.contains(|c: char| c.is_whitespace() || ":~^?*[\\".contains(c))
}

/// Reads the repository with Git, which runs nothing the repository could set up. The
/// error is Git's own first line.
fn git(folder: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os().filter(|(name, _)| name.to_string_lossy().starts_with("GIT_")) {
        command.env_remove(name);
    }
    let output = command
        .arg("-C")
        .arg(folder)
        .args(["-c", "core.fsmonitor=false"])
        .args(args)
        .output()
        .map_err(|error| format!("Git doesn't start: {error}"))?;
    if output.status.success() {
        String::from_utf8(output.stdout).map_err(|_| "a file's name isn't valid UTF-8".to_string())
    } else {
        let said = String::from_utf8_lossy(&output.stderr);
        Err(said.lines().next().unwrap_or("Git gave no reason").to_string())
    }
}

/// `path` with a leading `~` as the home folder.
fn expanded(path: &str) -> PathBuf {
    match (path.strip_prefix('~'), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
            PathBuf::from(home).join(rest.trim_start_matches('/'))
        }
        _ => PathBuf::from(path),
    }
}

/// `image` pinned to the digest it has now: as given if it names one, or else the one
/// Docker has here, or else the registry's. `Err` says why it can't be, for whoever typed it.
pub async fn pin(image: &str) -> laravel::Result<Result<String, String>> {
    let image = image.trim();
    if image.contains('@') {
        return Ok(match Image::pinned(image) {
            Ok(_) => Ok(image.to_string()),
            Err(error) => Err(error.to_string()),
        });
    }
    // Read as the trust core will read it, before Docker sees it.
    let pinned = |digest: &str| format!("{image}@{digest}");
    if Image::pinned(&pinned(&format!("sha256:{}", "0".repeat(64)))).is_err() {
        return Ok(Err(
            "That isn't an image's name. Use one such as node:24-bookworm-slim.".to_string(),
        ));
    }

    let here = match docker::ask(&["image", "inspect", "--format", "{{json .RepoDigests}}", image]).await {
        Ok(here) => here,
        Err(problem) => return Ok(Err(problem)),
    };
    if let Some(found) = here {
        let digests: Vec<String> = serde_json::from_str(found.trim()).unwrap_or_default();
        let digest = digests.iter().find_map(|known| {
            let (name, digest) = known.split_once('@')?;
            (name == repository(image)).then_some(digest)
        });
        return Ok(match digest {
            Some(digest) => Ok(pinned(digest)),
            None => Err(
                "Docker has this image here but no digest to pin it by. Push it to a registry, or turn on \
                 the containerd image store in Docker's settings and build it again."
                    .to_string(),
            ),
        });
    }
    let listed = match docker::ask(&["buildx", "imagetools", "inspect", image]).await {
        Ok(listed) => listed.unwrap_or_default(),
        Err(problem) => return Ok(Err(problem)),
    };
    let digest = listed
        .lines()
        .find_map(|line| line.strip_prefix("Digest:"))
        .map(|digest| pinned(digest.trim()))
        .filter(|reference| Image::pinned(reference).is_ok());
    if let Some(digest) = digest {
        return Ok(Ok(digest));
    }
    Ok(Err(match docker::unavailable().await {
        Some(problem) => format!("{problem} Tollgate asks it which version of the image to use."),
        None => format!("Neither Docker on this computer nor its registry has an image named {image}."),
    }))
}

/// The code host the clone at `folder` came from, and the repository's path there, if its
/// `origin` is on one everybody uses.
pub async fn hosted_at(folder: &str) -> laravel::Result<Option<(CodeHost, String)>> {
    let folder = PathBuf::from(folder);
    let remote = task::spawn_blocking(move || git(&folder, &["config", "--get", "remote.origin.url"]).ok()).await?;
    Ok(remote.as_deref().and_then(hosted_by))
}

/// The code host and the path a remote's address names. A sign-in in the address is dropped.
pub fn hosted_by(remote: &str) -> Option<(CodeHost, String)> {
    let (server, path) = server_and_path(remote)?;
    let parts: Vec<&str> = path.split('/').collect();
    let (host, repo) = match (server.as_str(), parts.as_slice()) {
        ("github.com", _) => (CodeHost::Github, path.to_string()),
        ("gitlab.com", _) => (CodeHost::Gitlab, path.to_string()),
        ("bitbucket.org", _) => (CodeHost::Bitbucket, path.to_string()),
        ("dev.azure.com", [_, project, "_git", name]) | ("ssh.dev.azure.com", ["v3", _, project, name]) => {
            (CodeHost::AzureDevops, format!("{project}/{name}").replace("%20", " "))
        }
        _ => return None,
    };
    hosted_repository(&repo, host).then_some((host, repo))
}

/// The server a remote's address names, and the path there.
fn server_and_path(remote: &str) -> Option<(String, &str)> {
    let address = remote.trim().trim_end_matches('/');
    let address = address.strip_suffix(".git").unwrap_or(address);
    let (server, path) = match address.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        // As `git@github.com:owner/name`.
        None => address.split_once(':')?,
    };
    let server = server.rsplit('@').next()?.split(':').next()?.to_ascii_lowercase();
    Some((server, path))
}

/// Where someone opens a request to take `branch` into `target` on the code host of `remote`, if
/// that is one everybody uses.
pub fn request_page(remote: &str, branch: &str, target: &str) -> Option<(CodeHost, String)> {
    let (host, repo) = hosted_by(remote)?;
    let (branch, target) = (in_address(branch), in_address(target));
    let page = match host {
        CodeHost::Local => return None,
        CodeHost::Github => format!("https://github.com/{repo}/compare/{target}...{branch}?expand=1"),
        CodeHost::Gitlab => format!(
            "https://gitlab.com/{repo}/-/merge_requests/new?merge_request%5Bsource_branch%5D={branch}\
             &merge_request%5Btarget_branch%5D={target}"
        ),
        CodeHost::Bitbucket => {
            format!("https://bitbucket.org/{repo}/pull-requests/new?source={branch}&dest={target}")
        }
        CodeHost::AzureDevops => {
            let (_, path) = server_and_path(remote)?;
            let organization = path.strip_prefix("v3/").unwrap_or(path).split('/').next()?;
            let (project, name) = repo.split_once('/')?;
            format!(
                "https://dev.azure.com/{}/{}/_git/{}/pullrequestcreate?sourceRef={branch}&targetRef={target}",
                in_address(organization),
                in_address(project),
                in_address(name)
            )
        }
    };
    Some((host, page))
}

/// `text` as a part of a web address. A slash stays one, as code hosts write branches.
fn in_address(text: &str) -> String {
    let mut address = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => address.push(byte.into()),
            _ => address += &format!("%{byte:02X}"),
        }
    }
    address
}

/// `image` without its tag. A colon before the last `/` is a registry's port.
fn repository(image: &str) -> &str {
    match image.rsplit_once(':') {
        Some((name, tag)) if !tag.contains('/') => name,
        _ => image,
    }
}

/// A repository path on a code host. It becomes part of the fetch URL, so each segment
/// is plain: letters, digits, `.`, `_` and `-`, never `.` or `..` alone.
pub fn hosted_repository(repo: &str, host: CodeHost) -> bool {
    let segments: Vec<&str> = repo.split('/').collect();
    // Azure DevOps project and repository names may have spaces.
    let spaces = host == CodeHost::AzureDevops;
    let plain = |segment: &&str| {
        !segment.is_empty()
            && *segment != "."
            && *segment != ".."
            && !segment.starts_with('-')
            && segment.trim() == *segment
            && segment
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') || (spaces && c == ' '))
    };
    let count_ok = match host {
        CodeHost::Gitlab => segments.len() >= 2,
        _ => segments.len() == 2,
    };
    count_ok && segments.iter().all(plain)
}

fn repository_form(host: CodeHost) -> &'static str {
    match host {
        CodeHost::Local => "a folder",
        CodeHost::Github => "owner/name",
        CodeHost::Gitlab => "group/project",
        CodeHost::AzureDevops => "project/repository",
        CodeHost::Bitbucket => "workspace/repository",
    }
}

/// What a repository path looks like on each host.
pub const REPOSITORY_FORMS: &str = "use owner/name on GitHub, group/project on GitLab, project/repository on Azure \
     DevOps, workspace/repository on Bitbucket.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_images_tag_is_not_its_registrys_port() {
        assert_eq!(repository("node:24-bookworm-slim"), "node");
        assert_eq!(repository("localhost:5000/checks"), "localhost:5000/checks");
        assert_eq!(repository("localhost:5000/checks:v1"), "localhost:5000/checks");
    }

    #[test]
    fn tests_and_pipelines_are_worth_protecting() {
        let files = [
            ".github/workflows/ci.yml",
            "src/add.ts",
            "src/add.test.ts",
            "packages/a/tests/x.ts",
            "contest/a.ts",
        ];
        assert_eq!(worth_protecting(&files), [".github/**", "**/tests/**", "**/*.test.*"]);
        assert!(worth_protecting(&["latest/a", "README.md"]).is_empty());
    }

    #[test]
    fn a_home_folder_is_spelled_out() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        assert_eq!(expanded("~/code/x"), home.join("code/x"));
        assert_eq!(expanded("~"), home);
        assert_eq!(expanded("~sam/x"), PathBuf::from("~sam/x"));
        assert_eq!(expanded("/code"), PathBuf::from("/code"));
    }

    #[test]
    fn a_remotes_address_names_its_code_host() {
        for (remote, host, repo) in [
            ("git@github.com:acme/api.git\n", CodeHost::Github, "acme/api"),
            ("https://sam:sesame@github.com/acme/api", CodeHost::Github, "acme/api"),
            ("ssh://git@github.com:22/acme/api.git", CodeHost::Github, "acme/api"),
            (
                "https://gitlab.com/acme/platform/api.git/",
                CodeHost::Gitlab,
                "acme/platform/api",
            ),
            ("git@bitbucket.org:acme/api.git", CodeHost::Bitbucket, "acme/api"),
            (
                "https://acme@dev.azure.com/acme/Shop%20Front/_git/api",
                CodeHost::AzureDevops,
                "Shop Front/api",
            ),
            (
                "git@ssh.dev.azure.com:v3/acme/shop/api",
                CodeHost::AzureDevops,
                "shop/api",
            ),
        ] {
            assert_eq!(hosted_by(remote), Some((host, repo.to_string())), "{remote}");
        }
        for elsewhere in [
            "/code/api",
            "git@github.example.com:acme/api.git",
            "https://github.com.example.com/acme/api",
            "https://github.com/acme",
            "git@github.com:../api",
        ] {
            assert_eq!(hosted_by(elsewhere), None, "{elsewhere}");
        }
    }

    #[test]
    fn a_request_is_opened_on_the_code_host_of_the_remote() {
        for (remote, page) in [
            (
                "git@github.com:acme/api.git",
                "https://github.com/acme/api/compare/main...tollgate/run-7?expand=1",
            ),
            (
                "https://sam:sesame@gitlab.com/acme/platform/api.git",
                "https://gitlab.com/acme/platform/api/-/merge_requests/new?merge_request%5Bsource_branch%5D=tollgate/run-7&merge_request%5Btarget_branch%5D=main",
            ),
            (
                "git@bitbucket.org:acme/api.git",
                "https://bitbucket.org/acme/api/pull-requests/new?source=tollgate/run-7&dest=main",
            ),
            (
                "git@ssh.dev.azure.com:v3/acme/Shop%20Front/api",
                "https://dev.azure.com/acme/Shop%20Front/_git/api/pullrequestcreate?sourceRef=tollgate/run-7&targetRef=main",
            ),
            (
                "https://acme@dev.azure.com/acme/shop/_git/api",
                "https://dev.azure.com/acme/shop/_git/api/pullrequestcreate?sourceRef=tollgate/run-7&targetRef=main",
            ),
        ] {
            let opened = request_page(remote, "tollgate/run-7", "main").map(|(_, page)| page);
            assert_eq!(opened.as_deref(), Some(page), "{remote}");
        }
        assert!(request_page("git@github.example.com:acme/api.git", "a", "b").is_none());
        // A branch's name is only a name.
        let (_, odd) = request_page("git@github.com:acme/api.git", "a?b#c&d é", "main").unwrap();
        assert_eq!(
            odd,
            "https://github.com/acme/api/compare/main...a%3Fb%23c%26d%20%C3%A9?expand=1"
        );
    }

    #[test]
    fn hosted_repositories_are_plain_paths() {
        assert!(hosted_repository("acme/api", CodeHost::Github));
        assert!(hosted_repository("acme/platform/api", CodeHost::Gitlab));
        assert!(hosted_repository("Fabrikam Fiber/web app", CodeHost::AzureDevops));
        for bad in ["Fabrikam/a/b", "Fabrikam/ web", "Fabrikam/../web", "Fabrikam"] {
            assert!(!hosted_repository(bad, CodeHost::AzureDevops), "{bad}");
        }
        for bad in [
            "acme",
            "acme/platform/api",
            "../acme/api",
            "acme/..",
            "acme/-x",
            "acme/a b",
            "acme//api",
            "/acme/api",
        ] {
            assert!(!hosted_repository(bad, CodeHost::Github), "{bad}");
        }
        assert!(!hosted_repository("group/../x", CodeHost::Gitlab));
    }
}
