//! How far an approved change has got in the repository of whoever takes it home: whether it
//! is staged, committed, pushed and merged there, and whether it is still what was approved.
//!
//! A change for a folder on someone's computer is handed over as a patch, and everything after
//! that is up to them. This only looks: Git reads the branches, the commits and the index, starts
//! nothing the repository names and reaches no server. What happened on a code host shows once its
//! owner fetched.
//!
//! In the work tree it reads only the files of the change, and only while the change is in no
//! commit and not all of it in the index. Their bytes are compared as they are. Git would have a
//! program of the repository's choice convert them first, so files that such a program converts
//! are not recognized before they are staged.
//!
//! A change is known by what it does to each file, not by a commit: a squash, a rebase or a
//! cherry-pick makes another commit of the same change, on newer code. Two changes to a file are
//! the same if they take out and put in the same lines between the same three lines around them,
//! wherever in the file that is, which is how Git's own `patch-id --verbatim` tells.
//!
//! It only reports, like [`audit`](crate::audit).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::git;
use crate::hash::{Digest, Sha256};
use crate::patch::{Patch, parts_of};
use crate::tree::is_executable;
use crate::{Error, Result};

/// The most commits that are searched for the change, newest first.
const SEARCHED: usize = 300;

/// How many commits Git compares at a time.
const AT_ONCE: usize = 25;

/// The most files a search names. A commit with the change touches every one of its files.
const NAMED: usize = 50;

/// What to look for, and where.
#[derive(Clone, Copy, Debug)]
pub struct Asked<'a> {
    /// The folder of the repository.
    pub repo: &'a Path,
    /// The approved change.
    pub patch: &'a Patch,
    /// The full ID of the commit it was made on.
    pub base: &'a str,
    /// The branch its owner is told to put it on.
    pub branch: &'a str,
    /// Where it is to end up. The first that names a branch counts.
    pub targets: &'a [&'a str],
}

/// Where the change is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Not in the repository, as far as Git can tell.
    Nowhere,
    /// In the files of the folder, and nothing of it in the index.
    Unstaged,
    /// In the index, for the next commit, or a part of it.
    Staged,
    /// In a commit.
    Committed,
}

/// A remote of the repository, and the address Git pushes to there, as it is configured.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    /// Its name, such as `origin`.
    pub name: String,
    /// Its address, which may hold a sign-in: never show it as it is.
    pub url: String,
}

/// How far the change has got.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    /// Where it is.
    pub place: Place,
    /// The local branch that has it, or that is there for it. `None` if there is none, or if
    /// only the branch it was meant for has it.
    pub branch: Option<String>,
    /// Whether that branch is checked out in the folder.
    pub checked_out: bool,
    /// The files that aren't as they were approved, changed besides or left out, in order.
    /// Empty for a merged change that Git can't tell apart from other work any more.
    pub unlike: Vec<String>,
    /// The files that are as they were approved in the folder, but not in the index, in order.
    /// Empty once the change is committed.
    pub unstaged: Vec<String>,
    /// Where its owner pushes to, if anywhere.
    pub remote: Option<Remote>,
    /// Whether a remote had all of it when its owner last pushed or fetched.
    pub pushed: bool,
    /// The branch it is to end up on, if one of those asked about is there.
    pub target: Option<String>,
    /// Whether there is a local branch of that name, and not only one on a remote.
    pub target_here: bool,
    /// Whether that branch has it, here or on a remote.
    pub merged: bool,
    /// Whether the local branch of that name has it, so that a run started now builds on it.
    pub merged_here: bool,
}

