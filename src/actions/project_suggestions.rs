//! Projects the owner's own Claude Code prepared, for them to read and add.
//!
//! Claude Code reads a person's repositories and writes down what Tollgate needs to know about
//! each: in their terminal, with the skill in `skills/add-to-tollgate` that hands it to
//! `tollgate:suggest-projects`, or by itself after a press on the page (`preparations`).
//! Tollgate takes that, builds the image from the committed files, and tries the checks in the sandbox: on
//! the branch as it is, where they must pass, and with every file an agent may change
//! broken, which at least one of them must notice.
//!
//! What an agent wrote adds nothing. A person reads it on the Projects page and adds it,
//! under the same rule as any project they add there, exactly as it was when they read it.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::process::Process;
use laravel::task;
use laravel::time::ToSpan;
use serde::Deserialize;
use serde_json::{Value, json};
use tollgate_core::review::MAX_ANSWER;
use tollgate_core::sandbox::{Exit, Image, Stop};
use tollgate_core::seal::Seal;
use tollgate_core::ticket;
use tollgate_core::verify::{self, RequiredCheck};
use tollgate_core::{patch::Patch, solo::Source};

use crate::actions::projects::{self, NewProject};
use crate::actions::{rules, runs};
use crate::integrations::{Connection, accounts, code_host, repository};
use crate::models::{
    CameTo, CheckSpec, CodeHost, Integration, Organization, Project, ProjectSuggestion, ProjectUse, RequestDocument,
    ReviewDocument, RuleDocument, ServiceSpec, SuggestedUse, Trial, TrialStep, TriedCheck, User,
};
use crate::support::slug_or;

/// The most projects one file may suggest.
const MOST: usize = 20;

/// The most links to other repositories named for one project.
const SUBMODULES_SHOWN: usize = 20;

/// The longest an image may take to build: a large project has many packages to fetch.
const BUILD_MINUTES: i64 = 30;

/// The least time a check gets on broken code. It gets twice what the slowest one took if
/// that is longer.
const ON_BROKEN_CODE: Duration = Duration::from_secs(120);

/// What the skill's file holds.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    projects: Vec<Suggested>,
}

/// One project as Claude Code wrote it down.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suggested {
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    pub name: String,
    about: String,
    #[serde(default)]
    why_here: Option<String>,
    branch: String,
    #[serde(default)]
    dockerfile: Option<String>,
    /// A ready image, when the project needs no packages.
    #[serde(default)]
    image: Option<String>,
    checks: Vec<SuggestedCheck>,
    #[serde(default)]
    services: Vec<ServiceSpec>,
    #[serde(default)]
    protected: Vec<String>,
    #[serde(default)]
    sensitive: Vec<String>,
    #[serde(default)]
    wait_for: Vec<String>,
    #[serde(default)]
    watch_out: Vec<String>,
    #[serde(default)]
    uses: Vec<SuggestedUse>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SuggestedCheck {
    name: String,
    /// One line for `sh`.
    command: String,
}

/// Reads the skill's file. `Err` says what is wrong with it, for whoever wrote it.
pub fn read(text: &str) -> Result<Vec<Suggested>, String> {
    let file: File = serde_json::from_str(text).map_err(|error| format!("The file can't be read: {error}"))?;
    if file.projects.is_empty() || file.projects.len() > MOST {
        return Err(format!("Give between 1 and {MOST} projects."));
    }
    let mut names = BTreeSet::new();
    for project in &file.projects {
        project.check().map_err(|wrong| format!("{}: {wrong}", project.name))?;
        if project.folder.is_none() {
            return Err(format!("{}: give its folder.", project.name));
        }
        if !names.insert(&project.name) {
            return Err(format!("Two projects are named {}.", project.name));
        }
    }
    Ok(file.projects)
}

