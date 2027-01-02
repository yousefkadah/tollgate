//! What is left once a change for a folder on this computer was approved: it goes on a branch
//! there, is committed, pushed if there is a remote, and merged. All of that is its owner's to
//! do. Tollgate looks how far it is, with the trust core, and gives them the next step, or goes
//! all of the way with them in `tollgate:take-home`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use laravel::task;
use serde::{Serialize, Serializer};
use tollgate_core::folder::{Asked, Place, Standing};
use tollgate_core::glob::fold_path;
use tollgate_core::ticket;

use crate::actions::own_computer::{self, literal, word};
use crate::actions::progress::StepState;
use crate::actions::runs::{RunDirs, stored_patch};
use crate::actions::{projects, waiting};
use crate::models::{AgentRun, CodeHost, Project, RunMode, RunStatus};
use crate::support::artifacts::{StoredChange, StoredChangeKind};

/// The longest first line of a commit that Git and the code hosts show whole.
const SUBJECT: usize = 72;

/// How far an approved change is in the folder it was made for, and what comes next.
#[derive(Debug, Serialize)]
pub struct Left {
    /// From the folder to the merge. Empty if the folder can't be read.
    pub steps: Vec<Step>,
    /// The branch the change is on, or the one it is to go on.
    pub branch: String,
    /// The branch it is to end up on, if that is still there.
    pub target: Option<String>,
    /// Whether the folder's own branch of that name has it, so that the next run starts from it.
    #[serde(skip)]
    pub here: bool,
    pub remote: Option<String>,
    /// The code host the remote is on, if it is one everybody uses.
    pub host: Option<CodeHost>,
    /// The files that aren't as they were approved.
    pub unlike: Vec<String>,
    /// Whether it is in the folder's files and not, or not all of it, staged for a commit.
    pub unstaged: bool,
    /// The next step, for whoever asked for the run. `None` once nothing is left.
    pub next: Option<Next>,
    /// One command that asks before each step that is left, for them as well.
    pub whole: Option<String>,
    /// How the folder gets from the run's branch back to where the work goes on, once the change
    /// is there.
    pub back: Option<Back>,
    /// Why the folder can't be read, in Git's words.
    pub unread: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Step {
    pub key: &'static str,
    pub state: StepState,
}

/// What its owner can do now. The commands name folders on this computer.
#[derive(Debug, Default, Serialize)]
pub struct Next {
    pub command: Option<String>,
    /// The commit in `command`, for someone who is asked for its words.
    #[serde(skip)]
    pub commit: Option<Commit>,
    /// Where they open a request on the code host.
    pub open: Option<Page>,
    /// How the folder hears of a merge on the code host.
    pub fetch: Option<String>,
    /// Merging it in the folder instead.
    pub merge: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub host: CodeHost,
    pub url: String,
}

/// A commit without its first line.
#[derive(Debug)]
pub struct Commit {
    command: String,
    /// The run's task, which the line is unless its owner has better words.
    pub usual: String,
}

impl Commit {
    /// The command that commits with `words`, whatever is in them.
    pub fn saying(&self, words: &str) -> String {
        format!("{} -m {}", self.command, word(Path::new(words)))
    }
}

/// The way back, as two commands: Git may keep a branch it isn't sure about, and the folder is
/// back all the same.
#[derive(Debug)]
pub struct Back {
    /// `None` if the folder is there already.
    pub switch: Option<String>,
    pub remove: String,
}

impl Serialize for Back {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // The page has the first one to show. A branch left behind is in nobody's way.
        self.switch.serialize(serializer)
    }
}

/// Where a change goes from its commit, as its owner chooses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Push,
    /// Into the branch it is for, in the folder.
    MergeHere,
    /// The form for a request on the code host.
    Open,
    /// Fetch, and see whether it is merged there.
    Look,
    Later,
}

/// Whether the change of `run` was approved for its owner to take home.
pub fn is_for(run: &AgentRun, project: &Project) -> bool {
    run.mode == RunMode::Build
        && run.status == RunStatus::Delivered
        && project.code_host == CodeHost::Local
        && run.patch.is_some()
}