impl Standing {
    /// Looks how far the change `asked` about has got.
    pub fn of(asked: &Asked<'_>) -> Result<Standing> {
        let patch = asked.patch.bytes();
        let wanted = files(patch);
        if wanted.is_empty() {
            return Err(refused("the change is empty"));
        }
        let folder = Folder::open(asked.repo, asked.base)?;
        let target = folder.target(asked.targets, asked.branch);
        let ends = target.as_deref().map(|name| folder.named(name)).unwrap_or_default();

        let found = match folder.on_branch(asked.branch, &wanted, &ends)? {
            Some(found) => found,
            None => match folder.elsewhere(asked.branch, &wanted, &ends)? {
                Some(found) => found,
                None => folder.uncommitted(asked.branch, &wanted, patch)?,
            },
        };
        let merged = match &found.commit {
            None => false,
            Some(commit) => folder.holds(&ends, commit)? || folder.search(&ends, &wanted)?.is_some(),
        };
        let here: Vec<String> = ends.iter().filter(|end| end.starts_with(HEADS)).cloned().collect();
        let merged_here = match &found.commit {
            Some(commit) if merged => folder.holds(&here, commit)? || folder.search(&here, &wanted)?.is_some(),
            _ => false,
        };
        let pushed = match &found.tip {
            None => false,
            Some(tip) => folder.on_remote(tip)? || (merged && folder.squashed_on_remote(&ends, &wanted)?),
        };
        Ok(Standing {
            place: found.place,
            checked_out: found.branch.is_some() && found.branch == folder.head,
            branch: found.branch,
            unlike: found.unlike,
            unstaged: found.unstaged,
            remote: folder.remote(target.as_deref())?,
            pushed,
            target_here: target.as_deref().is_some_and(|name| folder.refs.contains(&local(name))),
            target,
            merged,
            merged_here,
        })
    }
}

/// What each file's part of a patch does, by the names Git gives the file.
type Files = BTreeMap<String, Digest>;

/// Where the change was found.
struct Found {
    place: Place,
    branch: Option<String>,
    unlike: Vec<String>,
    unstaged: Vec<String>,
    /// The commit that has it.
    commit: Option<String>,
    /// The last commit of the branch that has it, or that commit.
    tip: Option<String>,
}

/// The repository, and the names there are in it.
struct Folder<'a> {
    repo: &'a Path,
    base: &'a str,
    /// Every branch and every branch of a remote, by its full name.
    refs: BTreeSet<String>,
    remotes: Vec<String>,
    /// The branch that is checked out.
    head: Option<String>,
}

const HEADS: &str = "refs/heads/";
const REMOTES: &str = "refs/remotes/";

fn local(branch: &str) -> String {
    format!("{HEADS}{branch}")
}