/// Reads the one project in an answer of Claude Code, which may say more around it. Tollgate
/// knows what it is called and where it is. `Err` says what is wrong with it, for Claude Code.
pub fn read_answer(answer: &str, name: &str) -> Result<Suggested, String> {
    if answer.len() > MAX_ANSWER {
        return Err(format!("It is longer than {} KiB.", MAX_ANSWER / 1024));
    }
    let begins = answer.match_indices("\"projects\"").find_map(|(at, _)| {
        let before = answer[..at].trim_end();
        before.ends_with('{').then(|| before.len() - 1)
    });
    let Some(begins) = begins else {
        return Err("There is no JSON object with \"projects\" in it.".to_string());
    };
    let mut objects = serde_json::Deserializer::from_str(&answer[begins..]).into_iter::<File>();
    let mut file = match objects.next() {
        Some(Ok(file)) => file,
        Some(Err(error)) => return Err(format!("The JSON can't be read: {error}")),
        None => return Err("The JSON is empty.".to_string()),
    };
    let (Some(mut project), true) = (file.projects.pop(), file.projects.is_empty()) else {
        return Err("Give exactly one project.".to_string());
    };
    project.name = name.to_string();
    project.check()?;
    Ok(project)
}

/// Where the code of a project is that someone wants to add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// In a folder on this computer.
    Folder(String),
    /// On a code host, read through the account with this ID.
    Hosted { host: CodeHost, repo: String, account: u64 },
}

impl Place {
    /// How Git gets at the code for `organization`. `Err` says why it can't, for people to read.
    pub async fn origin(&self, organization_id: u64) -> laravel::Result<Result<Origin, String>> {
        let (host, repo, account) = match self {
            Place::Folder(folder) => return Ok(Ok(Origin::Folder(PathBuf::from(folder)))),
            Place::Hosted { host, repo, account } => (host, repo, account),
        };
        let ours = Integration::id.eq(*account) & Integration::organization_id.eq(organization_id);
        let Some(account) = Integration::first_where(ours).await? else {
            return Ok(Err(
                "The account it is read through isn't connected any more. Connect it again on the Integrations page."
                    .to_string(),
            ));
        };
        if account.carries(organization_id, *host, repo).is_err() {
            return Ok(Err(format!("{} doesn't reach {repo}.", account.named())));
        }
        let connection = Connection::of(&account).await?;
        Ok(Ok(Origin::Remote {
            url: code_host::repository_url(&connection, repo),
            authorization: connection.git_authorization(),
            protocols: runs::settings().git_protocols.clone(),
        }))
    }

    /// What it is known by here and on its code host.
    pub async fn known_as(&self) -> laravel::Result<KnownAs> {
        Ok(match self {
            Place::Folder(folder) => KnownAs {
                hosted: projects::hosted_at(folder).await?,
                folder: Some(folder.clone()),
            },
            Place::Hosted { host, repo, .. } => KnownAs {
                folder: None,
                hosted: Some((*host, repo.clone())),
            },
        })
    }
}

/// How Git gets at the code of a [`Place`].
pub enum Origin {
    Folder(PathBuf),
    Remote {
        url: String,
        authorization: Option<String>,
        protocols: String,
    },
}

impl Origin {
    pub fn branches(&self) -> laravel::Result<Vec<String>> {
        match self {
            Origin::Folder(folder) => projects::branches(folder),
            Origin::Remote {
                url,
                authorization,
                protocols,
            } => repository::branches(url, authorization.as_deref(), protocols),
        }
    }

    /// Seals what is committed on `branch` into `sealed`, inside the folder `dir`.
    pub fn seal(&self, branch: &str, dir: &Path, sealed: &Path) -> laravel::Result<Seal> {
        match self {
            Origin::Folder(folder) => Ok(Seal::create(folder, &format!("refs/heads/{branch}"), &[], sealed)?),
            Origin::Remote {
                url,
                authorization,
                protocols,
            } => {
                let origin = dir.join("origin.git");
                let tip = repository::fetch_branch(&origin, url, branch, authorization.as_deref(), protocols)?;
                let seal = Seal::create(&origin, &tip, &[], sealed);
                runs::remove(&origin)?;
                Ok(seal?)
            }
        }
    }
}

/// The names of one repository: its folder here, and its path on its code host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownAs {
    pub folder: Option<String>,
    pub hosted: Option<(CodeHost, String)>,
}

impl KnownAs {
    /// Whether `other` is the same one. Two folders are two, wherever they came from.
    pub fn is(&self, other: &KnownAs) -> bool {
        match (&self.folder, &other.folder) {
            (Some(one), Some(another)) => one == another,
            _ => self.hosted.is_some() && self.hosted == other.hosted,
        }
    }
}

