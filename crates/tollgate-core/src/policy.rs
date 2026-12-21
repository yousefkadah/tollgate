//! Reading rule files from a policy repository at one commit.
//!
//! An organization may keep its rules in a repository of their own. Tollgate reads them
//! from one commit it fetched itself, through the git directory alone: the regular files
//! ending in `.json` directly in one directory. A link, a submodule or a file over
//! [`MAX_FILE_BYTES`] is refused by name, never followed or cut short, and the work tree
//! never counts. What the files say is for the control plane to read, and nothing read
//! here puts a rule in force: a person proposes it, and it needs approval like any other.

use std::path::Path;

use crate::glob::normalize_path;
use crate::{Error, Result, git};

/// The largest rule file read, as large as a rule version proposed in the console.
pub const MAX_FILE_BYTES: u64 = 65_536;

/// The most rule files one directory may hold. A directory with more is refused whole,
/// so a mistake that adds thousands of files is reported rather than half read.
pub const MAX_FILES: usize = 100;

/// The rule files read from one directory at one commit, by path.
#[derive(Debug, Default)]
pub struct PolicyFiles {
    /// The files read, sorted by path.
    pub files: Vec<PolicyFile>,
    /// The `.json` entries that were not read, sorted by path, each with why.
    pub refused: Vec<RefusedFile>,
}

/// One rule file's path, from the repository's root, and its bytes.
#[derive(Debug)]
pub struct PolicyFile {
    /// The path from the repository's root, such as `tollgate/org.json`.
    pub path: String,
    /// The file's bytes as committed.
    pub bytes: Vec<u8>,
}

/// A `.json` entry that was not read.
#[derive(Debug)]
pub struct RefusedFile {
    /// The path from the repository's root.
    pub path: String,
    /// Why it was not read.
    pub reason: String,
}

/// Reads the rule files directly in `directory` (empty for the root) at `commit`, a full
/// object ID naming a commit in the repository whose git directory is `git_dir`. A
/// directory the commit doesn't have holds no files.
pub fn read(git_dir: &Path, commit: &str, directory: &str) -> Result<PolicyFiles> {
    let directory = if directory.is_empty() {
        String::new()
    } else {
        normalize_path(directory)?
    };
    if !is_object_id(commit) {
        return Err(refused(format!("{commit:?} is not a full commit ID")));
    }
    let mut kind = git::bare(git_dir);
    kind.args(["cat-file", "-t", commit]);
    if git::output(kind, "git cat-file", None)? != b"commit\n" {
        return Err(refused(format!("{commit} is not a commit")));
    }

    let mut list = git::bare(git_dir);
    list.env("GIT_LITERAL_PATHSPECS", "1")
        .args(["ls-tree", "-z", "--full-tree", commit]);
    if !directory.is_empty() {
        list.arg("--").arg(format!("{directory}/"));
    }
    let listing = git::output(list, "git ls-tree", None)?;

    let mut read = PolicyFiles::default();
    let mut entries = Vec::new();
    for entry in listing.split(|&b| b == 0).filter(|entry| !entry.is_empty()) {
        let (mode, object, path) = parse_entry(entry)?;
        let name = path.rsplit('/').next().unwrap_or(&path);
        if !name.ends_with(".json") || mode == "040000" {
            continue;
        }
        entries.push((mode, object, path));
    }
    if entries.len() > MAX_FILES {
        return Err(refused(format!(
            "the directory holds {} rule files, more than the {MAX_FILES} allowed",
            entries.len()
        )));
    }

    for (mode, object, path) in entries {
        let reason = match mode.as_str() {
            "100644" | "100755" => match size(git_dir, &object)? {
                size if size > MAX_FILE_BYTES => Some(format!("It is larger than {} KiB.", MAX_FILE_BYTES / 1024)),
                _ => None,
            },
            "120000" => Some("It is a symbolic link, which Tollgate never follows.".to_string()),
            "160000" => Some("It is a submodule, which Tollgate never reads.".to_string()),
            _ => Some("It is not a regular file.".to_string()),
        };
        match reason {
            Some(reason) => read.refused.push(RefusedFile { path, reason }),
            None => {
                let mut blob = git::bare(git_dir);
                blob.args(["cat-file", "blob", &object]);
                let bytes = git::output(blob, "git cat-file", None)?;
                read.files.push(PolicyFile { path, bytes });
            }
        }
    }
    read.files.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));
    read.refused.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));
    Ok(read)
}

/// One `ls-tree -z` entry: `<mode> SP <type> SP <object> TAB <path>`.
fn parse_entry(entry: &[u8]) -> Result<(String, String, String)> {
    let malformed = || refused("git ls-tree gave an entry Tollgate can't read".to_string());
    let tab = entry.iter().position(|&b| b == b'\t').ok_or_else(malformed)?;
    let head = std::str::from_utf8(&entry[..tab]).map_err(|_| malformed())?;
    let mut fields = head.split(' ');
    let (Some(mode), Some(_kind), Some(object), None) = (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(malformed());
    };
    if !is_object_id(object) {
        return Err(malformed());
    }
    let path = String::from_utf8_lossy(&entry[tab + 1..]).into_owned();
    Ok((mode.to_string(), object.to_string(), path))
}

fn size(git_dir: &Path, object: &str) -> Result<u64> {
    let mut size = git::bare(git_dir);
    size.args(["cat-file", "-s", object]);
    let output = git::output(size, "git cat-file", None)?;
    std::str::from_utf8(&output)
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .ok_or_else(|| refused(format!("git gave no size for {object}")))
}

fn is_object_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn refused(message: String) -> Error {
    Error::Command {
        command: "policy".into(),
        message,
    }
}
