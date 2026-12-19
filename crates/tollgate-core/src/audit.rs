//! Post-merge audits: what became of an approved change on the branch it was merged
//! into, some time after the merge.
//!
//! An audit reads one commit of that branch, never a work tree, and asks Git of each
//! file in the approved patch whether the patch could still be taken back out of it
//! (the file is as the change left it), could be applied again (the change to it was
//! undone), or neither (someone changed it again). Git matches a patch's lines and the
//! three lines around them, so edits elsewhere in a file leave a change kept; a file the
//! change added counts as changed again once anything in it changes.
//!
//! Audits only report. They feed the chief engineer's calibration of the review rules
//! and never approve, score or block anything themselves.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::git;
use crate::patch::Patch;
use crate::{Error, Result};

/// What became of a whole change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fate {
    /// Every file is as the change left it.
    Kept,
    /// Some file was changed again or undone, and not every one was undone.
    Reworked,
    /// Every file is back as it was before the change.
    Reverted,
}

impl Fate {
    /// Its name in stored audits and reports.
    pub fn as_str(self) -> &'static str {
        match self {
            Fate::Kept => "kept",
            Fate::Reworked => "reworked",
            Fate::Reverted => "reverted",
        }
    }

    /// The fate a stored name stands for.
    pub fn parse(name: &str) -> Option<Fate> {
        [Fate::Kept, Fate::Reworked, Fate::Reverted]
            .into_iter()
            .find(|fate| fate.as_str() == name)
    }
}

/// What became of one file of a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum FileFate {
    /// As the change left it.
    Kept,
    /// Neither as the change left it nor as it was before.
    ChangedAgain,
    /// Back as it was before the change.
    Undone,
}

impl FileFate {
    /// Its name in stored audits and reports.
    pub fn as_str(self) -> &'static str {
        match self {
            FileFate::Kept => "kept",
            FileFate::ChangedAgain => "changed",
            FileFate::Undone => "undone",
        }
    }

    /// The file fate a stored name stands for.
    pub fn parse(name: &str) -> Option<FileFate> {
        [FileFate::Kept, FileFate::ChangedAgain, FileFate::Undone]
            .into_iter()
            .find(|fate| fate.as_str() == name)
    }
}

/// One file of the change, and what became of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditedFile {
    /// Its repository path, as the patch names it.
    pub path: String,
    /// What became of it.
    pub fate: FileFate,
}

/// What became of a change, file by file, in order of path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Audit {
    /// What became of the change as a whole.
    pub fate: Fate,
    /// Every file the patch touches.
    pub files: Vec<AuditedFile>,
}

impl Audit {
    /// Audits `patch` against `commit` in the repository whose git directory is `git_dir`.
    /// `commit` must be a full object ID naming a commit there. The repository is left
    /// as it was: the audit reads the commit's tree into an index of its own, removed
    /// afterwards.
    pub fn of(patch: &Patch, git_dir: &Path, commit: &str) -> Result<Audit> {
        if !is_object_id(commit) {
            return Err(refused(format!("{commit:?} is not a full commit ID")));
        }
        let parts = files_of(patch.bytes())?;
        let mut kind = git::bare(git_dir);
        kind.args(["cat-file", "-t", commit]);
        let kind = git::output(kind, "git cat-file", None)?;
        if kind != b"commit\n" {
            return Err(refused(format!("{commit} is not a commit")));
        }

        let index = Index::new(git_dir);
        let mut read = git::bare(git_dir);
        read.env("GIT_INDEX_FILE", &index.0).args(["read-tree", commit]);
        git::output(read, "git read-tree", None)?;

        let mut files = Vec::with_capacity(parts.len());
        for part in parts {
            let path = path_of(git_dir, part)?;
            let applies = |reverse: bool| {
                let mut check = git::bare(git_dir);
                check
                    .env("GIT_INDEX_FILE", &index.0)
                    .args(["apply", "--cached", "--check", "--whitespace=nowarn"]);
                if reverse {
                    check.arg("--reverse");
                }
                check.arg("-");
                git::succeeds(check, "git apply --check", part)
            };
            let fate = if applies(true)? {
                FileFate::Kept
            } else if applies(false)? {
                FileFate::Undone
            } else {
                FileFate::ChangedAgain
            };
            files.push(AuditedFile { path, fate });
        }
        files.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));

        let fate = if files.iter().all(|file| file.fate == FileFate::Kept) {
            Fate::Kept
        } else if files.iter().all(|file| file.fate == FileFate::Undone) {
            Fate::Reverted
        } else {
            Fate::Reworked
        };
        Ok(Audit { fate, files })
    }

    /// The paths not as the change left them.
    pub fn not_kept(&self) -> Vec<&str> {
        self.files
            .iter()
            .filter(|file| file.fate != FileFate::Kept)
            .map(|file| file.path.as_str())
            .collect()
    }
}

/// A temporary index inside the git directory, removed when dropped.
struct Index(std::path::PathBuf);

impl Index {
    fn new(git_dir: &Path) -> Index {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "tollgate-audit-{}-{}.index",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        Index(git_dir.join(name))
    }
}

impl Drop for Index {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A SHA-1 or SHA-256 object ID in lowercase hex.
fn is_object_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The patch split into one part per file, each starting at its `diff --git` line.
fn files_of(patch: &[u8]) -> Result<Vec<&[u8]>> {
    const HEADER: &[u8] = b"diff --git ";
    if !patch.starts_with(HEADER) {
        return Err(refused("the patch is empty or doesn't start with a file".into()));
    }
    let mut starts = vec![0];
    starts.extend(
        patch
            .windows(HEADER.len() + 1)
            .enumerate()
            .filter(|(_, window)| window[0] == b'\n' && &window[1..] == HEADER)
            .map(|(i, _)| i + 1),
    );
    starts.push(patch.len());
    Ok(starts.windows(2).map(|range| &patch[range[0]..range[1]]).collect())
}

/// The one path a part of the patch changes, as Git reads it.
fn path_of(git_dir: &Path, part: &[u8]) -> Result<String> {
    let mut numstat = git::bare(git_dir);
    numstat.args(["apply", "--numstat", "-z", "-"]);
    let listed = git::output(numstat, "git apply --numstat", Some(part))?;
    let fields: Vec<&[u8]> = listed.split(|&b| b == 0).filter(|field| !field.is_empty()).collect();
    let path = match fields.as_slice() {
        [stat] => stat.splitn(3, |&b| b == b'\t').nth(2),
        // A rename lists its counts, then the old and the new path.
        [_, _, new] => Some(*new),
        _ => None,
    };
    match path.map(std::str::from_utf8) {
        Some(Ok(path)) if !path.is_empty() => Ok(path.to_string()),
        _ => Err(refused("a part of the patch doesn't name exactly one file".into())),
    }
}

fn refused(reason: String) -> Error {
    Error::Command {
        command: "audit".into(),
        message: reason,
    }
}