impl<'a> Folder<'a> {
    fn open(repo: &'a Path, base: &'a str) -> Result<Folder<'a>> {
        let id = matches!(base.len(), 40 | 64) && base.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        if !id {
            return Err(refused("the commit the change was made on is not a full commit ID"));
        }
        let mut folder = Folder {
            repo,
            base,
            refs: BTreeSet::new(),
            remotes: Vec::new(),
            head: None,
        };
        folder.git(&["cat-file", "-e", &format!("{base}^{{commit}}")])?;
        folder.refs = folder
            .lines(&["for-each-ref", "--format=%(refname)", HEADS, REMOTES])?
            .into_iter()
            .collect();
        folder.remotes = folder.lines(&["remote"])?;
        // A folder can stand on a commit instead of a branch, which Git calls a failure.
        let head = folder.lines(&["symbolic-ref", "--quiet", "HEAD"]).unwrap_or_default();
        folder.head = head.first().and_then(|name| name.strip_prefix(HEADS)).map(String::from);
        Ok(folder)
    }

    fn git(&self, args: &[&str]) -> Result<Vec<u8>> {
        self.fed(args, None)
    }

    fn fed(&self, args: &[&str], input: Option<&[u8]>) -> Result<Vec<u8>> {
        let mut command = git::looking(self.repo);
        command.args(args);
        git::output(command, &format!("git {}", args[0]), input)
    }

    fn lines(&self, args: &[&str]) -> Result<Vec<String>> {
        let output = self.git(args)?;
        Ok(String::from_utf8_lossy(&output).lines().map(String::from).collect())
    }

    /// The short name of the first of `names` that is a branch, here or on a remote, and not
    /// the change's own. `HEAD` is whatever is checked out today, so it names nothing.
    fn target(&self, names: &[&str], own: &str) -> Option<String> {
        names.iter().find_map(|name| {
            let name = name.strip_prefix(HEADS).unwrap_or(name);
            let name = name.strip_prefix(REMOTES).unwrap_or(name);
            let on_remote = self.remotes.iter().find_map(|remote| {
                let rest = name.strip_prefix(remote.as_str())?.strip_prefix('/')?;
                self.refs.contains(&format!("{REMOTES}{name}")).then_some(rest)
            });
            let name = match self.refs.contains(&local(name)) {
                true => name,
                false => on_remote.unwrap_or(name),
            };
            (!matches!(name, "HEAD" | "@") && name != own && !self.named(name).is_empty()).then(|| name.to_string())
        })
    }

    /// The branch `name`, here and on every remote, by its full names.
    fn named(&self, name: &str) -> Vec<String> {
        let there = self.remotes.iter().map(|remote| format!("{REMOTES}{remote}/{name}"));
        std::iter::once(local(name))
            .chain(there)
            .filter(|full| self.refs.contains(full))
            .collect()
    }

    /// The change on the branch made for it, or `None` if it isn't there.
    fn on_branch(&self, branch: &str, wanted: &Files, ends: &[String]) -> Result<Option<Found>> {
        if !self.refs.contains(&local(branch)) {
            return Ok(None);
        }
        self.committed_on(branch, wanted, ends)
    }

    /// The change in the commits of `branch`, exactly or with something else about it.
    fn committed_on(&self, branch: &str, wanted: &Files, ends: &[String]) -> Result<Option<Found>> {
        let full = local(branch);
        let tip = self.lines(&["rev-parse", "--verify", "--quiet", &full])?.concat();
        // What is the branch's own starts where it left the one it goes to. Once that one has
        // all of it, nothing says any more which work was its own.
        let left = match ends.is_empty() {
            true => None,
            false => self.left_at(&tip, ends)?.filter(|commit| *commit != tip),
        };
        let own = left.is_some() || ends.is_empty();
        let from = left.as_deref().unwrap_or(self.base);
        let there = files(&self.git(&[&["diff-tree"], DIFF, &[from, &tip]].concat())?);
        let commit = self.search(&[full], wanted)?;
        let some = wanted.keys().any(|file| there.contains_key(file));
        let every = wanted.keys().all(|file| there.contains_key(file));
        if commit.is_none() && !(if own { some } else { every }) {
            return Ok(None);
        }
        Ok(Some(Found {
            place: Place::Committed,
            branch: Some(branch.to_string()),
            unlike: match own {
                true => unlike(wanted, &there),
                false => Vec::new(),
            },
            unstaged: Vec::new(),
            commit: Some(commit.unwrap_or_else(|| tip.clone())),
            tip: Some(tip),
        }))
    }

    /// The last commit that `tip` and one of `ends` have in common, the nearest to `tip`.
    fn left_at(&self, tip: &str, ends: &[String]) -> Result<Option<String>> {
        let mut nearest: Option<(usize, String)> = None;
        for end in ends {
            // Two branches without a common commit make Git fail.
            let Some(at) = self.lines(&["merge-base", tip, end]).unwrap_or_default().pop() else {
                continue;
            };
            let away = self.lines(&["rev-list", "--count", &format!("{at}..{tip}")])?.concat();
            let away = away.parse().unwrap_or(usize::MAX);
            if nearest.as_ref().is_none_or(|(steps, _)| away < *steps) {
                nearest = Some((away, at));
            }
        }
        Ok(nearest.map(|(_, at)| at))
    }

    /// The change on a branch of another name, or on the one it goes to.
    fn elsewhere(&self, own: &str, wanted: &Files, ends: &[String]) -> Result<Option<Found>> {
        let heads: Vec<String> = self
            .refs
            .iter()
            .filter(|name| name.starts_with(HEADS))
            .cloned()
            .collect();
        let mut places = self.named(own);
        places.extend(ends.iter().cloned());
        for among in [heads, places] {
            let Some(commit) = self.search(&among, wanted)? else {
                continue;
            };
            let has = self.having(&commit, HEADS)?;
            let branch = (has
                .iter()
                .find(|name| self.head.as_deref().map(local).as_ref() == Some(*name)))
            .or(has.first())
            .filter(|_| !ends.iter().any(|end| has.contains(end)))
            .and_then(|name| name.strip_prefix(HEADS));
            if let Some(branch) = branch
                && let Some(found) = self.committed_on(branch, wanted, ends)?
            {
                return Ok(Some(found));
            }
            return Ok(Some(Found {
                place: Place::Committed,
                branch: None,
                unlike: Vec::new(),
                unstaged: Vec::new(),
                tip: Some(commit.clone()),
                commit: Some(commit),
            }));
        }
        Ok(None)
    }

    /// The change in the index, in the files of the folder, or in neither.
    fn uncommitted(&self, own: &str, wanted: &Files, patch: &[u8]) -> Result<Found> {
        let staged = files(&self.git(&[&["diff-index", "--cached"], DIFF, &["HEAD"]].concat())?);
        let is_staged = |file: &str| staged.get(file) == wanted.get(file);
        let missing = wanted
            .keys()
            .map(String::as_str)
            .filter(|file| !is_staged(file))
            .collect();
        let (mut unstaged, told) = self.as_approved(patch, &missing)?;
        let begun = wanted.keys().any(|file| staged.contains_key(file));
        let is_there = match self.head.as_deref() == Some(own) {
            // A file that is only gone says nothing: a sparse checkout leaves files out.
            true => begun || told,
            // Anywhere else, only the change itself is taken for it.
            false => unstaged.len() == missing.len(),
        };
        if !is_there {
            unstaged.clear();
        }
        let own_branch = self.refs.contains(&local(own)).then(|| own.to_string());
        Ok(Found {
            place: match (is_there, begun) {
                (true, true) => Place::Staged,
                (true, false) => Place::Unstaged,
                (false, _) => Place::Nowhere,
            },
            branch: own_branch.or_else(|| self.head.clone().filter(|_| is_there)),
            unlike: match (is_there, begun) {
                (true, true) => {
                    let mut unlike = unlike(wanted, &staged);
                    unlike.retain(|file| !unstaged.contains(file));
                    unlike
                }
                // Staged for the next commit, which the change goes into as it was approved.
                (true, false) => staged.into_keys().collect(),
                (false, _) => Vec::new(),
            },
            unstaged,
            commit: None,
            tip: None,
        })
    }

    /// Those of `files` that lie in the folder exactly as `patch` leaves them, in order, and
    /// whether any of them is more than a file that is gone.
    fn as_approved(&self, patch: &[u8], files: &BTreeSet<&str>) -> Result<(Vec<String>, bool)> {
        let ends: BTreeMap<String, End> = parts_of(patch, b"diff --git ")
            .unwrap_or_default()
            .into_iter()
            .filter_map(|part| Some((name_in(part), end_of(part, self.base.len())?)))
            .filter(|(file, _)| files.contains(file.as_str()))
            .collect();
        // A bare repository has no files.
        let Some(top) = self.lines(&["rev-parse", "--show-toplevel"]).unwrap_or_default().pop() else {
            return Ok((Vec::new(), false));
        };
        let top = Path::new(&top);
        // Git reads the names it hashes line by line.
        let read: Vec<(&String, &str, String)> = ends
            .iter()
            .filter_map(|(file, end)| {
                let End::File { id, executable } = end else { return None };
                let path = plain_file(top, file, *executable)?;
                (!path.contains('\n')).then_some((file, id.as_str(), path))
            })
            .collect();
        let mut found: BTreeSet<&String> = BTreeSet::new();
        if !read.is_empty() {
            let paths: String = read.iter().map(|(_, _, path)| format!("{path}\n")).collect();
            // One that is gone again, or that nobody may read, is no reason not to answer.
            let ids = self
                .fed(
                    &["hash-object", "--no-filters", "--stdin-paths"],
                    Some(paths.as_bytes()),
                )
                .unwrap_or_default();
            let ids = String::from_utf8_lossy(&ids);
            let same = read.iter().zip(ids.lines()).filter(|((_, id, _), there)| id == there);
            found.extend(same.map(|((file, ..), _)| *file));
        }
        let told = !found.is_empty();
        let gone = ends
            .iter()
            .filter(|(file, end)| **end == End::Gone && top.join(file).symlink_metadata().is_err());
        found.extend(gone.map(|(file, _)| file));
        Ok((found.into_iter().cloned().collect(), told))
    }

    /// The newest commit on `ends` after the base that makes the change, whatever else it
    /// makes.
    fn search(&self, ends: &[String], wanted: &Files) -> Result<Option<String>> {
        if ends.is_empty() {
            return Ok(None);
        }
        let paths: Vec<&str> = wanted.keys().take(NAMED).map(String::as_str).collect();
        let most = format!("--max-count={SEARCHED}");
        let not_before = format!("^{}", self.base);
        let ends: Vec<&str> = ends.iter().map(String::as_str).collect();
        let commits = self.lines(
            &[
                &["rev-list", "--no-merges", &most],
                ends.as_slice(),
                &[&not_before, "--"],
                &paths,
            ]
            .concat(),
        )?;
        for some in commits.chunks(AT_ONCE) {
            let compared = self.fed(
                &[
                    &["diff-tree", "--stdin", "--pretty=tformat:commit %H"],
                    DIFF,
                    &["--"],
                    &paths,
                ]
                .concat(),
                Some((some.join("\n") + "\n").as_bytes()),
            )?;
            for commit in parts_of(&compared, b"commit ").unwrap_or_default() {
                let (name, change) = split_line(commit);
                let makes = files(change.trim_ascii_start());
                if !paths.iter().all(|path| makes.get(*path) == wanted.get(*path)) {
                    continue;
                }
                let name = String::from_utf8_lossy(&name[b"commit ".len()..]).trim().to_string();
                if wanted.len() <= NAMED || self.makes_all(&name, wanted)? {
                    return Ok(Some(name));
                }
            }
        }
        Ok(None)
    }

    fn makes_all(&self, commit: &str, wanted: &Files) -> Result<bool> {
        let makes = files(&self.git(&[&["diff-tree", "--no-commit-id"], DIFF, &[commit]].concat())?);
        Ok(wanted.iter().all(|(path, what)| makes.get(path) == Some(what)))
    }

    /// The names under `within` that have `commit`.
    fn having(&self, commit: &str, within: &str) -> Result<Vec<String>> {
        self.lines(&["for-each-ref", "--format=%(refname)", "--contains", commit, within])
    }

    fn holds(&self, ends: &[String], commit: &str) -> Result<bool> {
        let has: Vec<String> = [self.having(commit, HEADS)?, self.having(commit, REMOTES)?].concat();
        Ok(ends.iter().any(|end| has.contains(end)))
    }

    fn on_remote(&self, commit: &str) -> Result<bool> {
        Ok(!self.having(commit, REMOTES)?.is_empty())
    }

    /// Whether a remote has the change as another commit, on the branch it goes to.
    fn squashed_on_remote(&self, ends: &[String], wanted: &Files) -> Result<bool> {
        let there: Vec<String> = ends.iter().filter(|end| end.starts_with(REMOTES)).cloned().collect();
        Ok(self.search(&there, wanted)?.is_some())
    }

    /// Where its owner pushes to: where Git is told to, or where `target` comes from, or
    /// `origin`, or the first there is.
    fn remote(&self, target: Option<&str>) -> Result<Option<Remote>> {
        // Git fails for a setting that isn't there.
        let told = |key: &str| self.lines(&["config", "--get", key]).unwrap_or_default().pop();
        let name = told("remote.pushDefault")
            .into_iter()
            .chain(target.and_then(|branch| told(&format!("branch.{branch}.remote"))))
            .chain(["origin".to_string()])
            .find(|name| self.remotes.contains(name))
            .or_else(|| self.remotes.first().cloned());
        let Some(name) = name else {
            return Ok(None);
        };
        let url = self.lines(&["remote", "get-url", "--push", &name])?;
        Ok(url.into_iter().next().map(|url| Remote { name, url }))
    }
}

