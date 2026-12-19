//! Carrying a sealed tree to a worker, and an agent's changes back. A whole tree also
//! travels as a tar archive ([`Bundle::to_tar`], [`Bundle::from_tar`]) to and from a
//! sandbox that only takes files.
//!
//! A [`Bundle`] lists repo-relative paths, each with what it holds afterwards: a file's
//! bytes and execute bit, a symlink's target, or nothing, for a deletion. It is built
//! from a manifest diff, so it says no more than a manifest sees, and it names the tree
//! hash that applying it must give.
//!
//! A worker may be compromised, so reading a bundle trusts nothing in it. The encoding is
//! lengths and bytes, with no escaping to get wrong. Paths must be normalized, unique and
//! in order, and a bundle that runs short or long is refused. It is written only into a
//! fresh copy of the seal, never through a symlink, and the result must be the tree it
//! promised. Whether the change it carries is acceptable is still for the scope check.
//!
//! Layout, every number big-endian:
//!
//! ```text
//! "tollgate-bundle 1\n"  tree hash (32 bytes)  entry count (u64)
//! per entry, in path order:
//!   path length (u32)  path (UTF-8)  kind (u8: 0 deleted, 1 file, 2 executable, 3 symlink)
//!   for a file or symlink: content length (u64)  content
//! ```

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::Path;

mod tar;

use crate::glob::normalize_path;
use crate::hash::{Digest, sha256};
use crate::seal::Seal;
use crate::tree::{self, EntryKind, Manifest, make_symlink, place, set_executable};
use crate::{Error, Result};

const MAGIC: &[u8] = b"tollgate-bundle 1\n";
const MAX_PATH: usize = 4096;
/// The fewest bytes an entry takes: a path length, a one-byte path and a kind.
const SMALLEST_ENTRY: usize = 4 + 1 + 1;

/// What a path holds after the change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    /// A regular file.
    File {
        /// Its bytes.
        bytes: Vec<u8>,
        /// Whether it is executable.
        executable: bool,
    },
    /// A symbolic link.
    Symlink {
        /// The path it points to, as written.
        target: String,
    },
}

/// Paths and what each holds afterwards, with the tree hash the result must have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bundle {
    entries: BTreeMap<String, Option<Content>>,
    tree: Digest,
}

impl Bundle {
    /// The changes that turn the tree `base` describes into the tree at `root`.
    pub fn changes(base: &Manifest, root: &Path) -> Result<Bundle> {
        let now = Manifest::scan(root)?;
        let mut entries = BTreeMap::new();
        for change in base.diff(&now) {
            let content = match change.after {
                None => None,
                Some(entry) => Some(read(root, &change.path, entry.kind, entry.digest)?),
            };
            entries.insert(change.path, content);
        }
        Ok(Bundle {
            entries,
            tree: now.tree_hash(),
        })
    }

    /// The whole tree at `root`, as changes from an empty tree.
    pub fn tree(root: &Path) -> Result<Bundle> {
        Bundle::changes(&Manifest::new(), root)
    }

    /// The tree hash that applying the bundle must give.
    pub fn tree_hash(&self) -> Digest {
        self.tree
    }

