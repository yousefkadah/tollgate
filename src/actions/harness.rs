//! What the agents of a project are given to work with: the files that tell them how, what they
//! may use, what keeps them in, who checks them and what came of it. The trust core says which
//! files those are and which agent is given which; this puts them beside the project's rules.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use laravel::auth::Authorizable;
use laravel::{str, task};
use serde::Serialize;
use serde_json::{Value, json};
use tollgate_core::harness::{self as core, Found, Given, Handed, Limit, Reader};
use tollgate_core::shortening::{Obstacle, Shortening};

use crate::actions::agents::Agent;
use crate::actions::lessons::FirstTime;
use crate::actions::runs::RunDirs;
use crate::actions::{lessons, rules, runs};
use crate::integrations::repository::{fetch_names, fetch_objects};
use crate::integrations::{Connection, code_host};
use crate::models::{AgentRun, ClaudeSession, CodeHost, Project, ProjectPolicy, RuleSet, RuleVersion, RunStatus, User};

/// The most files a page lists of one project.
const LISTED: usize = 200;

/// How many projects are read at the same time, and how many of those on a code host are read at
/// all where the page lists several.
const AT_ONCE: usize = 6;
const HOSTED: usize = 12;

/// The agent that doesn't look for instructions in its folder: Claude Code with nobody beside it.
/// Tollgate hands it what it would have read (`own_computer`).
const HANDED: &str = "handed";