impl ProjectSuggestion {
    pub fn known_as(&self) -> KnownAs {
        KnownAs {
            folder: self.folder.clone(),
            hosted: self.code_host.zip(self.host_repo.clone()),
        }
    }

    /// Where its code is. `None` once the account it was read through is gone.
    pub fn place(&self) -> Option<Place> {
        if let Some(folder) = &self.folder {
            return Some(Place::Folder(folder.clone()));
        }
        Some(Place::Hosted {
            host: self.code_host?,
            repo: self.host_repo.clone()?,
            account: self.integration_id?,
        })
    }
}

impl Suggested {
    /// The folder its file names.
    pub fn place(&self) -> Place {
        Place::Folder(self.folder.clone().unwrap_or_default())
    }

    fn check(&self) -> Result<(), String> {
        plain("name", &self.name, 100)?;
        plain("about", &self.about, 500)?;
        plain("branch", &self.branch, 255)?;
        if self.checks.is_empty() {
            return Err("it has no checks, so nothing would be proven about a change.".to_string());
        }
        for check in &self.checks {
            plain("a check's name", &check.name, 100)?;
            plain("a check's command", &check.command, 2000)?;
            if RequiredCheck::new(&check.name, &["sh"]).is_err() {
                return Err(format!(
                    "the check {:?} needs a name in lower case without spaces, such as unit-tests.",
                    check.name
                ));
            }
        }
        for text in self.why_here.iter().chain(&self.watch_out) {
            plain("why_here and watch_out", text, 500)?;
        }
        for used in &self.uses {
            plain("uses", &used.project, 100)?;
            if let Some(how) = &used.how {
                plain("uses", how, 200)?;
            }
        }
        for pattern in self.protected.iter().chain(&self.sensitive).chain(&self.wait_for) {
            plain("a pattern", pattern, 500)?;
        }
        if self.watch_out.len() > 10 {
            return Err("watch_out has more than 10 entries. Keep what matters most.".to_string());
        }
        if self.dockerfile.is_some() == self.image.is_some() {
            return Err("give either dockerfile or image.".to_string());
        }
        if let Some(dockerfile) = &self.dockerfile
            && (dockerfile.len() > 20_000 || dockerfile.lines().any(|line| !is_plain(line)))
        {
            return Err("dockerfile is too long or has hidden characters.".to_string());
        }
        Ok(())
    }

    fn document(&self, services: Vec<ServiceSpec>) -> RuleDocument {
        RuleDocument {
            protected: self.protected.clone(),
            checks: self
                .checks
                .iter()
                .map(|check| CheckSpec {
                    name: check.name.clone(),
                    command: vec!["sh".into(), "-c".into(), check.command.clone()],
                })
                .collect(),
            services,
            review: (!self.sensitive.is_empty()).then(|| ReviewDocument {
                sensitive: self.sensitive.clone(),
                ..ReviewDocument::default()
            }),
            request: (!self.wait_for.is_empty()).then(|| RequestDocument {
                checks: self.wait_for.clone(),
                ..RequestDocument::default()
            }),
            ..RuleDocument::default()
        }
    }
}

/// Fails unless `text` is one line with nothing in it a reader wouldn't see.
fn plain(what: &str, text: &str, longest: usize) -> Result<(), String> {
    if text.trim().is_empty() {
        Err(format!("{what} can't be empty."))
    } else if text.chars().count() > longest {
        Err(format!("{what} is longer than {longest} characters."))
    } else if !is_plain(text) {
        Err(format!("{what} has to be one line with no hidden characters."))
    } else {
        Ok(())
    }
}

fn is_plain(line: &str) -> bool {
    !ticket::inspect(line).has_hidden() && !line.chars().any(|c| c.is_control() && c != '\t')
}

