//! Sealing: the exact source an agent starts from.
//!
//! A [`Seal`] is one commit's tree, written out byte for byte, plus only the uncommitted
//! paths a person named. Untracked files never slip in unless named, and nothing from
//! the repository decides what gets sealed.
//!
//! Files come straight from Git's object store (`git ls-tree` and `git cat-file`), not
//! from `git archive`: `git archive` applies the repository's own `export-ignore` and
//! `export-subst` attributes, so a `.gitattributes` file could hide tests from the seal
//! or rewrite file contents. See docs/DECISIONS.md, 0006.
//!
//! A commit can also hold links to commits of other repositories: submodules, or
//! repositories someone committed by accident. The files behind them aren't in the commit,
//! so a seal leaves the links out and names them in [`Seal::submodules`]. No change may
//! touch one (see [`crate::scope::submodules_touched`]). See docs/DECISIONS.md, 0087.
//!
//! Git runs without the caller's `GIT_*` environment, with replace objects and
//! fsmonitor turned off, and only with read-only plumbing commands, so no hook, filter
//! or helper configured for the repository runs.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::thread;

use crate::git;
use crate::glob::{self, normalize_path};
use crate::hash::Digest;
use crate::rules::ALWAYS_PROTECTED;
use crate::scope;
use crate::tree::{
    self, Manifest, copy_entry, copy_file, is_executable, make_symlink, place, refuse_git_dir, set_executable,
};
use crate::{Error, Result};

/// A sealed source tree.
#[derive(Clone, Debug)]
pub struct Seal {
    /// The full commit id the tree was taken from.
    pub base_commit: String,
    /// Uncommitted paths applied on top of the commit, in path order.
    pub included: Vec<String>,
    /// Every file and symlink in the sealed tree.
    pub manifest: Manifest,
    /// The paths in the commit that link to other repositories, in path order. The sealed
    /// tree holds nothing at or under them.
    pub submodules: Vec<String>,
    /// Where the sealed tree is kept. Nothing may write to it after sealing.
    pub dir: PathBuf,
}

impl Seal {
    /// Writes the tree of `base` from the repository at `repo` into `dest`, then applies
    /// the uncommitted paths in `include` from the work tree.
    ///
    /// `include` names files, never directories or patterns. A named path that is gone
    /// from the work tree is removed from the seal. Paths under `.git` or `.tollgate`
    /// are refused: rules and Git internals never come from uncommitted changes.
    ///
    /// `dest` must not exist yet. If sealing fails, nothing is left behind.
    pub fn create(repo: &Path, base: &str, include: &[&str], dest: &Path) -> Result<Seal> {
        let included = check_includes(include)?;
        let base_commit = resolve_commit(repo, base)?;
        if !included.is_empty() {
            check_top_level(repo)?;
        }

        fs::create_dir(dest).map_err(|e| Error::io(dest.display().to_string(), e))?;
        let built = export(repo, &base_commit, dest).and_then(|submodules| {
            for path in &included {
                if scope::submodule_at(&submodules, path).is_some() {
                    return Err(elsewhere(path));
                }
                apply(repo, dest, path)?;
            }
            Ok((Manifest::scan(dest)?, submodules))
        });
        match built {
            Ok((manifest, submodules)) => Ok(Seal {
                base_commit,
                included,
                manifest,
                submodules,
                dir: dest.to_path_buf(),
            }),
            Err(error) => {
                let _ = tree::remove_tree(dest);
                Err(error)
            }
        }
    }

    /// The tree hash of the sealed source, as recorded in the candidate.
    pub fn tree_hash(&self) -> Digest {
        self.manifest.tree_hash()
    }

    /// Copies the sealed tree into `dest`, which must not exist yet, for an agent or a
    /// verification run. Fails, leaving nothing behind, if the sealed tree on disk no
    /// longer matches the seal.
    pub fn restore(&self, dest: &Path) -> Result<()> {
        let copy = tree::copy_tree(&self.dir, dest)?;
        let same = same_tree(&self.manifest, &copy);
        if same.is_err() {
            let _ = tree::remove_tree(dest);
        }
        same
    }

    /// Reads the sealed tree on disk again and fails if it no longer matches the seal.
    pub(crate) fn check(&self) -> Result<()> {
        same_tree(&self.manifest, &Manifest::scan(&self.dir)?)
    }

