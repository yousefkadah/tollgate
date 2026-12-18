//! Content manifests of a source tree.
//!
//! A [`Manifest`] records every file and symlink under a directory with its SHA-256,
//! without following symlinks. Comparing the manifest of the sealed source with the
//! manifest of the agent's work tree gives the exact set of changes, independent of
//! anything the agent did to `.git` or any other metadata it could tamper with.
//!
//! Directories are not recorded (as in Git, empty directories carry no content).

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use crate::glob::normalize_path;
use crate::hash::{Digest, FieldHasher, Sha256, sha256};
use crate::{Error, Result};

/// What kind of entry a path is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// A regular file.
    File {
        /// Whether any execute bit is set.
        executable: bool,
    },
    /// A symbolic link. Its digest is the hash of the link target, not of what it points to.
    Symlink,
}

impl EntryKind {
    fn tag(&self) -> &'static str {
        match self {
            EntryKind::File { executable: false } => "file",
            EntryKind::File { executable: true } => "exec",
            EntryKind::Symlink => "link",
        }
    }
}

/// One file or symlink in a manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// File or symlink.
    pub kind: EntryKind,
    /// SHA-256 of the file's bytes, or of the symlink's target path.
    pub digest: Digest,
    /// Size in bytes of the file, or of the symlink's target path.
    pub size: u64,
}

/// How a path differs between two manifests.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChangeKind {
    /// Present only in the later manifest.
    Added,
    /// Present in both, with different content, kind or execute bit.
    Modified,
    /// Present only in the earlier manifest.
    Deleted,
}

/// One changed path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Repo-relative path.
    pub path: String,
    /// Added, modified or deleted.
    pub kind: ChangeKind,
    /// The entry before the change, if any.
    pub before: Option<Entry>,
    /// The entry after the change, if any.
    pub after: Option<Entry>,
}

/// Every file and symlink under a root, keyed by repo-relative path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    entries: BTreeMap<String, Entry>,
}

impl Manifest {
    /// An empty manifest.
    pub fn new() -> Manifest {
        Manifest::default()
    }

    /// Walks `root` without following symlinks.
    ///
    /// Fails on file names that are not UTF-8 and on special files (sockets, devices,
    /// FIFOs), so nothing in the tree escapes the comparison.
    pub fn scan(root: &Path) -> Result<Manifest> {
        let mut manifest = Manifest::new();
        let mut pending = vec![root.to_path_buf()];

        while let Some(dir) = pending.pop() {
            let listing = fs::read_dir(&dir).map_err(|e| Error::io(dir.display().to_string(), e))?;
            for item in listing {
                let item = item.map_err(|e| Error::io(dir.display().to_string(), e))?;
                let path = item.path();
                let shown = path.display().to_string();
                let metadata = fs::symlink_metadata(&path).map_err(|e| Error::io(&shown, e))?;
                let file_type = metadata.file_type();

                if file_type.is_dir() {
                    pending.push(path);
                    continue;
                }

                let relative = relative_path(root, &path)?;
                let entry = if file_type.is_symlink() {
                    let target = fs::read_link(&path).map_err(|e| Error::io(&shown, e))?;
                    let target = target.to_str().ok_or_else(|| Error::InvalidPath {
                        path: relative.clone(),
                        reason: "symlink target is not valid UTF-8",
                    })?;
                    Entry {
                        kind: EntryKind::Symlink,
                        digest: sha256(target.as_bytes()),
                        size: target.len() as u64,
                    }
                } else if file_type.is_file() {
                    Entry {
                        kind: EntryKind::File {
                            executable: is_executable(&metadata),
                        },
                        digest: hash_file(&path)?,
                        size: metadata.len(),
                    }
                } else {
                    return Err(Error::InvalidPath {
                        path: relative,
                        reason: "special files (sockets, devices, FIFOs) are not allowed",
                    });
                };
                manifest.entries.insert(relative, entry);
            }
        }
        Ok(manifest)
    }

    /// Adds or replaces an entry. The path is normalized first.
    pub fn insert(&mut self, path: &str, entry: Entry) -> Result<()> {
        self.entries.insert(normalize_path(path)?, entry);
        Ok(())
    }

    /// The entry at `path`, if any.
    pub fn get(&self, path: &str) -> Option<&Entry> {
        self.entries.get(path)
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the manifest has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Entries in path order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &Entry)> {
        self.entries.iter().map(|(p, e)| (p.as_str(), e))
    }

