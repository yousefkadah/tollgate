//! The exact patch that gets verified, approved and delivered.
//!
//! A [`Patch`] is built from manifests, never from the agent's `.git`: what was sealed at
//! the changed paths is copied into a throwaway repository, committed, overlaid with
//! exactly the changes the scope check passed, and diffed with `git diff --binary`. The
//! throwaway repository ignores every Git setting and attributes file, also those of
//! whoever runs Tollgate, and every `.gitattributes` or `.gitignore` file, so the patch is
//! byte-exact, and its git directory sits outside the tree.
//!
//! Files that didn't change stay out of that repository: with no attributes read from the
//! tree and no renames looked for, the bytes for a path come from its two versions alone,
//! and a repository can hold tens of thousands of files. They are still read and compared
//! with the manifest, and Git still checks their names. See docs/DECISIONS.md, 0105.
//!
//! A patch also records the tree hash it must produce. [`Patch::apply`] refuses a result
//! that differs, so a patch can never quietly mean something other than what was checked.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::git;
use crate::hash::{Digest, sha256};
use crate::scope::{self, Inspection};
use crate::seal::Seal;
use crate::tree::{self, EntryKind, Manifest, copy_file, place, refuse_git_dir};
use crate::{Error, Result};

/// A patch against a seal, with the tree hash applying it must give.
#[derive(Clone, PartialEq, Eq)]
pub struct Patch {
    bytes: Vec<u8>,
    tree: Digest,
}

impl std::fmt::Debug for Patch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Patch({} bytes, digest {}, tree {})",
            self.bytes.len(),
            self.digest(),
            self.tree
        )
    }
}

impl Patch {
    /// A patch loaded from storage: its bytes and the tree hash it must produce.
    pub fn new(bytes: Vec<u8>, tree: Digest) -> Patch {
        Patch { bytes, tree }
    }

    /// Builds the patch for the changes in `inspection`.
    ///
    /// Refuses if the scope check failed, if any change is a symlink, touches `.git` or a
    /// link to another repository, or if the work tree no longer matches what was
    /// inspected or the sealed tree what was sealed. `scratch` must not exist; it holds the
    /// throwaway repository and is removed afterwards.
    pub fn build(seal: &Seal, work_tree: &Path, inspection: &Inspection, scratch: &Path) -> Result<Patch> {
        if !inspection.report.passed() {
            return Err(Error::NotVerified {
                reason: "the changes failed the scope check",
            });
        }
        for change in &inspection.changes {
            refuse_git_dir(&change.path)?;
            if change.after.is_some_and(|e| e.kind == EntryKind::Symlink) {
                return Err(Error::NotVerified {
                    reason: "a patch never adds or changes a symlink",
                });
            }
        }

        if !scope::submodules_touched(&seal.submodules, &inspection.changes).is_empty() {
            return Err(Error::NotVerified {
                reason: "a patch never changes a link to another repository",
            });
        }

        let expected = seal.manifest.apply(&inspection.changes);
        let now = Manifest::scan(work_tree)?;
        if now.tree_hash() != expected.tree_hash() {
            return Err(Error::TreeMismatch {
                what: "agent work tree",
                expected: expected.tree_hash().to_hex(),
                actual: now.tree_hash().to_hex(),
            });
        }
        seal.check()?;

        fs::create_dir(scratch).map_err(|e| Error::io(scratch.display().to_string(), e))?;
        let built = diff(seal, work_tree, inspection, scratch, &expected);
        let _ = tree::remove_tree(scratch);
        Ok(Patch {
            bytes: built?,
            tree: expected.tree_hash(),
        })
    }

    /// The patch bytes, as `git apply` takes them.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// SHA-256 of the patch bytes: what the candidate binds.
    pub fn digest(&self) -> Digest {
        sha256(&self.bytes)
    }

    /// The tree hash that applying the patch to its seal gives.
    pub fn tree(&self) -> Digest {
        self.tree
    }

