//! Running `git` so that neither the caller's environment nor a repository's own
//! settings change what it does.
//!
//! Every command starts without the caller's `GIT_*` variables and with replace objects
//! off. [`in_repo`] reads a person's repository and still honours their global config
//! (for `safe.directory`, for example). [`scratch`] drives the throwaway repositories
//! Tollgate builds patches in: no system or global config, no hooks, no ignores, and
//! attributes read from the empty tree, so a `.gitattributes` file in the code cannot
//! convert line endings or mark files binary. Needs Git 2.40 or newer.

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
        .env("GIT_CONFIG_NOSYSTEM", "1");
    command
}

/// `git` reading the repository at `repo`, with fsmonitor off.
pub(crate) fn in_repo(repo: &Path) -> Command {
    let mut command = base();
    command.arg("-C").arg(repo).args(["-c", "core.fsmonitor=false"]);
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