/// Keeps `suggested`, whose code is at `place`, for the organization's owner to read, instead of
/// what was suggested for the same code before, and as far up as that was unless `position` says
/// otherwise. `Err` says why it can't be a project, for whoever suggested it.
pub async fn keep(
    organization: &Organization,
    place: Place,
    position: Option<usize>,
    suggested: Suggested,
) -> laravel::Result<Result<ProjectSuggestion, String>> {
    let place = match place {
        Place::Folder(folder) => match projects::look(&folder).await? {
            Ok(found) => Place::Folder(found.repo),
            Err(problem) => return Ok(Err(problem)),
        },
        hosted @ Place::Hosted { .. } => hosted,
    };
    let origin = match place.origin(organization.id).await? {
        Ok(origin) => origin,
        Err(problem) => return Ok(Err(problem)),
    };
    let branches = task::spawn_blocking(move || origin.branches()).await??;
    if !projects::is_branch(&suggested.branch) || !branches.contains(&suggested.branch) {
        return Ok(Err(match place {
            Place::Folder(_) => format!("This clone has no branch named {}.", suggested.branch),
            Place::Hosted { .. } => format!("The repository has no branch named {}.", suggested.branch),
        }));
    }
    let known_as = place.known_as().await?;
    if let Some(project) = already(organization, &known_as).await? {
        return Ok(Err(match project.removed_at {
            Some(_) => projects::name_taken(&project),
            None => format!(
                "It is a project already, named {}. Change it on its own page.",
                project.name
            ),
        }));
    }
    let named = Project::organization_id.eq(organization.id) & Project::name.eq(&suggested.name);
    if let Some(taken) = Project::first_where(named).await? {
        return Ok(Err(projects::name_taken(&taken)));
    }

    let mut services = suggested.services.clone();
    for service in &mut services {
        service.image = match projects::pin(&service.image).await? {
            Ok(image) => image,
            Err(problem) => return Ok(Err(format!("The service {}: {problem}", service.name))),
        };
    }
    let document = suggested.document(services);
    if let Err(error) = rules::with(organization.id, &suggested.name, &document).await {
        return if error.status().as_u16() == 422 {
            Ok(Err(error.to_string()))
        } else {
            Err(error)
        };
    }
    let image = match &suggested.image {
        Some(image) => match projects::pin(image).await? {
            Ok(image) => Some(image),
            Err(problem) => return Ok(Err(problem)),
        },
        None => None,
    };

    let (code_host, host_repo) = known_as.hosted.clone().unzip();
    let integration_id = match place {
        Place::Folder(_) => None,
        Place::Hosted { account, .. } => Some(account),
    };
    db::transaction(async |_tx| {
        let mut before = open(organization).await?;
        let is_it = |other: &ProjectSuggestion| other.known_as().is(&known_as);
        let place = before
            .iter()
            .find(|other| is_it(other))
            .or(before.last())
            .map_or(1, |other| other.position + i32::from(!is_it(other)));
        before.retain(is_it);
        for replaced in before {
            replaced.delete().await?;
        }
        create!(ProjectSuggestion {
            organization_id: organization.id,
            position: position
                .and_then(|position| i32::try_from(position).ok())
                .unwrap_or(place),
            folder: known_as.folder.clone(),
            name: suggested.name,
            about: suggested.about,
            why_here: suggested.why_here,
            branch: suggested.branch,
            code_host,
            host_repo,
            integration_id,
            dockerfile: suggested.dockerfile,
            image,
            document,
            watch_out: suggested.watch_out,
            uses: suggested.uses,
        })
        .await
    })
    .await
    .map(Ok)
}

/// The organization's project for that repository, in its folder or on its code host.
pub async fn already(organization: &Organization, known_as: &KnownAs) -> laravel::Result<Option<Project>> {
    let ours = Project::organization_id.eq(organization.id);
    if let Some(folder) = &known_as.folder {
        let here = Project::code_host.eq(CodeHost::Local) & Project::repo.eq(folder);
        if let Some(project) = Project::first_where(ours.clone() & here).await? {
            return Ok(Some(project));
        }
    }
    match &known_as.hosted {
        Some((host, repo)) => Project::first_where(ours & Project::code_host.eq(*host) & Project::repo.eq(repo)).await,
        None => Ok(None),
    }
}

/// What is prepared for that repository and nobody has added yet.
pub async fn prepared(organization: &Organization, known_as: &KnownAs) -> laravel::Result<Option<ProjectSuggestion>> {
    let open = open(organization).await?;
    Ok(open.into_iter().find(|suggestion| suggestion.known_as().is(known_as)))
}