/// How far the change of `run` is. Only for whoever asked for the run, which `mine` says, are
/// there commands, or why the folder can't be read: both name folders on this computer.
pub async fn left(run: &AgentRun, project: &Project, mine: bool) -> laravel::Result<Option<Left>> {
    if !is_for(run, project) {
        return Ok(None);
    }
    let Some(base) = run.base_commit.clone() else {
        return Ok(None);
    };
    let own = own_branch(run);
    let patch = stored_patch(run)?;
    let repo = PathBuf::from(&project.repo);
    let targets = [run.base_ref.clone(), project.default_branch.clone()];
    let branch = own.clone();
    let looked = task::spawn_blocking(move || {
        Standing::of(&Asked {
            repo: &repo,
            patch: &patch,
            base: &base,
            branch: &branch,
            targets: &targets.each_ref().map(String::as_str),
        })
    })
    .await?;

    let standing = match looked {
        Ok(standing) => standing,
        Err(_) if !mine => return Ok(None),
        // The folder may have moved, or this computer keeps Tollgate out of it. The command
        // still says what to do.
        Err(error) => {
            return Ok(take(run, project, None).map(|command| Left {
                steps: Vec::new(),
                branch: own,
                target: None,
                here: false,
                remote: None,
                host: None,
                unlike: Vec::new(),
                unstaged: false,
                next: Some(Next {
                    command: Some(command),
                    ..Next::default()
                }),
                whole: None,
                back: None,
                unread: Some(error.to_string()),
            }));
        }
    };
    let steps = steps(&standing);
    let next = steps
        .iter()
        .find(|step| step.state == StepState::Current)
        .filter(|_| mine)
        .map(|step| next(run, project, &standing, step.key));
    let whole = match next {
        Some(_) => Some(own_computer::typed("tollgate:take-home", run)?),
        None => None,
    };
    let back = (mine && next.is_none())
        .then(|| back(run, project, &standing))
        .flatten();
    Ok(Some(Left {
        steps,
        branch: standing.branch.unwrap_or(own),
        target: standing.target,
        here: standing.merged_here,
        host: standing
            .remote
            .as_ref()
            .and_then(|remote| projects::hosted_by(&remote.url))
            .map(|(host, _)| host),
        remote: standing.remote.map(|remote| remote.name),
        unlike: standing.unlike,
        unstaged: !standing.unstaged.is_empty(),
        next,
        whole,
        back,
        unread: None,
    }))
}

/// The steps there are in this folder. Without a remote nothing is pushed. Someone who merged
/// it in the folder pushes the branch it went to, after that.
fn steps(standing: &Standing) -> Vec<Step> {
    let taken = ("folder", standing.place != Place::Nowhere);
    let committed = ("committed", standing.place == Place::Committed);
    let pushed = standing.remote.as_ref().map(|_| ("pushed", standing.pushed));
    let merged = standing.target.as_ref().map(|_| ("merged", standing.merged));
    let (third, fourth) = match standing.merged && !standing.pushed {
        true => (merged, pushed),
        false => (pushed, merged),
    };
    let mut waits = false;
    let all = [Some(taken), Some(committed), third, fourth].into_iter().flatten();
    all.map(|(key, done)| {
        let state = match (done, waits) {
            (true, _) => StepState::Done,
            (false, false) => StepState::Current,
            (false, true) => StepState::Waiting,
        };
        waits |= !done;
        Step { key, state }
    })
    .collect()
}

fn next(run: &AgentRun, project: &Project, standing: &Standing, step: &str) -> Next {
    let repo = word(Path::new(&project.repo));
    let name = |text: &str| word(Path::new(text));
    // Git takes a name that starts with a dash for an option.
    let plain = |name: &&str| !name.starts_with('-');
    let remote = standing.remote.as_ref().filter(|remote| plain(&remote.name.as_str()));
    let target = standing.target.as_deref().filter(plain);
    // The branch it is on, unless it was put straight on the one it is for.
    let branch = standing.branch.as_deref().filter(plain);
    let merge = match (branch, target) {
        (Some(branch), Some(target)) if standing.target_here && standing.place == Place::Committed => Some(format!(
            "cd {repo} && git switch {} && git merge --no-edit {}",
            name(target),
            name(branch)
        )),
        _ => None,
    };
    match step {
        "folder" => Next {
            command: take(run, project, Some(standing)),
            ..Next::default()
        },
        "committed" => {
            let first = [
                branch
                    .filter(|_| !standing.checked_out)
                    .map(|branch| format!("git switch {}", name(branch))),
                stage(run, standing),
            ];
            let first: Vec<String> = first.into_iter().flatten().collect();
            let commit = Commit {
                command: match first.is_empty() {
                    true => format!("git -C {repo} commit"),
                    false => format!("cd {repo} && {} && git commit", first.join(" && ")),
                },
                usual: subject(run),
            };
            Next {
                command: Some(commit.saying(&commit.usual)),
                commit: Some(commit),
                ..Next::default()
            }
        }
        "pushed" => Next {
            command: remote.and_then(|remote| {
                let remote = name(&remote.name);
                match (standing.merged, branch, target) {
                    (true, _, Some(target)) => Some(format!("git -C {repo} push {remote} {}", name(target))),
                    (_, Some(branch), _) => Some(format!("git -C {repo} push -u {remote} {}", name(branch))),
                    _ => None,
                }
            }),
            merge: merge.filter(|_| !standing.merged),
            ..Next::default()
        },
        _ => match (remote, branch, target) {
            (Some(remote), branch, Some(target)) => Next {
                open: branch
                    .and_then(|branch| projects::request_page(&remote.url, branch, target))
                    .map(|(host, url)| Page { host, url }),
                fetch: Some(format!("git -C {repo} fetch {}", name(&remote.name))),
                merge,
                ..Next::default()
            },
            _ => Next {
                command: merge,
                ..Next::default()
            },
        },
    }
}