    /// A single hash over every path, kind and digest, in path order.
    pub fn tree_hash(&self) -> Digest {
        let mut hasher = FieldHasher::new("tollgate.tree.v1");
        hasher.text(&self.entries.len().to_string());
        for (path, entry) in &self.entries {
            hasher.text(path).text(entry.kind.tag()).digest(&entry.digest);
        }
        hasher.finish()
    }

    /// Changes needed to turn `self` into `after`, in path order.
    pub fn diff(&self, after: &Manifest) -> Vec<Change> {
        let mut changes = Vec::new();
        for (path, before) in &self.entries {
            match after.entries.get(path) {
                None => changes.push(Change {
                    path: path.clone(),
                    kind: ChangeKind::Deleted,
                    before: Some(*before),
                    after: None,
                }),
                Some(now) if now != before => changes.push(Change {
                    path: path.clone(),
                    kind: ChangeKind::Modified,
                    before: Some(*before),
                    after: Some(*now),
                }),
                Some(_) => {}
            }
        }
        for (path, now) in &after.entries {
            if !self.entries.contains_key(path) {
                changes.push(Change {
                    path: path.clone(),
                    kind: ChangeKind::Added,
                    before: None,
                    after: Some(*now),
                });
            }
        }
        changes.sort_by(|a, b| a.path.cmp(&b.path));
        changes
    }
}

fn relative_path(root: &Path, path: &Path) -> Result<String> {
    let relative = path.strip_prefix(root).map_err(|_| Error::InvalidPath {
        path: path.display().to_string(),
        reason: "path is outside the scanned root",
    })?;
    let mut parts = Vec::new();
    for component in relative.components() {
        let part = component.as_os_str().to_str().ok_or_else(|| Error::InvalidPath {
            path: relative.display().to_string(),
            reason: "file name is not valid UTF-8",
        })?;
        parts.push(part);
    }
    normalize_path(&parts.join("/"))
}

fn hash_file(path: &Path) -> Result<Digest> {
    let shown = path.display().to_string();
    let mut file = File::open(path).map_err(|e| Error::io(&shown, e))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|e| Error::io(&shown, e))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize())
}

#[cfg(unix)]
fn is_executable(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_metadata: &fs::Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(content: &str) -> Entry {
        Entry {
            kind: EntryKind::File { executable: false },
            digest: sha256(content.as_bytes()),
            size: content.len() as u64,
        }
    }

    #[test]
    fn diff_reports_added_modified_deleted_in_order() {
        let mut before = Manifest::new();
        before.insert("src/lib.rs", file("v1")).unwrap();
        before.insert("README.md", file("readme")).unwrap();
        before.insert("old.txt", file("old")).unwrap();

        let mut after = before.clone();
        after.insert("src/lib.rs", file("v2")).unwrap();
        after.insert("src/new.rs", file("new")).unwrap();
        after.entries.remove("old.txt");

        let changes: Vec<(String, ChangeKind)> = before.diff(&after).into_iter().map(|c| (c.path, c.kind)).collect();
        assert_eq!(
            changes,
            vec![
                ("old.txt".to_string(), ChangeKind::Deleted),
                ("src/lib.rs".to_string(), ChangeKind::Modified),
                ("src/new.rs".to_string(), ChangeKind::Added),
            ]
        );
    }

    #[test]
    fn execute_bit_and_kind_changes_count_as_modified() {
        let mut before = Manifest::new();
        before.insert("run.sh", file("echo hi")).unwrap();
        let mut after = before.clone();
        after
            .insert(
                "run.sh",
                Entry {
                    kind: EntryKind::File { executable: true },
                    ..file("echo hi")
                },
            )
            .unwrap();
        assert_eq!(before.diff(&after).len(), 1);
        assert_ne!(before.tree_hash(), after.tree_hash());
    }

    #[test]
    fn tree_hash_depends_on_paths_and_content() {
        let mut a = Manifest::new();
        a.insert("a.txt", file("x")).unwrap();
        let mut b = Manifest::new();
        b.insert("b.txt", file("x")).unwrap();
        let mut c = Manifest::new();
        c.insert("a.txt", file("y")).unwrap();
        assert_ne!(a.tree_hash(), b.tree_hash());
        assert_ne!(a.tree_hash(), c.tree_hash());
        assert_eq!(a.tree_hash(), a.clone().tree_hash());
    }

    #[test]
    fn insert_rejects_unclean_paths() {
        let mut m = Manifest::new();
        assert!(m.insert("../escape", file("x")).is_err());
        assert!(m.insert("/abs", file("x")).is_err());
    }
}