/// The suggestions nobody has added yet, in the order advised.
pub async fn open(organization: &Organization) -> laravel::Result<Vec<ProjectSuggestion>> {
    ProjectSuggestion::query()
        .filter(ProjectSuggestion::organization_id.eq(organization.id) & ProjectSuggestion::project_id.is_null())
        .order_by(ProjectSuggestion::position.asc())
        .order_by(ProjectSuggestion::id.asc())
        .get()
        .await
}

/// The suggestion as the skill's file has it, for Claude Code to go on from.
pub fn as_file(suggestion: &ProjectSuggestion) -> Value {
    let document = &suggestion.document;
    let mut project = json!({
        "folder": suggestion.folder,
        "name": suggestion.name,
        "about": suggestion.about,
        "why_here": suggestion.why_here,
        "branch": suggestion.branch,
        "checks": document.checks.iter().map(|check| json!({
            "name": check.name,
            "command": check.command.last(),
        })).collect::<Vec<_>>(),
        "services": document.services,
        "protected": document.protected,
        "sensitive": document.review.as_ref().map(|review| &review.sensitive),
        "wait_for": document.request.as_ref().map(|request| &request.checks),
        "watch_out": suggestion.watch_out,
        "uses": suggestion.uses,
    });
    match &suggestion.dockerfile {
        Some(dockerfile) => project["dockerfile"] = json!(dockerfile),
        None => project["image"] = json!(suggestion.image),
    }
    if let Some(fields) = project.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
    }
    project
}

/// Builds the suggestion's image if it has none of its own, and tries its checks in the
/// sandbox under the organization's rules too. Says each step to `begun` as it begins, and
/// keeps it for the Projects page to show.
/// `None` if `stop` was asked for.
pub async fn try_out(
    suggestion: &mut ProjectSuggestion,
    stop: &Stop,
    mut begun: impl FnMut(TrialStep),
) -> laravel::Result<Option<Trial>> {
    let (trials, id) = (runs::settings().work_dir().join("trials"), suggestion.id);
    // A new name each time: Docker Desktop can still take a folder for gone that was removed
    // a moment ago and made again.
    let dir = trials.join(format!("{id}-{}", laravel::str::uuid()));
    task::spawn_blocking(move || clear_trials(&trials, id)).await??;
    let tried = try_in(&dir, suggestion, stop, &mut begun).await;
    let removed = task::spawn_blocking(move || runs::remove(&dir)).await;
    let trial = tried.as_ref().ok().filter(|_| !stop.asked()).cloned();
    update!(suggestion {
        trial: trial.clone().map(Json),
        doing: None
    })
    .await?;
    removed??;
    tried?;
    Ok(trial)
}

/// Removes what a trial of suggestion `id` left behind if it was cut off.
fn clear_trials(trials: &Path, id: u64) -> laravel::Result<()> {
    let Ok(left) = fs::read_dir(trials) else {
        return Ok(());
    };
    for entry in left {
        let entry = entry?;
        let name = entry.file_name();
        if name.to_string_lossy().split('-').next() == Some(id.to_string().as_str()) {
            runs::remove(&entry.path())?;
        }
    }
    Ok(())
}

