//! Projects the owner's own Claude Code prepared, for them to read and add.
//!
//! The skill in `skills/add-to-tollgate` has Claude Code read a person's repositories and
//! write down what Tollgate needs to know about each. `tollgate:suggest-projects` takes
//! that, builds the image from the committed files, and tries the checks in the sandbox: on
//! the branch as it is, where they must pass, and with every file an agent may change
//! broken, which at least one of them must notice.
//!
//! What an agent wrote adds nothing. A person reads it on the Projects page and adds it,
//! under the same rule as any project they add there, exactly as it was when they read it.

use std::collections::BTreeSet;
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
use tollgate_core::sandbox::{Exit, Image, Stop};
use tollgate_core::seal::Seal;
use tollgate_core::ticket;
use tollgate_core::verify::{self, RequiredCheck};
use tollgate_core::{patch::Patch, solo::Source};

use crate::actions::own_computer::{program_line, word};
use crate::actions::projects::{self, NewProject};
use crate::actions::{rules, runs};
use crate::integrations::Connection;
use crate::models::{
    CameTo, CheckSpec, CodeHost, Integration, Organization, Project, ProjectSuggestion, ProjectUse, RequestDocument,
    ReviewDocument, RuleDocument, ServiceSpec, SuggestedUse, Trial, TrialStep, TriedCheck, User,
};
use crate::support::slug_or;

/// The most projects one file may suggest.
const MOST: usize = 20;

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
    folder: String,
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
        if !names.insert(&project.name) {
            return Err(format!("Two projects are named {}.", project.name));
        }
    }
    Ok(file.projects)
}

