//! The exact patch that gets verified, approved and delivered.
//!
//! A [`Patch`] is built from manifests, never from the agent's `.git`: the sealed tree
//! is copied into a throwaway repository, committed, overlaid with exactly the changes
//! the scope check passed, and diffed with `git diff --binary`. The throwaway
//! repository ignores every Git setting and `.gitattributes` or `.gitignore` file, so
//! the patch is byte-exact, and its git directory sits outside the tree.
//!
//! A patch also records the tree hash it must produce. [`Patch::apply`] refuses a result
//! that differs, so a patch can never quietly mean something other than what was checked.

use std::fs;
use std::path::Path;

use crate::git;
use crate::hash::{Digest, sha256};
use crate::scope::{self, Inspection};
use crate::seal::Seal;
use crate::tree::{self, ChangeKind, EntryKind, Manifest, copy_file, place, refuse_git_dir};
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
    /// inspected. `scratch` must not exist; it holds the throwaway repository and is
    /// removed afterwards.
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
        if !self.is_empty() {
            git::output(git::apply_in(dest), "git apply", Some(&self.bytes))?;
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

    seal.restore(&tree)?;
    run(&["init", "--quiet"])?;
    run(&["add", "--all", "--force"])?;
    run(&["commit", "--quiet", "--no-verify", "--allow-empty", "-m", "sealed"])?;

    for change in &inspection.changes {
        let target = place(&tree, &change.path)?;
        if change.kind != ChangeKind::Added {
            fs::remove_file(&target).map_err(|e| Error::io(target.display().to_string(), e))?;
        }
        if let Some(after) = change.after {
            let executable = matches!(after.kind, EntryKind::File { executable: true });
            copy_file(&work_tree.join(&change.path), &target, executable)?;
        }
    }
    let overlaid = Manifest::scan(&tree)?;
    if overlaid.tree_hash() != expected.tree_hash() {
        return Err(Error::TreeMismatch {
            what: "patch work tree",
            expected: expected.tree_hash().to_hex(),
            actual: overlaid.tree_hash().to_hex(),
        });
    }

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
