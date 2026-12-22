//! Adding the repositories agents work on.
//!
//! Someone alone does it in the console: Tollgate reads a folder's committed files to
//! suggest the checks, the paths to protect and an image, and pins the image by digest.
//! The project comes with a rule set of its own, in force at once as their own approval.
//! In a team, whoever runs Tollgate adds projects with `tollgate:project`.

use std::path::{Path, PathBuf};
use std::process::Command;

use laravel::model::create;
use laravel::process::Process;
use laravel::time::ToSpan;
use laravel::{db, task};
use serde::Serialize;
use tollgate_core::sandbox::Image;

use crate::actions::own_computer::word;
use crate::actions::{journal, rules};
use crate::integrations::Connection;
use crate::integrations::code_host::browse;
use crate::models::{CheckSpec, CodeHost, Organization, Project, RuleDocument, RuleLevel, RuleSet, User};
use crate::support::slug_or;

pub struct NewProject {
    pub name: String,
    pub code_host: CodeHost,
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
        repo: new.repo,
        default_branch: new.default_branch,
        data_class: new.data_class,
        image: new.image,
        agent_command: new.agent_command,
        sentry_project: new.sentry_project,
    })
    .await?;
    journal::record_organization(
        organization.id,
        "project.added",
        serde_json::json!({
            "project": {
                "id": project.id,
                "name": project.name,
                "code_host": project.code_host,
                "repo": project.repo,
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

/// [`add`]s a project with a rule set of its own, all or nothing: the one check its
/// changes must pass and the paths no agent may change. The rules go in force as
/// `person`'s own approval, which the trust core allows only someone alone.
pub async fn add_with_rules(
    organization: &Organization,
    person: &User,
    new: NewProject,
    check: &str,
    protected: Vec<String>,
) -> laravel::Result<Project> {
    let document = RuleDocument {
        protected,
        checks: vec![CheckSpec {
            name: "tests".into(),
            command: vec!["sh".into(), "-c".into(), check.into()],
        }],
        ..RuleDocument::default()
    };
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
            stack: stack.map(|stack| stack.name),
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

fn has_branch_at(repo: &Path, branch: &str) -> bool {
    let reference = format!("refs/heads/{branch}");
    git(repo, &["show-ref", "--verify", "--quiet", &reference]).is_ok()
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

    let here = match docker(&["image", "inspect", "--format", "{{json .RepoDigests}}", image]).await {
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
    let listed = match docker(&["buildx", "imagetools", "inspect", image]).await {
        Ok(listed) => listed.unwrap_or_default(),
        Err(problem) => return Ok(Err(problem)),
    };
    let digest = listed
        .lines()
        .find_map(|line| line.strip_prefix("Digest:"))
        .map(|digest| pinned(digest.trim()))
        .filter(|reference| Image::pinned(reference).is_ok());
    Ok(digest.ok_or_else(|| format!("Neither Docker on this computer nor its registry has an image named {image}.")))
}

/// `image` without its tag. A colon before the last `/` is a registry's port.
fn repository(image: &str) -> &str {
    match image.rsplit_once(':') {
        Some((name, tag)) if !tag.contains('/') => name,
        _ => image,
    }
}

/// What Docker answers, `None` if it says no, or `Err` if it doesn't answer at all.
async fn docker(args: &[&str]) -> Result<Option<String>, String> {
    let command: Vec<&str> = std::iter::once("docker").chain(args.iter().copied()).collect();
    match Process::new(command).timeout(30.seconds()).run().await {
        Ok(result) if result.successful() => Ok(Some(result.output().into_owned())),
        Ok(_) => Ok(None),
        Err(_) => Err("Docker doesn't answer. Is it running?".to_string()),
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