async fn try_in(
    dir: &Path,
    suggestion: &mut ProjectSuggestion,
    stop: &Stop,
    begun: &mut impl FnMut(TrialStep),
) -> laravel::Result<Trial> {
    let mut trial = Trial {
        commit: None,
        problem: None,
        printed: None,
        checks: Vec::new(),
        submodules: Vec::new(),
        stray_submodules: false,
        at: laravel::now().timestamp(),
    };
    let origin = match suggestion.place() {
        Some(place) => place.origin(suggestion.organization_id).await?,
        None => Err("The account it is read through isn't connected any more.".to_string()),
    };
    let origin = match origin {
        Ok(origin) => origin,
        Err(problem) => {
            trial.problem = Some(problem);
            return Ok(trial);
        }
    };
    let sealed = dir.join("sealed");
    let sealing = {
        let (dir, sealed, branch) = (dir.to_path_buf(), sealed.clone(), suggestion.branch.clone());
        move || -> laravel::Result<_> {
            runs::fresh(&dir)?;
            Ok(origin.seal(&branch, &dir, &sealed))
        }
    };
    let seal = match task::spawn_blocking(sealing).await?? {
        Ok(seal) => seal,
        Err(error) => {
            trial.problem = Some(format!("Tollgate can't take a copy of the branch: {error}"));
            return Ok(trial);
        }
    };
    trial.commit = Some(seal.base_commit.clone());
    trial.submodules.clone_from(&seal.submodules);
    trial.stray_submodules = !seal.submodules.is_empty() && seal.manifest.get(".gitmodules").is_none();

    let rules = rules::with(suggestion.organization_id, &suggestion.name, &suggestion.document).await?;
    if seal.manifest.iter().all(|(path, _)| rules.scope.denial(path).is_some()) {
        trial.problem = Some("The rules let an agent change none of its files.".to_string());
        return Ok(trial);
    }

    if let Some(dockerfile) = suggestion.dockerfile.clone() {
        begun(TrialStep::Image);
        update!(suggestion {
            doing: Some(TrialStep::Image)
        })
        .await?;
        match build(suggestion, &dockerfile, &sealed, &seal.base_commit, stop).await? {
            Ok(image) => update!(suggestion { image: Some(image) }).await?,
            Err((problem, printed)) => {
                update!(suggestion { image: None }).await?;
                trial.problem = Some(problem);
                trial.printed = printed;
                return Ok(trial);
            }
        }
    }
    let Some(image) = suggestion.image.as_deref() else {
        trial.problem = Some("It has no image.".to_string());
        return Ok(trial);
    };
    let image = Image::pinned(image)?;

    let sandbox = runs::sandbox(stop)?;
    if let Some(refusal) = rules.sandbox_refusal(sandbox.name()) {
        trial.problem = Some(refusal);
        return Ok(trial);
    }
    let (checked, broken) = (dir.join("checked"), dir.join("broken"));
    let timeout = Duration::from_secs(runs::settings().check_timeout_seconds);
    let (sandbox, seal, rules) = (Arc::new(sandbox), Arc::new(seal), Arc::new(rules));

    begun(TrialStep::Checks);
    update!(suggestion {
        doing: Some(TrialStep::Checks)
    })
    .await?;
    let checking = {
        let (sandbox, seal, rules, image) = (sandbox.clone(), seal.clone(), rules.clone(), image.clone());
        move || {
            let unchanged = Patch::new(Vec::new(), seal.tree_hash());
            verify::run(
                &**sandbox,
                &image,
                &seal,
                &unchanged,
                &rules.checks,
                &rules.services,
                &checked,
                timeout,
            )
        }
    };
    let report = match task::spawn_blocking(checking).await? {
        Ok(report) => report,
        Err(error) => {
            trial.problem = Some(format!("The checks couldn't run: {error}"));
            return Ok(trial);
        }
    };
    if !report.passed() || stop.asked() {
        trial.checks = report.checks.into_iter().map(|check| tried(check, &[])).collect();
        return Ok(trial);
    }

    begun(TrialStep::BrokenCode);
    update!(suggestion {
        doing: Some(TrialStep::BrokenCode)
    })
    .await?;
    let slowest = report
        .checks
        .iter()
        .map(|check| check.duration)
        .max()
        .unwrap_or_default();
    let on_broken_code = ON_BROKEN_CODE.max(slowest * 2).min(timeout);
    let breaking = move || {
        verify::pass_on_broken_code(
            &**sandbox,
            &image,
            &seal,
            &rules.scope,
            &rules.checks,
            &rules.services,
            &broken,
            on_broken_code,
        )
    };
    match task::spawn_blocking(breaking).await? {
        Ok(hollow) => trial.checks = report.checks.into_iter().map(|check| tried(check, &hollow)).collect(),
        Err(error) => trial.problem = Some(format!("The checks couldn't run on broken code: {error}")),
    }
    Ok(trial)
}

fn tried(check: verify::CheckResult, hollow: &[String]) -> TriedCheck {
    let came_to = match check.exit {
        Exit::Code(0) if hollow.contains(&check.name) => CameTo::ProvesNothing,
        Exit::Code(0) => CameTo::Passed,
        Exit::TimedOut => CameTo::TimedOut,
        _ => CameTo::Failed,
    };
    TriedCheck {
        name: check.name,
        came_to,
        seconds: check.duration.as_secs(),
        printed: check.printed,
    }
}