    /// Whether the patch changes nothing.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Restores the seal into `dest`, which must not exist yet, applies the patch and
    /// returns the resulting manifest. Fails, leaving nothing behind, if the seal on
    /// disk changed or the result is not the tree the patch promises.
    pub fn apply(&self, seal: &Seal, dest: &Path) -> Result<Manifest> {
        seal.restore(dest)?;
        let applied = self.apply_restored(dest);
        if applied.is_err() {
            let _ = tree::remove_tree(dest);
        }
        applied
    }

    fn apply_restored(&self, dest: &Path) -> Result<Manifest> {
        for step in self.steps().iter().filter(|step| !step.is_empty()) {
            git::output(git::apply_in(dest), "git apply", Some(step))?;
        }
        let manifest = Manifest::scan(dest)?;
        if manifest.tree_hash() != self.tree {
            return Err(Error::TreeMismatch {
                what: "patched tree",
                expected: self.tree.to_hex(),
                actual: manifest.tree_hash().to_hex(),
            });
        }
        Ok(manifest)
    }

    /// The patch as what it deletes and everything else, to apply in that order.
    ///
    /// Before Git touches any file it refuses to add one whose name is taken. Where names that
    /// differ only in letter case are one file, as on macOS, a file with such a new name would
    /// be in its own way.
    fn steps(&self) -> [Vec<u8>; 2] {
        let deletes = |file: &&[u8]| {
            let second = file.split(|byte| *byte == b'\n').nth(1);
            second.is_some_and(|line| line.starts_with(b"deleted file mode "))
        };
        match files_of(&self.bytes) {
            Some(files) => {
                let (deleted, rest): (Vec<&[u8]>, Vec<&[u8]>) = files.into_iter().partition(deletes);
                [deleted.concat(), rest.concat()]
            }
            // Git says what is wrong with it.
            None => [Vec::new(), self.bytes.clone()],
        }
    }
}

/// `patch` split into one part per file, each starting at its `diff --git` line, or `None` if
/// it doesn't start with one.
pub(crate) fn files_of(patch: &[u8]) -> Option<Vec<&[u8]>> {
    parts_of(patch, b"diff --git ")
}

/// `text` split before every line that starts with `header`, or `None` if it doesn't start with
/// one. No line of a file's content does in a patch: Git puts a character before each.
pub(crate) fn parts_of<'a>(text: &'a [u8], header: &[u8]) -> Option<Vec<&'a [u8]>> {
    if !text.starts_with(header) {
        return None;
    }
    let mut starts = vec![0];
    starts.extend(
        text.windows(header.len() + 1)
            .enumerate()
            .filter(|(_, window)| window[0] == b'\n' && &window[1..] == header)
            .map(|(i, _)| i + 1),
    );
    starts.push(text.len());
    Some(starts.windows(2).map(|range| &text[range[0]..range[1]]).collect())
}

fn diff(
    seal: &Seal,
    work_tree: &Path,
    inspection: &Inspection,
    scratch: &Path,
    expected: &Manifest,
) -> Result<Vec<u8>> {
    let tree = scratch.join("tree");
    let git_dir = scratch.join("git");
    let run = |args: &[&str]| {
        let mut command = git::scratch(&git_dir, &tree);
        command.args(args);
        git::output(command, &format!("git {}", args[0]), None)
    };

    let sealed = seal.restore_only(inspection.changes.iter().map(|change| change.path.as_str()), &tree)?;
    run(&["init", "--quiet", "--template="])?;
    check_names(&seal.manifest, || {
        let mut command = git::scratch(&git_dir, &tree);
        command.env("GIT_INDEX_FILE", scratch.join("names"));
        command
    })?;
    run(&["add", "--all", "--force"])?;
    run(&["commit", "--quiet", "--no-verify", "--allow-empty", "-m", "sealed"])?;

    tree::clear(&tree, sealed.iter().map(|(path, _)| path))?;
    for change in &inspection.changes {
        if let Some(after) = change.after {
            let executable = matches!(after.kind, EntryKind::File { executable: true });
            let target = place(&tree, &change.path)?;
            copy_file(&work_tree.join(&change.path), &target, executable)?;
        }
    }
    let overlaid = seal.manifest.apply(&sealed.diff(&Manifest::scan(&tree)?));
    if overlaid.tree_hash() != expected.tree_hash() {
        return Err(Error::TreeMismatch {
            what: "patch work tree",
            expected: expected.tree_hash().to_hex(),
            actual: overlaid.tree_hash().to_hex(),
        });
    }

    // From an empty index: Git asks the disk whether a file it knows is still there, and a disk
    // that ignores letter case says so of `Foo.rs` when only `foo.rs` is.
    run(&["read-tree", "--empty"])?;
    run(&["add", "--all", "--force"])?;
    run(&[
        "diff",
        "--cached",
        "--binary",
        "--full-index",
        "--no-renames",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "HEAD",
    ])
}