    /// How many paths the bundle names.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the bundle names no path.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The bundle's bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&self.tree.0);
        out.extend_from_slice(&(self.entries.len() as u64).to_be_bytes());
        for (path, content) in &self.entries {
            out.extend_from_slice(&(path.len() as u32).to_be_bytes());
            out.extend_from_slice(path.as_bytes());
            let (kind, data): (u8, &[u8]) = match content {
                None => (0, &[]),
                Some(Content::File { bytes, executable }) => (if *executable { 2 } else { 1 }, bytes),
                Some(Content::Symlink { target }) => (3, target.as_bytes()),
            };
            out.push(kind);
            if kind != 0 {
                out.extend_from_slice(&(data.len() as u64).to_be_bytes());
                out.extend_from_slice(data);
            }
        }
        out
    }

    /// Reads a bundle, refusing anything that isn't exactly one well-formed bundle.
    pub fn from_bytes(bytes: &[u8]) -> Result<Bundle> {
        let mut reader = Reader { bytes, at: 0 };
        if reader.take(MAGIC.len())? != MAGIC {
            return Err(malformed("it does not start as a bundle"));
        }
        let mut tree = [0u8; 32];
        tree.copy_from_slice(reader.take(32)?);
        let count = reader.u64()?;
        if count > (reader.remaining() / SMALLEST_ENTRY) as u64 {
            return Err(malformed("it names more entries than it holds"));
        }

        let mut entries = BTreeMap::new();
        let mut previous: Option<String> = None;
        for _ in 0..count {
            let length = reader.u32()? as usize;
            if length > MAX_PATH {
                return Err(malformed("a path is too long"));
            }
            let path = std::str::from_utf8(reader.take(length)?)
                .map_err(|_| malformed("a path is not UTF-8"))?
                .to_string();
            if normalize_path(&path)? != path {
                return Err(Error::InvalidPath {
                    path,
                    reason: "a bundle's paths must be normalized",
                });
            }
            if previous
                .as_ref()
                .is_some_and(|previous| previous.as_str() >= path.as_str())
            {
                return Err(malformed("its paths are repeated or out of order"));
            }
            let kind = reader.take(1)?[0];
            let content = match kind {
                0 => None,
                1..=3 => {
                    let length = reader.u64()?;
                    if length > reader.remaining() as u64 {
                        return Err(malformed("an entry runs past its end"));
                    }
                    let data = reader.take(length as usize)?.to_vec();
                    Some(match kind {
                        3 => {
                            let target =
                                String::from_utf8(data).map_err(|_| malformed("a symlink target is not UTF-8"))?;
                            if target.is_empty() || target.contains('\0') {
                                return Err(malformed("a symlink target is empty or has a NUL byte"));
                            }
                            Content::Symlink { target }
                        }
                        _ => Content::File {
                            bytes: data,
                            executable: kind == 2,
                        },
                    })
                }
                _ => return Err(malformed("an entry has an unknown kind")),
            };
            previous = Some(path.clone());
            entries.insert(path, content);
        }
        if reader.remaining() != 0 {
            return Err(malformed("bytes follow its last entry"));
        }
        Ok(Bundle {
            entries,
            tree: Digest(tree),
        })
    }

    /// Restores the seal into `dest`, which must not exist yet, applies the changes and
    /// returns the resulting manifest. Fails, leaving nothing behind, if the bundle
    /// deletes a path the seal doesn't have or the result isn't the tree it promised.
    pub fn apply(&self, seal: &Seal, dest: &Path) -> Result<Manifest> {
        seal.restore(dest)?;
        self.finish(dest, Some(&seal.manifest))
    }

    /// Writes the whole tree the bundle holds into `dest`, which must not exist yet.
    /// Fails, leaving nothing behind, if it deletes anything or the result isn't the
    /// tree it promised.
    pub fn unpack(&self, dest: &Path) -> Result<Manifest> {
        fs::create_dir(dest).map_err(|e| Error::io(dest.display().to_string(), e))?;
        self.finish(dest, None)
    }

    fn finish(&self, dest: &Path, base: Option<&Manifest>) -> Result<Manifest> {
        let written = self.write(dest, base).and_then(|()| Manifest::scan(dest));
        let checked = written.and_then(|manifest| match manifest.tree_hash() == self.tree {
            true => Ok(manifest),
            false => Err(Error::TreeMismatch {
                what: "bundled tree",
                expected: self.tree.to_hex(),
                actual: manifest.tree_hash().to_hex(),
            }),
        });
        if checked.is_err() {
            let _ = tree::remove_tree(dest);
        }
        checked
    }

    fn write(&self, dest: &Path, base: Option<&Manifest>) -> Result<()> {
        // Deletions first, so a path can turn from a file into a directory or back.
        for (path, content) in &self.entries {
            if content.is_some() {
                continue;
            }
            if base.and_then(|base| base.get(path)).is_none() {
                return Err(Error::InvalidPath {
                    path: path.clone(),
                    reason: "a bundle deletes a path that isn't there",
                });
            }
            let full = place(dest, path)?;
            fs::remove_file(&full).map_err(|e| Error::io(full.display().to_string(), e))?;
        }
        for (path, content) in &self.entries {
            let Some(content) = content else { continue };
            let full = place(dest, path)?;
            match fs::symlink_metadata(&full) {
                Ok(meta) if meta.is_dir() => remove_empty_dirs(&full, path)?,
                Ok(_) => fs::remove_file(&full).map_err(|e| Error::io(full.display().to_string(), e))?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(Error::io(full.display().to_string(), e)),
            }
            match content {
                Content::File { bytes, executable } => {
                    let mut file = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&full)
                        .map_err(|e| Error::io(full.display().to_string(), e))?;
                    file.write_all(bytes)
                        .map_err(|e| Error::io(full.display().to_string(), e))?;
                    set_executable(&full, *executable)?;
                }
                Content::Symlink { target } => make_symlink(target, &full, path)?,
            }
        }
        Ok(())
    }
}