/// What came of a trial, line by line.
pub fn told(trial: &Trial) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(problem) = &trial.problem {
        lines.push(format!("  ✗ {problem}"));
        lines.extend(trial.printed.iter().map(|printed| indented(printed)));
    }
    for check in &trial.checks {
        let name = &check.name;
        let time = match check.seconds {
            0 => "under a second".to_string(),
            seconds => format!("{seconds}s"),
        };
        lines.push(match check.came_to {
            CameTo::Passed => format!("  ✓ {name} passed in {time}"),
            CameTo::Failed => format!("  ✗ {name} failed after {time}"),
            CameTo::TimedOut => format!("  ✗ {name} was still going after {time}, and was stopped"),
            CameTo::ProvesNothing => {
                format!("  ! {name} passes even with every file an agent may change broken, so it proves nothing")
            }
        });
        if !check.printed.is_empty() {
            lines.push(indented(&check.printed));
        }
    }
    if !trial.submodules.is_empty() {
        lines.push("  Links to other repositories, left out of every copy and closed to agents:".to_string());
        let paths = trial.submodules.iter().take(SUBMODULES_SHOWN);
        lines.extend(paths.map(|path| format!("    {}", path.escape_debug())));
        if let more @ 1.. = trial.submodules.len().saturating_sub(SUBMODULES_SHOWN) {
            lines.push(format!("    and {more} more"));
        }
        if trial.stray_submodules {
            lines.push(
                "  No .gitmodules says where they lead, so they were probably committed by accident.".to_string(),
            );
        }
    }
    lines
}