impl Suggested {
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

/// Keeps `suggested` for the organization's owner to read, in place of what was suggested
/// for the same folder before, and at the same place in the order unless `position` gives
/// another. `Err` says why it can't be a project, for whoever suggested it.
pub async fn keep(
    organization: &Organization,
    position: Option<usize>,
    suggested: Suggested,
) -> laravel::Result<Result<ProjectSuggestion, String>> {
    let found = match projects::look(&suggested.folder).await? {
        Ok(found) => found,
        Err(problem) => return Ok(Err(problem)),
    };
    if !projects::is_branch(&suggested.branch) || !projects::has_branch(&found.repo, &suggested.branch).await? {
        return Ok(Err(format!("This clone has no branch named {}.", suggested.branch)));
    }
    let hosted = projects::hosted_at(&found.repo).await?;
    if let Some(project) = already(organization, &found.repo, hosted.as_ref()).await? {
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

    let (code_host, host_repo) = hosted.unzip();
    db::transaction(async |_tx| {
        let mut before = open(organization).await?;
        let place = before
            .iter()
            .find(|other| other.folder == found.repo)
            .or(before.last())
            .map_or(1, |other| other.position + i32::from(other.folder != found.repo));
        before.retain(|other| other.folder == found.repo);
        for replaced in before {
            replaced.delete().await?;
        }
        create!(ProjectSuggestion {
            organization_id: organization.id,
            position: position
                .and_then(|position| i32::try_from(position).ok())
                .unwrap_or(place),
            folder: found.repo,
            name: suggested.name,
            about: suggested.about,
            why_here: suggested.why_here,
            branch: suggested.branch,
            code_host,
            host_repo,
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

/// The organization's project in `folder`, or for the repository on its code host.
async fn already(
    organization: &Organization,
    folder: &str,
    hosted: Option<&(CodeHost, String)>,
) -> laravel::Result<Option<Project>> {
    let ours = Project::organization_id.eq(organization.id);
    let here = Project::code_host.eq(CodeHost::Local) & Project::repo.eq(folder);
    if let Some(project) = Project::first_where(ours.clone() & here).await? {
        return Ok(Some(project));
    }
    match hosted {
        Some((host, repo)) => Project::first_where(ours & Project::code_host.eq(*host) & Project::repo.eq(repo)).await,
        None => Ok(None),
    }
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
    let dir = runs::settings()
        .work_dir()
        .join("trials")
        .join(suggestion.id.to_string());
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
        at: laravel::now().timestamp(),
    };
    let sealed = dir.join("sealed");
    let sealing = {
        let (dir, sealed, folder) = (dir.to_path_buf(), sealed.clone(), PathBuf::from(&suggestion.folder));
        let branch = format!("refs/heads/{}", suggestion.branch);
        move || -> laravel::Result<_> {
            runs::fresh(&dir)?;
            Ok(Seal::create(&folder, &branch, &[], &sealed))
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
/// `host` is where its changes go: to its code host, or to the folder. `Err` says why not.
/// Callers authorize.
pub async fn add(
    suggestion: &mut ProjectSuggestion,
    person: &User,
    seen: &str,
    host: CodeHost,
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
    let repo = match (host, &suggestion.host_repo) {
        (CodeHost::Local, _) => {
            // No pull request is opened from a folder, so there is nothing to wait for on one.
            document.request = None;
            suggestion.folder.clone()
        }
        (host, Some(repo)) if suggestion.code_host == Some(host) => match on_host(&organization, host, repo).await? {
            Ok(repo) => repo,
            Err(problem) => return Ok(Err(problem)),
        },
        _ => return Ok(Err("Its repository isn't on that code host.".to_string())),
    };
    let new = NewProject {
        name: suggestion.name.clone(),
        code_host: host,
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

/// The repository as its code host spells it, if the organization's connection reaches it.
async fn on_host(organization: &Organization, host: CodeHost, repo: &str) -> laravel::Result<Result<String, String>> {
    let Some(provider) = host.provider() else {
        return Ok(Err("That isn't a code host.".to_string()));
    };
    let connected = Integration::query()
        .filter(Integration::organization_id.eq(organization.id) & Integration::provider.eq(provider))
        .exists()
        .await?;
    if !connected {
        return Ok(Err(format!(
            "Connect {} on the Integrations page first.",
            provider.label()
        )));
    }
    let connection = Connection::for_organization(organization.id, provider).await?;
    Ok(projects::look_on(host, &connection, repo)
        .await?
        .map(|found| found.repo))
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

/// The skill's name, which is also what a person types in Claude Code after a slash.
pub const SKILL: &str = "add-to-tollgate";

/// The skill as Claude Code reads it, with this Tollgate's own command in it.
fn skill() -> laravel::Result<String> {
    const TEXT: &str = include_str!("../../skills/add-to-tollgate/SKILL.md");
    Ok(TEXT.replace("{{tollgate}}", &program_line()?))
}

/// Where Claude Code keeps the person's own skills on this computer.
fn skill_file() -> laravel::Result<PathBuf> {
    let own = runs::settings().claude_config_dir.filter(|dir| !dir.trim().is_empty());
    let dir = match own {
        Some(dir) => PathBuf::from(dir),
        None => std::env::home_dir()
            .ok_or_else(|| laravel::Error::msg("this computer has no home directory: set CLAUDE_CONFIG_DIR"))?
            .join(".claude"),
    };
    Ok(dir.join("skills").join(SKILL).join("SKILL.md"))
}

/// Whether the person's Claude Code has the skill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Skill {
    Missing,
    /// It is there, from another version of Tollgate or another folder, or changed by hand.
    Different,
    Ready,
}

pub fn skill_standing() -> laravel::Result<Skill> {
    match std::fs::read_to_string(skill_file()?) {
        Ok(there) if there == skill()? => Ok(Skill::Ready),
        Ok(_) => Ok(Skill::Different),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Skill::Missing),
        Err(error) => Err(error.into()),
    }
}

/// Gives the person's Claude Code the skill, or this version of it. Returns where it is.
pub fn give_skill() -> laravel::Result<String> {
    let file = skill_file()?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(&file, skill()?)?;
    Ok(word(&file))
}