/// What `path` under `root` holds, checked against the manifest's view of it.
fn read(root: &Path, path: &str, kind: EntryKind, digest: Digest) -> Result<Content> {
    let full = root.join(path);
    let shown = full.display().to_string();
    let meta = fs::symlink_metadata(&full).map_err(|e| Error::io(&shown, e))?;
    let content = match kind {
        EntryKind::Symlink if meta.file_type().is_symlink() => {
            let target = fs::read_link(&full).map_err(|e| Error::io(&shown, e))?;
            let target = target.to_str().ok_or_else(|| Error::InvalidPath {
                path: path.to_string(),
                reason: "symlink target is not valid UTF-8",
            })?;
            Content::Symlink {
                target: target.to_string(),
            }
        }
        EntryKind::File { executable } if meta.is_file() => Content::File {
            bytes: fs::read(&full).map_err(|e| Error::io(&shown, e))?,
            executable,
        },
        _ => return Err(changed_while_bundled(path)),
    };
    let data = match &content {
        Content::File { bytes, .. } => bytes.as_slice(),
        Content::Symlink { target } => target.as_bytes(),
    };
    if sha256(data) != digest {
        return Err(changed_while_bundled(path));
    }
    Ok(content)
}

fn changed_while_bundled(path: &str) -> Error {
    Error::InvalidPath {
        path: path.to_string(),
        reason: "the tree changed while it was bundled",
    }
}

/// Removes a directory that holds nothing but directories, never following a symlink.
fn remove_empty_dirs(dir: &Path, path: &str) -> Result<()> {
    let listing = fs::read_dir(dir).map_err(|e| Error::io(dir.display().to_string(), e))?;
    for item in listing {
        let item = item.map_err(|e| Error::io(dir.display().to_string(), e))?;
        let meta = fs::symlink_metadata(item.path()).map_err(|e| Error::io(item.path().display().to_string(), e))?;
        if !meta.is_dir() {
            return Err(Error::InvalidPath {
                path: path.to_string(),
                reason: "a bundle replaces a directory that still holds files",
            });
        }
        remove_empty_dirs(&item.path(), path)?;
    }
    fs::remove_dir(dir).map_err(|e| Error::io(dir.display().to_string(), e))
}

fn malformed(reason: &'static str) -> Error {
    Error::InvalidBundle { reason }
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn remaining(&self) -> usize {
        self.bytes.len() - self.at
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.remaining() {
            return Err(malformed("it ends early"));
        }
        let taken = &self.bytes[self.at..self.at + n];
        self.at += n;
        Ok(taken)
    }

    fn u32(&mut self) -> Result<u32> {
        let mut buffer = [0u8; 4];
        buffer.copy_from_slice(self.take(4)?);
        Ok(u32::from_be_bytes(buffer))
    }

    fn u64(&mut self) -> Result<u64> {
        let mut buffer = [0u8; 8];
        buffer.copy_from_slice(self.take(8)?);
        Ok(u64::from_be_bytes(buffer))
    }
}