/// Compares files as [`Patch::build`] does, whatever the repository's settings say.
const DIFF: &[&str] = &[
    "-r",
    "--patch",
    "--unified=3",
    "--inter-hunk-context=0",
    "--diff-algorithm=default",
    "--indent-heuristic",
    "--binary",
    "--full-index",
    "--no-renames",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--no-relative",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];

/// The files that are not in both, or not the same.
fn unlike(wanted: &Files, there: &Files) -> Vec<String> {
    let every: BTreeSet<&String> = wanted.keys().chain(there.keys()).collect();
    let other = every.into_iter().filter(|file| wanted.get(*file) != there.get(*file));
    other.cloned().collect()
}

/// What `patch` does to each file it names.
fn files(patch: &[u8]) -> Files {
    let parts = parts_of(patch, b"diff --git ").unwrap_or_default();
    parts.into_iter().map(|part| (name_in(part), what(part))).collect()
}

/// What a patch leaves of a file.
#[derive(Debug, PartialEq, Eq)]
enum End {
    Gone,
    /// The object ID of its contents, and whether it may be started.
    File {
        id: String,
        executable: bool,
    },
}

/// What one file's part of a patch leaves. `None` if it doesn't say in IDs of `length`.
fn end_of(part: &[u8], length: usize) -> Option<End> {
    let (mut id, mut mode) = (None, None);
    let (_, mut rest) = split_line(part);
    while !rest.is_empty() {
        let (line, after) = split_line(rest);
        let line = std::str::from_utf8(line).ok()?.trim_end();
        if line.starts_with("deleted file mode ") {
            return Some(End::Gone);
        } else if let Some(new) = line
            .strip_prefix("new file mode ")
            .or_else(|| line.strip_prefix("new mode "))
        {
            mode = Some(new);
        } else if let Some(ids) = line.strip_prefix("index ") {
            let (_, new) = ids.split_once("..")?;
            let (new, kept) = new.split_once(' ').map_or((new, None), |(new, mode)| (new, Some(mode)));
            id = Some(new);
            mode = mode.or(kept);
        } else if !line.starts_with("old mode ") {
            break;
        }
        rest = after;
    }
    let id = id.filter(|id| id.len() == length)?.to_string();
    Some(End::File {
        id,
        executable: mode == Some("100755"),
    })
}

/// Where `file` lies under `top`, if it is a plain file there, through no link, and may be
/// started or not as `executable` says.
fn plain_file(top: &Path, file: &str, executable: bool) -> Option<String> {
    let mut path = top.to_path_buf();
    let mut parts = file.split('/').peekable();
    while let Some(part) = parts.next() {
        if matches!(part, "" | "." | "..") {
            return None;
        }
        path.push(part);
        let there = path.symlink_metadata().ok()?;
        let fits = match parts.peek() {
            Some(_) => there.is_dir(),
            None => there.is_file() && is_executable(&there) == executable,
        };
        if !fits {
            return None;
        }
    }
    path.into_os_string().into_string().ok()
}

/// What one file's part of a patch does: every line but its first, without the object IDs and
/// without where in the file each hunk is. Both are different on newer code.
fn what(part: &[u8]) -> Digest {
    let mut hash = Sha256::new();
    let (_, mut rest) = split_line(part);
    while !rest.is_empty() {
        let (line, after) = split_line(rest);
        if line.starts_with(b"@@ ") {
            hash.update(b"@@\n");
        } else if !line.starts_with(b"index ") {
            hash.update(line);
        }
        rest = after;
    }
    hash.finalize()
}

/// The first line of `text`, with its end, and what follows it.
fn split_line(text: &[u8]) -> (&[u8], &[u8]) {
    let end = text
        .iter()
        .position(|byte| *byte == b'\n')
        .map_or(text.len(), |at| at + 1);
    text.split_at(end)
}

/// The path in `diff --git a/path b/path`. Without renames both are the same one.
fn name_in(part: &[u8]) -> String {
    let (line, _) = split_line(part);
    let line = String::from_utf8_lossy(line);
    let both = line.trim_end_matches('\n').strip_prefix("diff --git ").unwrap_or(&line);
    // Half of what is left without the space between them, which is one byte.
    let one = both.get(..both.len().saturating_sub(1) / 2).unwrap_or(both);
    let one = match one.strip_prefix('"').and_then(|quoted| quoted.strip_suffix('"')) {
        Some(quoted) => unquoted(quoted),
        None => one.to_string(),
    };
    one.strip_prefix("a/").unwrap_or(&one).to_string()
}

/// `quoted`, which Git wrote as C writes text, as it is.
fn unquoted(quoted: &str) -> String {
    let mut bytes = Vec::with_capacity(quoted.len());
    let mut rest = quoted.bytes().peekable();
    while let Some(byte) = rest.next() {
        if byte != b'\\' {
            bytes.push(byte);
            continue;
        }
        let Some(escaped) = rest.next() else { break };
        bytes.push(match escaped {
            b'0'..=b'7' => {
                let mut value = u32::from(escaped - b'0');
                for _ in 0..2 {
                    if let Some(digit) = rest.next_if(|byte| matches!(byte, b'0'..=b'7')) {
                        value = value * 8 + u32::from(digit - b'0');
                    }
                }
                value as u8
            }
            b'a' => 7,
            b'b' => 8,
            b't' => b'\t',
            b'n' => b'\n',
            b'v' => 11,
            b'f' => 12,
            b'r' => b'\r',
            other => other,
        });
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn refused(reason: &str) -> Error {
    Error::Command {
        command: "look".into(),
        message: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_as_git_writes_them() {
        for (line, name) in [
            ("diff --git a/src/lib.rs b/src/lib.rs\n", "src/lib.rs"),
            ("diff --git a/a b/c b/a b/c\n", "a b/c"),
            (
                "diff --git \"a/\\303\\251 \\\"b\\\".md\" \"b/\\303\\251 \\\"b\\\".md\"\n",
                "é \"b\".md",
            ),
            ("diff --git \"a/tab\\there\" \"b/tab\\there\"", "tab\there"),
        ] {
            assert_eq!(name_in(line.as_bytes()), name);
        }
        // Whatever it is given, it answers.
        for odd in ["", "\n", "diff --git ", "diff --git \"\\", "diff --git é", "\\"] {
            name_in(odd.as_bytes());
            unquoted(odd);
        }
    }

    #[test]
    fn a_change_is_the_same_anywhere_in_the_file() {
        let at = |line: u32, index: &str, new: &str| {
            format!("diff --git a/x b/x\n{index}--- a/x\n+++ b/x\n@@ -{line},2 +{line},2 @@ fn a\n one\n-two\n+{new}\n")
        };
        let same = |a: &str, b: &str| files(a.as_bytes()) == files(b.as_bytes());
        let one = at(1, "index 1111..2222 100644\n", "TWO");
        assert!(same(&one, &at(40, "index 3333..4444 100644\n", "TWO")));
        assert!(!same(&one, &at(1, "index 1111..2222 100644\n", "TWO ")));
        // Lines of the file that look like Git's own count.
        assert!(!same(&one, &(one.clone() + " @@ one\n")));
        assert!(!same(&(one.clone() + "+@@ one\n"), &(one + "+@@ two\n")));
    }
}