/// From the run's own branch to the one its change is on now, with what others did there since.
/// Only the branch Tollgate named is taken away, and only by Git's careful way of doing so.
/// `None` if the folder left that branch and removed it.
fn back(run: &AgentRun, project: &Project, standing: &Standing) -> Option<Back> {
    let own = own_branch(run);
    let target = standing.target.as_deref().filter(|target| !target.starts_with('-'))?;
    if standing.branch.as_ref() != Some(&own) || standing.place != Place::Committed {
        return None;
    }
    let repo = word(Path::new(&project.repo));
    let remote = standing.remote.as_ref().filter(|remote| !remote.name.starts_with('-'));
    let target = word(Path::new(target));
    let newest = remote.map_or(String::new(), |remote| {
        format!(" && git pull --ff-only {} {target}", word(Path::new(&remote.name)))
    });
    Some(Back {
        switch: standing
            .checked_out
            .then(|| format!("cd {repo} && git switch {target}{newest}")),
        remove: format!("git -C {repo} branch -d {own}"),
    })
}

/// What stages a change that is only in the folder's files. While nothing of it is staged that
/// is the approved patch itself, so whatever else is in those files stays out of the commit.
fn stage(run: &AgentRun, standing: &Standing) -> Option<String> {
    if standing.unstaged.is_empty() {
        return None;
    }
    let patch = RunDirs::delivered_patch(run.id);
    if standing.place == Place::Unstaged && patch.is_file() {
        return Some(format!("git apply --cached {}", word(&patch)));
    }
    let files = standing.unstaged.iter().map(|file| word(Path::new(&literal(file))));
    Some(format!("git add -- {}", files.collect::<Vec<_>>().join(" ")))
}

fn own_branch(run: &AgentRun) -> String {
    format!("tollgate/run-{}", run.id)
}

/// The run's task as the first line of a commit. A ticket's title can be a stranger's, so what
/// it hides is left out, and it is one word for the shell.
fn subject(run: &AgentRun) -> String {
    let Some(title) = ticket::headline(&waiting::title(run), 4 * SUBJECT) else {
        return format!("Tollgate run #{}", run.id);
    };
    if title.chars().count() <= SUBJECT {
        return title;
    }
    let mut subject = String::new();
    for word in title.split(' ') {
        if subject.chars().count() + word.chars().count() >= SUBJECT {
            break;
        }
        if !subject.is_empty() {
            subject.push(' ');
        }
        subject += word;
    }
    match subject.is_empty() {
        true => title.chars().take(SUBJECT).collect(),
        false => subject,
    }
}

/// The command that puts the approved change on a branch of its own in the folder, starting from
/// the commit it was made on. Tollgate writes the patch and leaves the repository itself to its
/// owner. `None` if the patch is gone.
///
/// Git adds no file whose name is taken. Where the disk ignores letter case, `foo.rs` is taken
/// while `Foo.rs` is there, even if the patch deletes that one, so such files come in a second
/// step.
fn take(run: &AgentRun, project: &Project, standing: Option<&Standing>) -> Option<String> {
    let patch = RunDirs::delivered_patch(run.id);
    if !patch.is_file() {
        return None;
    }
    let patch = word(&patch);
    let respelled = respelled(run.changes.as_ref().map_or(&[], |changes| &changes.0));
    let each = |option: &str| -> String {
        let options = respelled.iter().map(|name| format!("--{option}={name}"));
        options.map(|option| word(Path::new(&option)) + " ").collect()
    };
    let own = own_branch(run);
    // The branch can be there without the change, from an earlier try.
    let there = standing.is_some_and(|standing| standing.branch.as_ref() == Some(&own));
    let switch = match there {
        true => format!("git switch {own}"),
        false => format!("git switch -c {own} {}", run.base_commit.as_deref()?),
    };
    let mut command = format!(
        "cd {} && {switch} && git apply --index {}{patch}",
        word(Path::new(&project.repo)),
        each("exclude"),
    );
    if !respelled.is_empty() {
        command += &format!(" && git apply --index {}{patch}", each("include"));
    }
    Some(command)
}

/// Patterns for `git apply` that match the files `changes` adds under the name of one it
/// deletes, but for letter case: the file, or everything in the folder that was renamed.
fn respelled(changes: &[StoredChange]) -> BTreeSet<String> {
    let paths = |kind| {
        let of_kind = changes.iter().filter(move |change| change.kind == kind);
        of_kind.map(|change| change.path.as_str())
    };
    let deleted: BTreeMap<String, &str> = paths(StoredChangeKind::Deleted)
        .map(|path| (fold_path(path), path))
        .collect();
    paths(StoredChangeKind::Added)
        .filter_map(|path| {
            let old = deleted.get(&fold_path(path))?;
            let same = path.split('/').zip(old.split('/')).take_while(|(new, old)| new == old);
            let at = same.count();
            let name = literal(&path.split('/').take(at + 1).collect::<Vec<_>>().join("/"));
            Some(match path.split('/').count() > at + 1 {
                true => name + "/*",
                false => name,
            })
        })
        .collect()
}