    /// Copies what was sealed at `paths` into `dest`, which must not exist yet, and returns
    /// its manifest. A path the seal doesn't hold is left out. Fails if the copy is not what
    /// was sealed there; the caller removes `dest`.
    pub(crate) fn restore_only<'a>(&self, paths: impl Iterator<Item = &'a str>, dest: &Path) -> Result<Manifest> {
        fs::create_dir(dest).map_err(|e| Error::io(dest.display().to_string(), e))?;
        let mut sealed = Manifest::new();
        for path in paths {
            let Some(entry) = self.manifest.get(path) else {
                continue;
            };
            sealed.insert(path, *entry)?;
            let from = self.dir.join(path);
            let metadata = fs::symlink_metadata(&from).map_err(|e| Error::io(from.display().to_string(), e))?;
            copy_entry(&from, &metadata, &place(dest, path)?)?;
        }
        same_tree(&sealed, &Manifest::scan(dest)?)?;
        Ok(sealed)
    }
}

/// Refuses `found`, read from disk, unless it is what was `sealed`.
fn same_tree(sealed: &Manifest, found: &Manifest) -> Result<()> {
    let (expected, actual) = (sealed.tree_hash(), found.tree_hash());
    if actual != expected {
        return Err(Error::TreeMismatch {
            what: "sealed tree",
            expected: expected.to_hex(),
            actual: actual.to_hex(),
        });
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    File { executable: bool },
    Symlink,
    Submodule,
}

struct TreeEntry {
    kind: Kind,
    object: String,
    path: String,
}

fn check_includes(include: &[&str]) -> Result<Vec<String>> {
    let never = glob::patterns(ALWAYS_PROTECTED)?;
    let mut paths = Vec::new();
    for raw in include {
        let path = normalize_path(raw)?;
        refuse_git_dir(&path)?;
        if glob::first_match(&never, &path).is_some() {
            return Err(Error::InvalidPath {
                path,
                reason: "Git internals and .tollgate settings never come from uncommitted changes",
            });
        }
        paths.push(path);
    }
    paths.sort();
    paths.dedup();
    Ok(paths)
}

fn run_git(repo: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let mut command = git::in_repo(repo);
    command.args(args);
    git::output(command, &format!("git {}", args[0]), None)
}

fn resolve_commit(repo: &Path, base: &str) -> Result<String> {
    let invalid = |message: &str| Error::Command {
        command: "git rev-parse".to_string(),
        message: format!("{base:?} {message}"),
    };
    if base.is_empty() || base.starts_with('-') || base.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(invalid("is not a revision"));
    }
    let output = run_git(
        repo,
        &["rev-parse", "--verify", "--quiet", &format!("{base}^{{commit}}")],
    )
    .map_err(|error| match error {
        // Asked to be quiet, Git says nothing about a name it doesn't know.
        Error::Command { message, .. } if message.starts_with("exit status") => {
            invalid("is no branch, tag or commit there")
        }
        error => error,
    })?;
    let id = String::from_utf8_lossy(&output).trim().to_string();
    if !is_object_id(&id) {
        return Err(invalid("did not resolve to a commit id"));
    }
    Ok(id)
}