/// Refuses a tree with a path Git doesn't take, such as `git~1` or a symlink at
/// `.gitmodules`, whether it changed or not. `git` gives a command with an index of its own,
/// from which Git leaves such paths out. Only names and kinds count, so every file in it is
/// an empty one.
fn check_names(manifest: &Manifest, git: impl Fn() -> Command) -> Result<()> {
    const EMPTY_BLOB: &str = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";
    let mut info = Vec::new();
    for (path, entry) in manifest.iter() {
        let mode = match entry.kind {
            EntryKind::File { executable: false } => "100644",
            EntryKind::File { executable: true } => "100755",
            EntryKind::Symlink => "120000",
        };
        info.extend_from_slice(format!("{mode} {EMPTY_BLOB}\t{path}\0").as_bytes());
    }
    let mut add = git();
    add.args(["update-index", "-z", "--index-info"]);
    git::output(add, "git update-index", Some(&info))?;
    let mut list = git();
    list.args(["ls-files", "-z"]);
    let listed = git::output(list, "git ls-files", None)?;

    let taken: HashSet<&[u8]> = listed.split(|byte| *byte == 0).collect();
    match manifest.iter().find(|(path, _)| !taken.contains(path.as_bytes())) {
        Some((path, _)) => Err(Error::InvalidPath {
            path: path.to_string(),
            reason: "Git doesn't take a file or symlink with this name",
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // `build` compares both trees first. What is copied after that is compared again, so a file
    // that changes in between is refused too.
    #[test]
    fn what_changes_while_the_patch_is_built_is_refused() {
        let dir = std::env::temp_dir().join(format!("tollgate-patch-unit-{}", std::process::id()));
        let (sealed, work) = (dir.join("sealed"), dir.join("work"));
        for (root, content) in [(&sealed, "one\n"), (&work, "two\n")] {
            fs::create_dir_all(root).unwrap();
            fs::write(root.join("a.txt"), content).unwrap();
        }
        let seal = Seal {
            base_commit: "0".repeat(40),
            included: Vec::new(),
            manifest: Manifest::scan(&sealed).unwrap(),
            submodules: Vec::new(),
            dir: sealed.clone(),
        };
        let expected = Manifest::scan(&work).unwrap();
        let changes = seal.manifest.diff(&expected);
        let inspection = Inspection {
            report: scope::ScopeReport {
                changed: changes.len(),
                violations: Vec::new(),
            },
            changes,
        };
        let build = |name: &str| {
            let scratch = dir.join(name);
            fs::create_dir(&scratch).unwrap();
            diff(&seal, &work, &inspection, &scratch, &expected)
        };
        let as_it_was = build("as-it-was");
        fs::write(work.join("a.txt"), "six\n").unwrap();
        let other_work = build("other-work");
        fs::write(work.join("a.txt"), "two\n").unwrap();
        fs::write(sealed.join("a.txt"), "six\n").unwrap();
        let other_seal = build("other-seal");
        let _ = tree::remove_tree(&dir);

        assert!(as_it_was.unwrap().ends_with(b"-one\n+two\n"));
        for (refused, tree) in [(other_work, "patch work tree"), (other_seal, "sealed tree")] {
            assert!(
                matches!(refused, Err(Error::TreeMismatch { what, .. }) if what == tree),
                "{tree}: {refused:?}"
            );
        }
    }
}