/// One way an agent may be started in a project.
#[derive(Debug, Serialize)]
pub struct Way {
    /// `page` and `terminal` are Claude Code on the computer of whoever starts it: with the
    /// button, or by hand. The others are the agents Tollgate runs in its sandbox.
    pub key: &'static str,
    /// Which of [`Files::given`] it gets, or `unknown` for a program of the project's own.
    pub reads: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Named {
    pub id: u64,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct Lessons {
    /// Whether the rules pass them on. `None` if they can't be read.
    pub on: Option<bool>,
    pub kept: usize,
}

/// What the rules keep an agent in with.
#[derive(Debug, Default, Serialize)]
pub struct KeptIn {
    /// Where it may write: one list for each level that says so. A file has to be in all of them.
    pub writable: Vec<Vec<String>>,
    pub protected: Vec<String>,
    /// What an agent may change, but needs more than usual to be approved.
    pub sensitive: Vec<String>,
    pub max_changed_files: Option<u32>,
    pub budget_cents: Option<u64>,
}

/// What looks at a change before a person does.
#[derive(Debug, Default, Serialize)]
pub struct Checked {
    pub checks: Vec<String>,
    pub reviewers: Vec<String>,
    /// Whether an agent goes through the security lists the change touches.
    pub security: bool,
}

#[derive(Debug, Serialize)]
pub struct Learned {
    /// The first attempts that got as far as the checks, and how many passed them.
    pub first: FirstTime,
    pub sent_back: u64,
    pub delivered: u64,
}

/// What the rules and the runs of a project say, which is there at once.
#[derive(Debug, Serialize)]
pub struct Harness {
    pub project: Named,
    /// Whether its rules can be read. Nothing starts there if they can't.
    pub readable: bool,
    /// Whether whoever looks may start a run there.
    pub may_start: bool,
    pub ways: Vec<Way>,
    /// How its latest run was started, or else the first way it may be.
    pub usual: Option<&'static str>,
    pub lessons: Lessons,
    /// How many services the agent gets its own copies of.
    pub services: usize,
    pub kept_in: KeptIn,
    pub checked: Checked,
    pub learned: Learned,
}

pub async fn of(user: &User, project: &Project) -> laravel::Result<Harness> {
    let levels = rules::in_force(project).await?;
    let rules = rules::combine(&levels).ok();
    let mut ways = Vec::new();
    if let Some(rules) = &rules {
        if rules.own_computer && rules.allows_agent(Agent::OWN_COMPUTER) {
            ways.push(way("page", HANDED));
            ways.push(way("terminal", Reader::ClaudeCode.as_str()));
        }
        let own_command = !project.agent_command.is_empty();
        ways.extend(
            [
                way("claude-code", Reader::ClaudeCode.as_str()),
                way("codex", Reader::Codex.as_str()),
                way("gemini", Reader::Gemini.as_str()),
            ]
            .into_iter()
            .chain(
                own_command
                    .then_some([way("acp", "unknown"), way("command", "unknown")])
                    .into_iter()
                    .flatten(),
            )
            .filter(|way| rules.allows_agent(way.key)),
        );
    }
    let latest = latest_way(project).await?;
    let usual = ways
        .iter()
        .find(|way| Some(way.key) == latest.as_deref())
        .or(ways.first())
        .map(|way| way.key);

    let standing = lessons::standings(user, std::slice::from_ref(project)).await?.remove(0);
    let ended = async |status: RunStatus| {
        AgentRun::whole()
            .filter(AgentRun::project_id.eq(project.id) & AgentRun::status.eq(status))
            .count()
            .await
    };
    Ok(Harness {
        project: Named {
            id: project.id,
            name: project.name.clone(),
        },
        readable: rules.is_some(),
        may_start: user.can(ProjectPolicy::start_run, project).await?,
        ways,
        usual,
        lessons: Lessons {
            on: standing.on,
            kept: lessons::for_the_next_run(project.id).await?.len(),
        },
        services: rules
            .as_ref()
            .filter(|rules| rules.agent_services)
            .map_or(0, |rules| rules.services.iter().count()),
        kept_in: rules
            .as_ref()
            .map(|rules| KeptIn {
                sensitive: sensitive(&levels),
                ..kept_in(rules)
            })
            .unwrap_or_default(),
        checked: rules
            .as_ref()
            .map(|rules| Checked {
                checks: rules.checks.iter().map(|check| check.name.clone()).collect(),
                reviewers: rules.reviewers.iter().map(|reviewer| reviewer.name.clone()).collect(),
                security: rules.security.is_some(),
            })
            .unwrap_or_default(),
        learned: Learned {
            first: FirstTime {
                passed: standing.with.passed + standing.without.passed,
                of: standing.with.of + standing.without.of,
            },
            sent_back: ended(RunStatus::SentBack).await?,
            delivered: ended(RunStatus::Delivered).await?,
        },
    })
}

fn way(key: &'static str, reads: &'static str) -> Way {
    Way { key, reads }
}

/// How the latest run in `project` was started.
async fn latest_way(project: &Project) -> laravel::Result<Option<String>> {
    let latest = AgentRun::whole()
        .filter(AgentRun::project_id.eq(project.id))
        .latest(AgentRun::id)
        .first()
        .await?;
    let Some(run) = latest else { return Ok(None) };
    if !run.on_own_computer() {
        return Ok(Some(run.agent));
    }
    let by_page = ClaudeSession::query()
        .filter(ClaudeSession::agent_run_id.eq(run.id))
        .exists()
        .await?;
    Ok(Some(if by_page { "page" } else { "terminal" }.to_string()))
}

fn kept_in(rules: &rules::Rules) -> KeptIn {
    let written = |patterns: &[tollgate_core::glob::Pattern]| {
        patterns
            .iter()
            .map(|pattern| pattern.as_str().to_string())
            .collect::<Vec<_>>()
    };
    let mut protected: Vec<String> = Vec::new();
    for (_, pattern) in rules.scope.protected() {
        if !protected.iter().any(|one| one == pattern.as_str()) {
            protected.push(pattern.as_str().to_string());
        }
    }
    KeptIn {
        writable: rules.scope.writable().map(written).collect(),
        protected,
        sensitive: Vec::new(),
        max_changed_files: rules.scope.max_changed_files(),
        budget_cents: rules.budget_cents,
    }
}

/// The paths any level calls sensitive, each once.
fn sensitive(levels: &[(RuleSet, RuleVersion)]) -> Vec<String> {
    let mut sensitive: Vec<String> = Vec::new();
    let named = levels
        .iter()
        .filter_map(|(_, version)| version.document.review.as_ref());
    for path in named.flat_map(|review| &review.sensitive) {
        if !sensitive.contains(path) {
            sensitive.push(path.clone());
        }
    }
    sensitive
}

/// A file that tells agents something.
#[derive(Debug, Serialize)]
pub struct Told {
    pub path: String,
    pub kind: &'static str,
    /// Whether an agent may change it here. `None` if the rules can't be read.
    pub may_change: Option<bool>,
}

/// A file an agent is given when it starts.
#[derive(Debug, Serialize)]
pub struct Start {
    pub path: String,
    pub through: Option<String>,
    pub characters: usize,
    pub over: bool,
    /// What a run that shortens it would do, if it is too long.
    pub shorter: Option<Shorter>,
}

/// A file that a run could shorten.
#[derive(Debug, Serialize)]
pub struct Shorter {
    /// Where its old text would go.
    pub kept: String,
    /// Why no run can, if that is so.
    pub hindered: Option<Hindered>,
}

#[derive(Debug, Serialize)]
pub struct Hindered {
    /// Which of the two files it is about.
    pub path: String,
    /// `link` if it only links to another file, `taken` if it is there already, or `closed` if
    /// the rules keep agents from it.
    pub why: &'static str,
}

impl From<Given> for Start {
    fn from(given: Given) -> Start {
        Start {
            path: given.path,
            through: given.through,
            characters: given.characters,
            over: given.over,
            shorter: None,
        }
    }
}

/// What a run that shortens the file at `path` would do under `rules`.
fn shorter(path: &str, found: &Found, rules: &rules::Rules) -> Option<Shorter> {
    let shortening = Shortening::of(path)?;
    let hindered = match found.hindered.get(path) {
        Some(Obstacle::Taken) => Some((shortening.kept(), Obstacle::Taken.as_str())),
        Some(obstacle) => Some((path, obstacle.as_str())),
        None => shortening.denial(&rules.scope).map(|(path, _)| (path, "closed")),
    };
    Some(Shorter {
        hindered: hindered.map(|(path, why)| Hindered {
            path: path.to_string(),
            why,
        }),
        kept: shortening.kept().to_string(),
    })
}

/// What a project's repository holds for its agents.
#[derive(Debug, Default, Serialize)]
pub struct Files {
    /// Why it couldn't be read.
    pub problem: Option<String>,
    pub list: Vec<Told>,
    /// How many more there are.
    pub more: usize,
    /// What each kind of agent is given when it starts. The one that is `handed` them gets those
    /// that are too long only by name.
    pub given: BTreeMap<&'static str, Vec<Start>>,
    /// From where on each says a file is too long, or stops reading.
    pub limits: BTreeMap<&'static str, usize>,
}

/// Reads what is committed for agents on the project's branch.
pub async fn files(project: &Project) -> laravel::Result<Files> {
    let found = match read(project).await? {
        Ok(found) => found,
        Err(problem) => {
            return Ok(Files {
                problem: Some(problem),
                ..Files::default()
            });
        }
    };
    let rules = rules::combine(&rules::in_force(project).await?).ok();
    let list = found.files.iter().take(LISTED).map(|(path, kind)| Told {
        path: path.clone(),
        kind: kind.as_str(),
        may_change: rules.as_ref().map(|rules| rules.scope.denial(path).is_none()),
    });
    let started = |files: Vec<Given>| -> Vec<Start> {
        let files = files.into_iter().map(|given| {
            let rules = rules.as_ref().filter(|_| given.over);
            let shorter = rules.and_then(|rules| shorter(&given.path, &found, rules));
            Start {
                shorter,
                ..Start::from(given)
            }
        });
        files.collect()
    };
    let limit = |reader: Reader| match reader.limit()? {
        Limit::Warns(most) | Limit::Stops(most) => Some(most),
    };
    Ok(Files {
        problem: None,
        list: list.collect(),
        more: found.files.len().saturating_sub(LISTED),
        given: Reader::ALL
            .iter()
            .map(|reader| (reader.as_str(), started(reader.given(&found.texts))))
            .chain([(HANDED, started(found.handed().files))])
            .collect(),
        limits: Reader::ALL
            .iter()
            .map(|reader| (reader.as_str(), *reader))
            .chain([(HANDED, Reader::ClaudeCode)])
            .filter_map(|(key, reader)| Some((key, limit(reader)?)))
            .collect(),
    })
}

/// What an agent of `run` is handed of the project's instructions, if it doesn't look for them
/// itself. They come from the sealed source, so nothing an agent changed since is among them. One
/// that the run shortens is its task.
pub async fn handed(run: &AgentRun) -> laravel::Result<Handed> {
    let sealed = runs::sealed(run)?;
    let dirs = RunDirs::of(run.id);
    let handed = task::spawn_blocking(move || -> laravel::Result<Handed> {
        Ok(core::sealed(&runs::listed_seal(&dirs, &sealed)?)?.handed())
    });
    let mut handed = handed.await??;
    handed
        .files
        .retain(|file| !file.over || Some(&file.path) != run.shortens.as_ref());
    Ok(handed)
}

/// What the run that shortens a file is asked to do, for its person to read and add to.
pub fn shortening_task(shortening: &Shortening) -> String {
    let (path, kept, most) = (shortening.path(), shortening.kept(), shortening.most());
    format!(
        "Write a shorter {path}.

{path} is what agents are given before every task here, and it has grown longer than they can take in. Its whole text is now in {kept}, word for word.

1. Read {kept} to its end, part by part.
2. Write {path} with what every task here needs: what the project is, how it is built and checked, and the rules that hold everywhere. Copy the rules in their own words. Leave none out, soften none and make none up.
3. For everything else write a list in {path}: what it is about, when an agent needs it, and the heading it stands under in {kept}, spelled exactly as it is there, so that an agent finds it by searching.
4. End {path} with one sentence for whoever adds to it later: what every task needs goes there, and what is about one part of the project goes into {kept}.

{path} may have {most} characters at most, which is about {words} words. At the end, say which rules you took over and what you only point to.",
        most = thousands(most),
        words = thousands(most / 6),
    )
}

fn thousands(number: usize) -> String {
    match number {
        0..1000 => number.to_string(),
        _ => format!("{},{:03}", number / 1000, number % 1000),
    }
}

/// What a run that shortens a file made of it.
#[derive(Debug, Serialize)]
pub struct Shortened {
    pub path: String,
    pub kept: String,
    /// Whether the old text is there exactly as it was.
    pub kept_whole: bool,
    pub before: Option<usize>,
    pub after: Option<usize>,
    /// Whether the new file is still longer than agents take in.
    pub over: bool,
}

/// What the change of `run` made of the file it shortens.
pub fn shortened(run: &AgentRun) -> laravel::Result<Option<Shortened>> {
    let (Some(shortening), Some(patch)) = (run.shortening(), &run.patch) else {
        return Ok(None);
    };
    let made = shortening.made(&rules::stored_changes(run)?, patch);
    Ok(Some(Shortened {
        path: shortening.path().to_string(),
        kept: shortening.kept().to_string(),
        kept_whole: made.kept_whole,
        before: made.before,
        after: made.after,
        over: made.after.is_some_and(|after| after > shortening.limit()),
    }))
}

/// The files of `handed` by name: those it gets whole, and those that are too long for that.
pub fn told(handed: &Handed) -> Value {
    let named = |over: bool| -> Vec<&str> {
        let files = handed.files.iter().filter(|file| file.over == over);
        files.map(|file| file.path.as_str()).collect()
    };
    json!({ "files": named(false), "too_long": named(true) })
}

/// How long what a project tells its agents is, for a list of projects.
#[derive(Debug, Serialize)]
pub struct Length {
    pub project_id: u64,
    /// Whether it was looked at. Of many projects on code hosts only some are.
    pub read: bool,
    pub problem: Option<String>,
    /// The longest file any agent is given, one that is too long before all others.
    pub longest: Option<Start>,
}

pub async fn lengths(projects: Vec<Project>) -> laravel::Result<Vec<Length>> {
    let mut hosted = 0;
    let projects: Vec<(Project, bool)> = projects
        .into_iter()
        .map(|project| {
            hosted += usize::from(project.code_host != CodeHost::Local);
            let read = project.code_host == CodeHost::Local || hosted <= HOSTED;
            (project, read)
        })
        .collect();
    task::map(projects, AT_ONCE, async |(project, wanted)| {
        let read = match wanted {
            true => Some(read(&project).await?),
            false => None,
        };
        let (found, problem) = match read {
            Some(Ok(found)) => (Some(found), None),
            Some(Err(problem)) => (None, Some(problem)),
            None => (None, None),
        };
        let longest = found.iter().flat_map(|found| {
            let given = Reader::ALL.iter().flat_map(|reader| reader.given(&found.texts));
            given.max_by_key(|file| (file.over, file.characters))
        });
        laravel::Result::Ok(Length {
            project_id: project.id,
            read: wanted,
            problem,
            longest: longest.map(Start::from).next(),
        })
    })
    .await
}

/// What the branch of `project` holds for agents. `Err` says why it can't be read, for whoever
/// opened the page.
async fn read(project: &Project) -> laravel::Result<Result<Found, String>> {
    let branch = project.default_branch.clone();
    let place = match project.code_host {
        CodeHost::Local => Place::Folder(PathBuf::from(&project.repo)),
        _ => match Connection::for_project(project).await {
            Ok(connection) => Place::Hosted {
                remote: code_host::remote_url(&connection, project),
                authorization: connection.git_authorization(),
                protocols: runs::settings().git_protocols.clone(),
                dir: runs::settings()
                    .work_dir()
                    .join("harness")
                    .join(format!("{}-{}", project.id, str::uuid())),
            },
            Err(error) => return Ok(Err(error.to_string())),
        },
    };
    let read = task::spawn_blocking(move || place.read(&branch)).await?;
    Ok(read.map_err(|error| format!("Tollgate can’t read {}: {error}", project.repo)))
}

enum Place {
    Folder(PathBuf),
    Hosted {
        remote: String,
        authorization: Option<String>,
        protocols: String,
        /// Where it is fetched to, until it is read.
        dir: PathBuf,
    },
}

impl Place {
    fn read(&self, branch: &str) -> laravel::Result<Found> {
        match self {
            Place::Folder(folder) => Ok(core::read(folder, &format!("refs/heads/{branch}"), |_| Ok(()))?),
            Place::Hosted {
                remote,
                authorization,
                protocols,
                dir,
            } => {
                runs::fresh(dir)?;
                let found = fetched(dir, remote, branch, authorization.as_deref(), protocols);
                runs::remove(dir)?;
                found
            }
        }
    }
}

fn fetched(
    dir: &Path,
    remote: &str,
    branch: &str,
    authorization: Option<&str>,
    protocols: &str,
) -> laravel::Result<Found> {
    let origin = dir.join("origin.git");
    let tip = fetch_names(&origin, remote, branch, authorization, protocols)?;
    let found = core::read(&origin, &tip, |objects| {
        fetch_objects(&origin, remote, objects, authorization, protocols).map_err(|error| {
            tollgate_core::Error::Command {
                command: "git fetch".into(),
                message: error.to_string(),
            }
        })
    })?;
    Ok(found)
}

/// A file a change touches that tells later agents something.
#[derive(Debug, Serialize)]
pub struct Taught {
    pub path: String,
    pub kind: &'static str,
}

/// What the change of `run` would tell the agents after it.
pub fn teaches(run: &AgentRun) -> laravel::Result<Vec<Taught>> {
    let changes = rules::stored_changes(run)?;
    Ok(core::touched(&changes)
        .into_iter()
        .map(|(path, kind)| Taught {
            path: path.to_string(),
            kind: kind.as_str(),
        })
        .collect())
}