fn is_object_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn check_top_level(repo: &Path) -> Result<()> {
    let output = run_git(repo, &["rev-parse", "--show-toplevel"])?;
    let top = PathBuf::from(String::from_utf8_lossy(&output).trim());
    let same = match (fs::canonicalize(&top), fs::canonicalize(repo)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if !same {
        return Err(Error::InvalidPath {
            path: repo.display().to_string(),
            reason: "uncommitted paths can only be taken from the top of a work tree",
        });
    }
    Ok(())
}

/// Writes the files and symlinks of `commit` into `dest` and returns its links to other
/// repositories, in path order.
fn export(repo: &Path, commit: &str, dest: &Path) -> Result<Vec<String>> {
    let listing = run_git(repo, &["ls-tree", "-r", "-z", "--full-tree", commit])?;
    let entries = listing
        .split(|b| *b == 0)
        .filter(|record| !record.is_empty())
        .map(parse_tree_entry)
        .collect::<Result<Vec<_>>>()?;
    let (links, entries): (Vec<_>, Vec<_>) = entries.into_iter().partition(|entry| entry.kind == Kind::Submodule);
    let submodules: BTreeSet<String> = links.into_iter().map(|link| link.path).collect();
    // Git never writes a tree with files where a link is, but one can be made by hand.
    if let Some(entry) = entries
        .iter()
        .find(|entry| scope::prefixes(&entry.path).any(|prefix| submodules.contains(prefix)))
    {
        return Err(elsewhere(&entry.path));
    }

    let failed = |message: String| Error::Command {
        command: "git cat-file".to_string(),
        message,
    };
    let mut child = git::in_repo(repo)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| failed(e.to_string()))?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(failed("no pipes to git".to_string()));
    };

    let ids: Vec<String> = entries.iter().map(|e| e.object.clone()).collect();
    let writer = thread::spawn(move || -> io::Result<()> {
        for id in ids {
            stdin.write_all(id.as_bytes())?;
            stdin.write_all(b"\n")?;
        }
        Ok(())
    });

    let mut objects = BufReader::new(stdout);
    let written = entries
        .iter()
        .try_for_each(|entry| write_entry(&mut objects, dest, entry));
    if written.is_err() {
        let _ = child.kill();
    }
    let _ = writer.join();
    let status = child.wait().map_err(|e| failed(e.to_string()))?;
    written?;
    if !status.success() {
        return Err(failed(status.to_string()));
    }
    Ok(submodules.into_iter().collect())
}

fn elsewhere(path: &str) -> Error {
    Error::InvalidPath {
        path: path.to_string(),
        reason: "it belongs to another repository, which this one only links to",
    }
}

/// Parses one `git ls-tree -z` record: `<mode> <type> <object>\t<path>`.
fn parse_tree_entry(record: &[u8]) -> Result<TreeEntry> {
    let malformed = || Error::Command {
        command: "git ls-tree".to_string(),
        message: "unexpected output".to_string(),
    };
    let tab = record.iter().position(|b| *b == b'\t').ok_or_else(malformed)?;
    let meta = std::str::from_utf8(&record[..tab]).map_err(|_| malformed())?;
    let path = std::str::from_utf8(&record[tab + 1..]).map_err(|_| Error::InvalidPath {
        path: String::from_utf8_lossy(&record[tab + 1..]).into_owned(),
        reason: "file name is not valid UTF-8",
    })?;
    let path = normalize_path(path)?;
    refuse_git_dir(&path)?;

    let mut fields = meta.split(' ');
    let (Some(mode), Some(kind), Some(object), None) = (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(malformed());
    };
    if !is_object_id(object) {
        return Err(malformed());
    }
    let kind = match (mode, kind) {
        ("100644", "blob") => Kind::File { executable: false },
        ("100755", "blob") => Kind::File { executable: true },
        ("120000", "blob") => Kind::Symlink,
        ("160000", "commit") => Kind::Submodule,
        _ => {
            return Err(Error::InvalidPath {
                path,
                reason: "unsupported file mode in the commit",
            });
        }
    };
    Ok(TreeEntry {
        kind,
        object: object.to_string(),
        path,
    })
}

/// Reads the next `git cat-file --batch` object and writes it to `dest`.
fn write_entry(objects: &mut impl BufRead, dest: &Path, entry: &TreeEntry) -> Result<()> {
    let failed = |message: &str| Error::Command {
        command: "git cat-file".to_string(),
        message: format!("{message} for {}", entry.path),
    };
    let mut header = String::new();
    objects.read_line(&mut header).map_err(|e| failed(&e.to_string()))?;
    let mut fields = header.trim_end().split(' ');
    let (Some(object), Some("blob"), Some(size)) = (fields.next(), fields.next(), fields.next()) else {
        return Err(failed("missing or unexpected object"));
    };
    if object != entry.object {
        return Err(failed("objects arrived out of order"));
    }
    let size: u64 = size.parse().map_err(|_| failed("bad object size"))?;
    let target = place(dest, &entry.path)?;
    let shown = target.display().to_string();
    let mut content = Read::by_ref(objects).take(size);

    match entry.kind {
        Kind::File { executable } => {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
                .map_err(|e| Error::io(&shown, e))?;
            let copied = io::copy(&mut content, &mut file).map_err(|e| Error::io(&shown, e))?;
            if copied != size {
                return Err(failed("object ended early"));
            }
            set_executable(&target, executable)?;
        }
        Kind::Symlink => {
            let mut link = Vec::new();
            content.read_to_end(&mut link).map_err(|e| Error::io(&shown, e))?;
            let link = String::from_utf8(link).map_err(|_| Error::InvalidPath {
                path: entry.path.clone(),
                reason: "symlink target is not valid UTF-8",
            })?;
            make_symlink(&link, &target, &entry.path)?;
        }
        Kind::Submodule => return Err(failed("a link to another repository has no content")),
    }

    let mut newline = [0u8; 1];
    objects.read_exact(&mut newline).map_err(|e| failed(&e.to_string()))?;
    Ok(())
}