fn indented(text: &str) -> String {
    text.lines()
        .map(|line| format!("    {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Builds the image from the committed files alone, so nothing Git ignores, such as a
/// `.env`, can end up in it. `Err` says why there is none, with what Docker printed.
async fn build(
    suggestion: &ProjectSuggestion,
    dockerfile: &str,
    sealed: &Path,
    commit: &str,
    stop: &Stop,
) -> laravel::Result<Result<String, (String, Option<String>)>> {
    let commit: String = commit.chars().take(12).collect();
    let image = format!("{}-checks:{commit}", slug_or(&suggestion.name, "project"));
    let Some(files) = sealed.to_str() else {
        return Ok(Err(("The work directory's path isn't valid UTF-8.".to_string(), None)));
    };
    let building = Process::new(["docker", "build", "--tag", &image, "--file", "-", files])
        .input(dockerfile.to_string())
        .timeout(BUILD_MINUTES.minutes())
        .run();
    let built = task::select! {
        built = building => built,
        () = asked(stop) => return Ok(Err(("Stopped.".to_string(), None))),
    };
    let built = match built {
        Ok(built) => built,
        Err(error) => return Ok(Err((format!("The image couldn't be built: {error}"), None))),
    };
    if !built.successful() {
        let printed = verify::printed(built.output().as_bytes(), built.error_output().as_bytes());
        return Ok(Err(("The image didn't build.".to_string(), Some(printed))));
    }
    Ok(projects::pin(&image).await?.map_err(|problem| (problem, None)))
}

async fn asked(stop: &Stop) {
    while !stop.asked() {
        task::sleep(200.milliseconds()).await;
    }
}

/// Adds the project a person read, with the rules it came with, in force at once as their
/// own approval. `seen` is the [`ProjectSuggestion::fingerprint`] of what they read, and
/// `host` is where its changes go: to its code host, through the account they `chose` if
/// there are several, or to the folder. `Err` says why not. Callers authorize.
pub async fn add(
    suggestion: &mut ProjectSuggestion,
    person: &User,
    seen: &str,
    host: CodeHost,
    chose: Option<u64>,
) -> laravel::Result<Result<Project, String>> {
    let organization = Organization::find_or_fail(suggestion.organization_id).await?;
    if let Err(refusal) = organization.may_add_project(Source::Folder).await? {
        return Ok(Err(refusal.to_string()));
    }
    if suggestion.project_id.is_some() {
        return Ok(Err(format!("{} is a project already.", suggestion.name)));
    }
    if suggestion.fingerprint()? != seen {
        return Ok(Err(
            "It changed while you were reading. Read it again, then add it.".to_string()
        ));
    }
    let Some(image) = suggestion.image.clone().filter(|_| suggestion.proven()) else {
        return Ok(Err("Its checks haven't passed in Tollgate's sandbox yet.".to_string()));
    };
    let named = Project::organization_id.eq(organization.id) & Project::name.eq(&suggestion.name);
    if let Some(taken) = Project::first_where(named).await? {
        return Ok(Err(projects::name_taken(&taken)));
    }

    let mut document = suggestion.document.0.clone();
    let (repo, integration_id) = match (host, &suggestion.host_repo) {
        (CodeHost::Local, _) => {
            let Some(folder) = suggestion.folder.clone() else {
                return Ok(Err("It isn't in a folder on this computer.".to_string()));
            };
            // No pull request is opened from a folder, so there is nothing to wait for on one.
            document.request = None;
            (folder, None)
        }
        (host, Some(repo)) if suggestion.code_host == Some(host) => {
            let chose = chose.or(suggestion.integration_id);
            match on_host(&organization, host, repo, chose).await? {
                Ok((repo, account)) => (repo, Some(account)),
                Err(problem) => return Ok(Err(problem)),
            }
        }
        _ => return Ok(Err("Its repository isn't on that code host.".to_string())),
    };
    let new = NewProject {
        name: suggestion.name.clone(),
        code_host: host,
        integration_id,
        repo,
        default_branch: suggestion.branch.clone(),
        data_class: "internal".to_string(),
        image,
        agent_command: Vec::new(),
        sentry_project: None,
    };
    db::transaction(async |_tx| {
        let project = projects::add_with_rules(&organization, person, new, document).await?;
        update!(suggestion {
            project_id: Some(project.id)
        })
        .await?;
        link(&organization, &project).await?;
        Ok(project)
    })
    .await
    .map(Ok)
}

/// The repository as its code host spells it, and the account it goes through, if that
/// account reaches it.
async fn on_host(
    organization: &Organization,
    host: CodeHost,
    repo: &str,
    chose: Option<u64>,
) -> laravel::Result<Result<(String, u64), String>> {
    let Some(provider) = host.provider() else {
        return Ok(Err("That isn't a code host.".to_string()));
    };
    let connected = accounts::of_organization(organization.id).await?;
    if !connected.iter().any(|one| one.provider == provider) {
        return Ok(Err(format!(
            "Connect {} on the Integrations page first.",
            provider.label()
        )));
    }
    let account = match accounts::for_repository(&connected, host, repo, chose) {
        Ok(account) => account,
        Err(problem) => return Ok(Err(problem)),
    };
    let connection = Connection::of(account).await?;
    Ok(projects::look_on(host, &connection, repo)
        .await?
        .map(|found| (found.repo, account.id)))
}

/// Links `project` to the ones added before that it uses, and those that use it.
async fn link(organization: &Organization, project: &Project) -> laravel::Result<()> {
    let added = ProjectSuggestion::query()
        .filter(ProjectSuggestion::organization_id.eq(organization.id) & ProjectSuggestion::project_id.is_not_null())
        .get()
        .await?;
    for suggestion in &added {
        let Some(user) = suggestion.project_id else { continue };
        for used in suggestion.uses.iter() {
            let by_name = Project::organization_id.eq(organization.id) & Project::name.eq(&used.project);
            let used_id = match added.iter().find(|other| other.name == used.project) {
                Some(other) => other.project_id,
                None => Project::first_where(by_name).await?.map(|project| project.id),
            };
            let Some(used_id) = used_id.filter(|id| *id != user && (user == project.id || *id == project.id)) else {
                continue;
            };
            let linked = ProjectUse::project_id.eq(user) & ProjectUse::used_project_id.eq(used_id);
            if ProjectUse::first_where(linked).await?.is_none() {
                create!(ProjectUse {
                    project_id: user,
                    used_project_id: used_id,
                    how: used.how.clone(),
                })
                .await?;
            }
        }
    }
    Ok(())
}
