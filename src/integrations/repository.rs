//! Fetching the exact revision a run starts from, and the branch a post-merge audit reads.
//!
//! Each run fetches one commit, shallowly, into a bare repository inside its own run
//! directory, which is removed with the run. The token travels in Git's environment
//! configuration rather than on the command line, where other local users could read it,
//! and Git may only use the protocols Tollgate allows (HTTPS in production).

use std::path::Path;
use std::process::{Command, Stdio};

/// Fetches `commit` from `remote` into a new bare repository at `dest`.
pub fn fetch_commit(
    dest: &Path,
    remote: &str,
    commit: &str,
    authorization: Option<&str>,
    protocols: &str,
) -> laravel::Result<()> {
    if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(laravel::Error::msg(format!("`{commit}` is not a full commit ID")));
    }
    fetch(
        dest,
        remote,
        &format!("+{commit}:refs/tollgate/base"),
        authorization,
        protocols,
    )?;

    let check = git(dest, protocols)
        .args(["cat-file", "-e", &format!("{commit}^{{commit}}")])
        .output()?;
    if !check.status.success() {
        return Err(laravel::Error::msg(format!(
            "the code host did not return commit {commit}"
        )));
    }
    Ok(())
}

/// Fetches the tip of `branch` from `remote` into a new bare repository at `dest`, and
/// returns its commit ID. Post-merge audits read a branch this way.
pub fn fetch_branch(
    dest: &Path,
    remote: &str,
    branch: &str,
    authorization: Option<&str>,
    protocols: &str,
) -> laravel::Result<String> {
    let reference = format!("refs/heads/{branch}");
    let valid = git(dest.parent().unwrap_or(dest), protocols)
        .args(["check-ref-format", &reference])
        .output()?;
    if branch.starts_with('-') || !valid.status.success() {
        return Err(laravel::Error::msg(format!("`{branch}` is not a branch name")));
    }
    fetch(
        dest,
        remote,
        &format!("+{reference}:refs/tollgate/tip"),
        authorization,
        protocols,
    )?;

    let tip = git(dest, protocols)
        .args(["rev-parse", "--verify", "--quiet", "refs/tollgate/tip^{commit}"])
        .output()?;
    let tip = String::from_utf8_lossy(&tip.stdout).trim().to_string();
    if tip.len() != 40 || !tip.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(laravel::Error::msg(format!(
            "the code host did not return branch {branch}"
        )));
    }
    Ok(tip)
}

/// One shallow fetch of `refspec` into a new bare repository at `dest`.
fn fetch(
    dest: &Path,
    remote: &str,
    refspec: &str,
    authorization: Option<&str>,
    protocols: &str,
) -> laravel::Result<()> {
    if remote.starts_with('-') {
        return Err(laravel::Error::msg("the remote URL is not valid"));
    }

    run(
        git(dest.parent().unwrap_or(dest), protocols)
            .args(["init", "--quiet", "--bare"])
            .arg(dest),
        "create the repository",
    )?;

    let mut fetch = git(dest, protocols);
    if let Some(header) = authorization {
        fetch
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.extraHeader")
            .env("GIT_CONFIG_VALUE_0", format!("Authorization: {header}"));
    }
    fetch
        .args([
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-recurse-submodules",
            "--depth=1",
            "--",
        ])
        .arg(remote)
        .arg(refspec);
    run(&mut fetch, "fetch from the code host")
}

fn git(dir: &Path, protocols: &str) -> Command {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "gc.auto=0",
            "-c",
            "credential.helper=",
        ])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", "/nonexistent")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "/bin/false")
        .env("GIT_ALLOW_PROTOCOL", protocols)
        .env("GIT_PROTOCOL_FROM_USER", "0")
        .stdin(Stdio::null());
    command
}

fn run(command: &mut Command, what: &str) -> laravel::Result<()> {
    let output = command.output()?;
    if output.status.success() {
        return Ok(());
    }
    // Git's own message, which never contains the header: Git does not echo extraHeader.
    let stderr = String::from_utf8_lossy(&output.stderr);
    let message: String = stderr
        .lines()
        .filter(|line| !line.to_lowercase().contains("authorization"))
        .collect::<Vec<_>>()
        .join(" ");
    Err(laravel::Error::msg(format!(
        "Git could not {what}: {}",
        message.chars().take(300).collect::<String>()
    )))
}