/// Applies one named uncommitted path from the work tree at `repo` to the seal.
fn apply(repo: &Path, dest: &Path, path: &str) -> Result<()> {
    let source = inspect(repo, path)?;
    let target = place(dest, path)?;
    let shown = target.display().to_string();
    let existing = match fs::symlink_metadata(&target) {
        Ok(meta) if meta.is_dir() => {
            return Err(Error::InvalidPath {
                path: path.to_string(),
                reason: "name files, not directories",
            });
        }
        Ok(_) => true,
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(Error::io(shown, e)),
    };

    let Some(meta) = source else {
        if !existing {
            return Err(Error::InvalidPath {
                path: path.to_string(),
                reason: "not in the work tree or the base commit",
            });
        }
        return fs::remove_file(&target).map_err(|e| Error::io(shown, e));
    };

    let file_type = meta.file_type();
    if file_type.is_dir() {
        return Err(Error::InvalidPath {
            path: path.to_string(),
            reason: "name files, not directories",
        });
    }
    if !file_type.is_file() && !file_type.is_symlink() {
        return Err(Error::InvalidPath {
            path: path.to_string(),
            reason: "special files (sockets, devices, FIFOs) are not allowed",
        });
    }
    if existing {
        fs::remove_file(&target).map_err(|e| Error::io(&shown, e))?;
    }

    let from = repo.join(path);
    if file_type.is_symlink() {
        let link = fs::read_link(&from).map_err(|e| Error::io(from.display().to_string(), e))?;
        let link = link.to_str().ok_or_else(|| Error::InvalidPath {
            path: path.to_string(),
            reason: "symlink target is not valid UTF-8",
        })?;
        return make_symlink(link, &target, path);
    }

    copy_file(&from, &target, is_executable(&meta))
}

/// Metadata of `path` under `root`, or `None` if it does not exist. Fails if any parent
/// is a symlink or a file, so a named path can never reach outside the work tree.
fn inspect(root: &Path, path: &str) -> Result<Option<fs::Metadata>> {
    let parts: Vec<&str> = path.split('/').collect();
    let mut current = root.to_path_buf();
    for (index, part) in parts.iter().enumerate() {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(Error::io(current.display().to_string(), e)),
            Ok(meta) if index + 1 == parts.len() => return Ok(Some(meta)),
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => {
                return Err(Error::InvalidPath {
                    path: path.to_string(),
                    reason: "a parent directory is a symlink or a file",
                });
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tree_entries() {
        let id = "a".repeat(40);
        let entry = parse_tree_entry(format!("100755 blob {id}\tbin/run.sh").as_bytes()).unwrap();
        assert_eq!(entry.kind, Kind::File { executable: true });
        assert_eq!(entry.path, "bin/run.sh");

        for bad in [
            format!("100644 blob {id}\t../escape"),
            format!("100644 blob {id}\tsrc/.Git/hooks/x"),
            "100644 blob short\tsrc/lib.rs".to_string(),
            format!("040000 tree {id}\tsrc"),
            format!("100644 blob {id} extra\tsrc/lib.rs"),
            "garbage".to_string(),
        ] {
            assert!(parse_tree_entry(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn object_ids_are_full_lowercase_hex() {
        assert!(is_object_id(&"0".repeat(40)));
        assert!(is_object_id(&"f".repeat(64)));
        assert!(!is_object_id(&"F".repeat(40)));
        assert!(!is_object_id("abc123"));
    }
}
