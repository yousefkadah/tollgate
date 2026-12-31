//! Fetching the exact revision a run starts from, and the branch a post-merge audit reads.
//!
//! Each run fetches one commit, shallowly, into a bare repository inside its own run
//! directory, which is removed with the run. The token travels in Git's environment
//! configuration rather than on the command line, where other local users could read it,
//! and Git may only use the protocols Tollgate allows (HTTPS in production).

use std::path::Path;
use std::process::{Command, Stdio};

/// One commit with everything in it.
const WHOLE: &[&str] = &["--depth=1"];

/// One commit without what is in its files.
const NAMES_ONLY: &[&str] = &["--depth=1", "--filter=blob:none"];

/// Single files, as Git itself gets those it finds missing.
const OBJECTS: &[&str] = &["--no-write-fetch-head", "--filter=blob:none"];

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
        WHOLE,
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
    fetch_tip(dest, remote, branch, authorization, protocols, WHOLE)
}

/// [`fetch_branch`] without what is in the files, where the code host can leave that out:
/// [`fetch_objects`] gets the few that are read. A host that has nothing to say for half a
/// minute isn't waited for.
pub fn fetch_names(
    dest: &Path,
    remote: &str,
    branch: &str,
    authorization: Option<&str>,
    protocols: &str,
) -> laravel::Result<String> {
    fetch_tip(dest, remote, branch, authorization, protocols, NAMES_ONLY)
}

/// Fetches those of `objects` from `remote` that the repository at `dest` lacks.
pub fn fetch_objects(
    dest: &Path,
    remote: &str,
    objects: &[String],
    authorization: Option<&str>,
    protocols: &str,
) -> laravel::Result<()> {
    let mut missing = Vec::new();
    for object in objects {
        let there = git(dest, protocols)
            .env("GIT_NO_LAZY_FETCH", "1")
            .args(["cat-file", "-e", object])
            .stderr(Stdio::null())
            .status()?;
        // Two files can be the same object.
        if !there.success() && !missing.contains(&object.as_str()) {
            missing.push(object.as_str());
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    fetch_into(dest, remote, &missing, authorization, protocols, OBJECTS)
}

/// The names of the branches at `remote`, in the order its server gives them.
pub fn branches(remote: &str, authorization: Option<&str>, protocols: &str) -> laravel::Result<Vec<String>> {
    if remote.starts_with('-') {
        return Err(laravel::Error::msg("the remote URL is not valid"));
    }
    let mut listing = git(Path::new("/"), protocols);
    signed_in(&mut listing, authorization);
    listing
        .args(["-c", "http.lowSpeedLimit=1", "-c", "http.lowSpeedTime=30"])
        .args(["ls-remote", "--heads", "--"])
        .arg(remote);
    let listed = output_of(&mut listing, "list the branches")?;
    Ok(String::from_utf8_lossy(&listed)
        .lines()
        .filter_map(|line| Some(line.split_once("\trefs/heads/")?.1.to_string()))
        .collect())
}

/// The tip of `branch`, fetched the way `how` says.
fn fetch_tip(
    dest: &Path,
    remote: &str,
    branch: &str,
    authorization: Option<&str>,
    protocols: &str,
    how: &[&str],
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
        how,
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
    how: &[&str],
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
    fetch_into(dest, remote, &[refspec], authorization, protocols, how)
}

/// One fetch of `refspecs` into the bare repository at `dest`.
fn fetch_into(
    dest: &Path,
    remote: &str,
    refspecs: &[&str],
    authorization: Option<&str>,
    protocols: &str,
    how: &[&str],
) -> laravel::Result<()> {
    let mut fetch = git(dest, protocols);
    if how != WHOLE {
        fetch.args(["-c", "http.lowSpeedLimit=1", "-c", "http.lowSpeedTime=30"]);
        // Otherwise the host is told that the commit is here, and leaves out its missing files.
        fetch.args(["-c", "fetch.negotiationAlgorithm=noop"]);
    }
    signed_in(&mut fetch, authorization);
    fetch
        .args(["fetch", "--quiet", "--no-tags", "--no-recurse-submodules"])
        .args(how)
        .arg("--")
        .arg(remote)
        .args(refspecs);
    run(&mut fetch, "fetch from the code host")
}

/// Has `git` say who asks, where a command line would show it to everyone here.
fn signed_in(git: &mut Command, authorization: Option<&str>) {
    if let Some(header) = authorization {
        git.env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "http.extraHeader")
            .env("GIT_CONFIG_VALUE_0", format!("Authorization: {header}"));
    }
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
    output_of(command, what).map(drop)
}

/// What `command` printed, or why Git could not do `what`.
fn output_of(command: &mut Command, what: &str) -> laravel::Result<Vec<u8>> {
    let output = command.output()?;
    if output.status.success() {
        return Ok(output.stdout);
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
