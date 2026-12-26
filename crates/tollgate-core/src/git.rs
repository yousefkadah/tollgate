//! Running `git` so that neither the caller's environment nor a repository's own
//! settings change what it does.
//!
//! Every command starts without the caller's `GIT_*` variables and with replace objects
//! off. [`in_repo`] reads a person's repository and still honours their global config
//! (for `safe.directory`, for example). [`scratch`] drives the throwaway repositories
//! Tollgate builds patches in: no system or global config, no hooks and no ignores. It
//! reads attributes from the empty tree and none from the computer, so neither a
//! `.gitattributes` file in the code nor one of whoever runs Tollgate can convert line
//! endings or mark files binary. Names count as they are written, also on a disk that
//! ignores letter case. [`looking`] is for a look at a person's repository later on, and leaves
//! no trace there. Needs Git 2.40 or newer.

use std::env;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;

use crate::{Error, Result};

/// The empty tree object. Reading attributes from it means no `.gitattributes` applies.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

fn base() -> Command {
    let mut command = Command::new("git");
    for (key, _) in env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            command.env_remove(key);
        }
    }
    command
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_ATTR_NOSYSTEM", "1");
    command
}

/// `git` reading the repository at `repo`, with fsmonitor off.
pub(crate) fn in_repo(repo: &Path) -> Command {
    let mut command = base();
    command.arg("-C").arg(repo).args(["-c", "core.fsmonitor=false"]);
    command
}

/// `git` looking around in the repository at `repo`, which goes on being its owner's: it
/// writes nothing there, not even a refreshed index, starts no program the repository names,
/// reaches no server, also not for a file a partial clone lacks, and compares files the way
/// Tollgate builds its patches, whatever the repository's attributes and settings say.
pub(crate) fn looking(repo: &Path) -> Command {
    let mut command = in_repo(repo);
    command
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "none");
    for setting in [
        "core.hooksPath=/dev/null",
        "core.attributesFile=/dev/null",
        "core.quotePath=true",
        "diff.suppressBlankEmpty=false",
    ] {
        command.args(["-c", setting]);
    }
    command
        .arg("--literal-pathspecs")
        .arg(format!("--attr-source={EMPTY_TREE}"));
    command
}

/// `git` on a Tollgate-owned throwaway repository whose git directory lives outside
/// its work tree, so the tree never contains a `.git`.
pub(crate) fn scratch(git_dir: &Path, work_tree: &Path) -> Command {
    let mut command = base();
    command.env("GIT_CONFIG_GLOBAL", "/dev/null");
    hermetic(&mut command);
    command
        .arg("--git-dir")
        .arg(git_dir)
        .arg("--work-tree")
        .arg(work_tree)
        .arg(format!("--attr-source={EMPTY_TREE}"));
    command
}

/// `git` on a repository Tollgate fetched for itself, read through its git directory
/// alone and never a work tree: no system or global config, no hooks, and attributes read
/// from the empty tree.
pub(crate) fn bare(git_dir: &Path) -> Command {
    let mut command = base();
    command.env("GIT_CONFIG_GLOBAL", "/dev/null");
    hermetic(&mut command);
    command
        .current_dir(git_dir)
        .arg("--git-dir")
        .arg(git_dir)
        .arg(format!("--attr-source={EMPTY_TREE}"));
    command
}

/// `git apply` of a patch read from stdin onto the plain directory `dir`, never on an
/// enclosing repository.
pub(crate) fn apply_in(dir: &Path) -> Command {
    let mut command = base();
    command.env("GIT_CONFIG_GLOBAL", "/dev/null");
    if let Some(parent) = dir.parent() {
        command.env("GIT_CEILING_DIRECTORIES", parent);
    }
    hermetic(&mut command);
    command
        .current_dir(dir)
        .args(["apply", "--binary", "--whitespace=nowarn", "-"]);
    command
}

fn hermetic(command: &mut Command) {
    for setting in [
        "core.autocrlf=false",
        "core.safecrlf=false",
        "core.precomposeUnicode=false",
        "core.fileMode=true",
        "core.symlinks=true",
        // `git init` turns this on where the disk ignores letter case.
        "core.ignoreCase=false",
        "core.attributesFile=/dev/null",
        "core.excludesFile=/dev/null",
        "core.hooksPath=/dev/null",
        "core.fsmonitor=false",
        "gc.auto=0",
        "user.name=Tollgate",
        "user.email=tollgate@localhost",
        "commit.gpgSign=false",
    ] {
        command.args(["-c", setting]);
    }
}

/// Runs `command`, feeding it `input` on stdin, and says whether it succeeded: for
/// commands whose failure is an answer, such as `git apply --check`. Only a command that
/// can't be run at all is an error.
pub(crate) fn succeeds(mut command: Command, what: &str, input: &[u8]) -> Result<bool> {
    let failed = |message: String| Error::Command {
        command: what.to_string(),
        message,
    };
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|e| failed(e.to_string()))?;
    let writer = child.stdin.take().map(|mut stdin| {
        let input = input.to_vec();
        thread::spawn(move || stdin.write_all(&input))
    });
    let status = child.wait().map_err(|e| failed(e.to_string()))?;
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    Ok(status.success())
}

/// Runs `command`, feeding it `input` on stdin, and returns its stdout. `what` names
/// the command in errors, such as `git diff`.
pub(crate) fn output(mut command: Command, what: &str, input: Option<&[u8]>) -> Result<Vec<u8>> {
    let failed = |message: String| Error::Command {
        command: what.to_string(),
        message,
    };
    command
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| failed(e.to_string()))?;

    let writer = match (input, child.stdin.take()) {
        (Some(input), Some(mut stdin)) => {
            let input = input.to_vec();
            Some(thread::spawn(move || stdin.write_all(&input)))
        }
        _ => None,
    };
    let output = child.wait_with_output().map_err(|e| failed(e.to_string()))?;
    if let Some(writer) = writer {
        let _ = writer.join();
    }

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let message: String = stderr.trim().chars().take(500).collect();
        return Err(failed(if message.is_empty() {
            output.status.to_string()
        } else {
            message
        }));
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The system's file is where Git was installed, so a test can't put one there. It can ask
    // Git which files it would read.
    #[test]
    fn git_reads_no_attributes_file_of_this_computer() {
        let dir = env::temp_dir();
        for (file, read) in [("GIT_ATTR_SYSTEM", ""), ("GIT_ATTR_GLOBAL", "/dev/null")] {
            for mut command in [scratch(&dir, &dir), bare(&dir)] {
                let output = command.args(["var", file]).output().unwrap();
                assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), read, "{file}");
            }
        }
    }
}
