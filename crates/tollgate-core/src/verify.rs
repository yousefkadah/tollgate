//! Independent verification.
//!
//! The base branch's required checks run on a fresh copy of the seal with the patch
//! applied, each in a new sandbox with no network. The agent's own work tree, its
//! output and its claims play no part. The [`Report`] records every command, its exit,
//! its duration and hashes of its output, and its hash feeds the candidate.
//!
//! Checks that need services, such as a database, get the ones the rules declare,
//! started for this verification alone on a network that reaches nothing else, and
//! removed when it ends. The report names each one with its image.

use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::hash::{Digest, FieldHasher, sha256};
use crate::patch::Patch;
use crate::rules::EffectiveScope;
use crate::sandbox::{Exit, Image, Network, Outcome, RunSpec, RunningServices, Sandbox, ServiceUsed, Services};
use crate::scope::submodule_violation;
use crate::seal::Seal;
use crate::tree::EntryKind;
use crate::{Error, Result};

/// A check the base branch requires, such as `tests: cargo test --locked`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequiredCheck {
    /// A short, stable name: lowercase letters, digits, `.`, `_` and `-`.
    pub name: String,
    /// Program and arguments, run in the patched tree.
    pub command: Vec<String>,
}

impl RequiredCheck {
    /// A named check.
    pub fn new(name: &str, command: &[&str]) -> Result<RequiredCheck> {
        let valid = (1..=64).contains(&name.len())
            && name
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b));
        if !valid {
            return Err(Error::InvalidRunSpec {
                reason: format!("{name:?} is not a valid check name"),
            });
        }
        if command.is_empty() || command[0].is_empty() || command.iter().any(|a| a.contains('\0')) {
            return Err(Error::InvalidRunSpec {
                reason: format!("check {name} needs a command without NUL bytes"),
            });
        }
        Ok(RequiredCheck {
            name: name.to_string(),
            command: command.iter().map(|s| s.to_string()).collect(),
        })
    }
}

/// The required checks in force for one run, after combining every level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checks {
    checks: Vec<RequiredCheck>,
}

impl Checks {
    /// Combines checks from every level, most general first. Like scope rules, a lower
    /// level can only add checks. Two levels that define the same check name with
    /// different commands are refused rather than silently resolved.
    pub fn resolve(levels: &[(&str, Vec<RequiredCheck>)]) -> Result<Checks> {
        let mut checks: Vec<RequiredCheck> = Vec::new();
        for (level, declared) in levels {
            for check in declared {
                match checks.iter().find(|c| c.name == check.name) {
                    Some(existing) if existing.command != check.command => {
                        return Err(Error::InvalidRunSpec {
                            reason: format!("{level} redefines check {} with a different command", check.name),
                        });
                    }
                    Some(_) => {}
                    None => checks.push(check.clone()),
                }
            }
        }
        checks.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Checks { checks })
    }

    /// Checks in name order.
    pub fn iter(&self) -> impl Iterator<Item = &RequiredCheck> {
        self.checks.iter()
    }

    /// Number of checks.
    pub fn len(&self) -> usize {
        self.checks.len()
    }

    /// Whether no check is required.
    pub fn is_empty(&self) -> bool {
        self.checks.is_empty()
    }

    /// A stable hash of the checks, whatever order they were declared in.
    pub fn fingerprint(&self) -> Digest {
        let mut hasher = FieldHasher::new("tollgate.checks.v1");
        hasher.text(&self.checks.len().to_string());
        for check in &self.checks {
            hasher.text(&check.name).text(&check.command.len().to_string());
            for arg in &check.command {
                hasher.text(arg);
            }
        }
        hasher.finish()
    }
}

/// The fingerprint of every rule a run used, for the candidate: scope, checks and the
/// services checks run beside. Rules without services keep the fingerprint they had
/// before services existed.
pub fn rules_fingerprint(scope: &EffectiveScope, checks: &Checks, services: &Services) -> Digest {
    let mut hasher = FieldHasher::new("tollgate.rules.v1");
    hasher.digest(&scope.fingerprint()).digest(&checks.fingerprint());
    if !services.is_empty() {
        hasher.text("services").digest(&services.fingerprint());
    }
    hasher.finish()
}

/// What one required check did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckResult {
    /// The check's name.
    pub name: String,
    /// The command that ran.
    pub command: Vec<String>,
    /// How it ended.
    pub exit: Exit,
    /// How long it ran.
    pub duration: Duration,
    /// SHA-256 of its standard output.
    pub stdout: Digest,
    /// SHA-256 of its standard error.
    pub stderr: Digest,
    /// Whether output was cut off before hashing.
    pub truncated: bool,
    /// The end of what a failed check printed ([`printed`]), for people and for the next
    /// attempt's agent. Empty for a check that passed. Nothing is decided from it, so the
    /// report's hash covers the digests and not this.
    pub printed: String,
}

impl CheckResult {
    /// Whether the check exited with status 0.
    pub fn passed(&self) -> bool {
        self.exit == Exit::Code(0)
    }
}

/// The most characters of a failed check's output that are kept.
const PRINTED: usize = 6000;

/// The end of what a command printed, its standard output and then its standard error, as
/// plain text: without terminal colours, control characters or anything invisible. Each
/// gets half of the room, and what one leaves goes to the other. Text that was cut starts
/// with an ellipsis. Reading the result again gives the same text.
pub fn printed(stdout: &[u8], stderr: &[u8]) -> String {
    let (stdout, stderr) = (plain(stdout), plain(stderr));
    let (out, err) = (stdout.chars().count(), stderr.chars().count());
    let half = PRINTED / 2;
    let out_room = half.max(PRINTED.saturating_sub(err));
    let err_room = half.max(PRINTED.saturating_sub(out));
    let parts = [end_of(&stdout, out, out_room), end_of(&stderr, err, err_room)];
    let parts: Vec<&str> = parts
        .iter()
        .map(String::as_str)
        .filter(|part| !part.is_empty())
        .collect();
    parts.join("\n")
}

/// The last `room` characters of `text`, from the start of a line where one starts there.
fn end_of(text: &str, length: usize, room: usize) -> String {
    if length <= room {
        return text.to_string();
    }
    // Room for the ellipsis and its line break.
    let end: String = text.chars().skip(length - room + 2).collect();
    let from_a_line = end.split_once('\n').map_or(end.as_str(), |(_, rest)| rest);
    format!("…\n{from_a_line}")
}

/// Output as a reader would see it: no escape sequences, control characters or invisible
/// ones, and one kind of line break.
pub(crate) fn plain(output: &[u8]) -> String {
    let text = String::from_utf8_lossy(output)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            skip_escape(&mut chars);
        } else if c == '\n' || c == '\t' || !(c.is_control() || crate::ticket::is_invisible(c)) {
            plain.push(c);
        }
    }
    plain.trim_matches('\n').trim_end().to_string()
}

/// Reads past a terminal's escape sequence, after its escape character: `[…m` and the like
/// up to a letter, or `]…` up to a bell or the next escape.
fn skip_escape(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) {
    match chars.next() {
        Some('[') => {
            for c in chars.by_ref() {
                if ('@'..='~').contains(&c) || c == '\n' {
                    break;
                }
            }
        }
        Some(']') => {
            while let Some(c) = chars.next() {
                if c == '\u{7}' || c == '\n' {
                    break;
                }
                if c == '\u{1b}' {
                    chars.next();
                    break;
                }
            }
        }
        _ => {}
    }
}

/// The verification report for one patch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// Tree hash of the seal the patch was applied to.
    pub seal: Digest,
    /// Digest of the patch that was verified.
    pub patch: Digest,
    /// Tree hash after applying the patch.
    pub tree: Digest,
    /// The image the checks ran in.
    pub image: String,
    /// The sandbox driver, such as `docker`.
    pub sandbox: String,
    /// Whether that sandbox isolates the checks from the host.
    pub isolated: bool,
    /// Every check, in name order.
    pub checks: Vec<CheckResult>,
    /// The services the checks ran beside, in name order. Empty when the rules declare
    /// none.
    pub services: Vec<ServiceUsed>,
}

impl Report {
    /// Whether at least one check ran and every check passed.
    pub fn passed(&self) -> bool {
        !self.checks.is_empty() && self.checks.iter().all(CheckResult::passed)
    }

    /// Fails unless the report is for exactly `checks`, in their order, run in `image`
    /// beside exactly `services`. A report made on another machine names its own checks
    /// and services, so it counts only if it answers the ones the rules require.
    pub fn answers(&self, checks: &Checks, services: &Services, image: &Image) -> Result<()> {
        let asked = checks.iter().map(|check| (&check.name, &check.command));
        let answered = self.checks.iter().map(|check| (&check.name, &check.command));
        if self.image != image.as_str() || !asked.eq(answered) || self.services != services.used() {
            return Err(Error::NotVerified {
                reason: "the verification report is for other checks, other services or another image",
            });
        }
        Ok(())
    }

    /// The hash the candidate binds.
    pub fn hash(&self) -> Digest {
        let mut hasher = FieldHasher::new("tollgate.verification.v1");
        hasher
            .digest(&self.seal)
            .digest(&self.patch)
            .digest(&self.tree)
            .text(&self.image)
            .text(&self.sandbox)
            .text(if self.isolated { "isolated" } else { "not-isolated" })
            .text(&self.checks.len().to_string());
        for check in &self.checks {
            hasher.text(&check.name).text(&check.command.len().to_string());
            for arg in &check.command {
                hasher.text(arg);
            }
            hasher
                .text(&exit_text(check.exit))
                .text(&check.duration.as_millis().to_string())
                .digest(&check.stdout)
                .digest(&check.stderr)
                .text(if check.truncated { "truncated" } else { "complete" });
        }
        // Reports without services keep the hash they had before services existed.
        if !self.services.is_empty() {
            hasher.text("services").text(&self.services.len().to_string());
            for service in &self.services {
                hasher.text(&service.name).text(&service.image);
            }
        }
        hasher.finish()
    }
}

pub(crate) fn exit_text(exit: Exit) -> String {
    match exit {
        Exit::Code(code) => format!("code:{code}"),
        Exit::Signal => "signal".to_string(),
        Exit::TimedOut => "timed-out".to_string(),
        Exit::Stopped => "stopped".to_string(),
    }
}

/// Applies `patch` to a fresh copy of `seal` in `dest` (which must not exist yet) and
/// runs every check there, each in a new sandbox with no network and `timeout`. With
/// `services`, the sandbox starts them first, the checks share only their network, and
/// they are removed before this returns. A sandbox that can't keep them apart refuses.
///
/// Refuses to run without checks: a verification that checks nothing proves nothing.
/// `dest` is left in place for inspection; remove it when done.
#[allow(clippy::too_many_arguments)]
pub fn run(
    sandbox: &dyn Sandbox,
    image: &Image,
    seal: &Seal,
    patch: &Patch,
    checks: &Checks,
    services: &Services,
    dest: &Path,
    timeout: Duration,
) -> Result<Report> {
    if checks.is_empty() {
        return Err(Error::NotVerified {
            reason: "no required checks are configured, so verification would prove nothing",
        });
    }
    let tree = patch.apply(seal, dest)?;
    let (results, used) = run_checks(sandbox, image, checks, services, dest, timeout)?;
    Ok(Report {
        seal: seal.tree_hash(),
        patch: patch.digest(),
        tree: tree.tree_hash(),
        image: image.as_str().to_string(),
        sandbox: sandbox.name().to_string(),
        isolated: sandbox.isolated(),
        checks: results,
        services: used,
    })
}

/// Runs every check on what is in `dest`, beside services started for them alone.
fn run_checks(
    sandbox: &dyn Sandbox,
    image: &Image,
    checks: &Checks,
    services: &Services,
    dest: &Path,
    timeout: Duration,
) -> Result<(Vec<CheckResult>, Vec<ServiceUsed>)> {
    let running = if services.is_empty() {
        None
    } else {
        Some(sandbox.start_services(services)?)
    };

    let mut results = Vec::new();
    for check in checks.iter() {
        let command: Vec<&str> = check.command.iter().map(String::as_str).collect();
        let outcome = offline(sandbox, image, &command, running.as_ref(), dest, timeout)?;
        results.push(CheckResult {
            name: check.name.clone(),
            command: check.command.clone(),
            exit: outcome.exit,
            duration: outcome.duration,
            stdout: sha256(&outcome.stdout),
            stderr: sha256(&outcome.stderr),
            truncated: outcome.truncated,
            printed: match outcome.exit {
                Exit::Code(0) => String::new(),
                _ => printed(&outcome.stdout, &outcome.stderr),
            },
        });
    }

    let used = running.map(|running| running.used().to_vec()).unwrap_or_default();
    Ok((results, used))
}

/// Runs `command` on what is in `dest`, with no network but the one of `services`. Nobody has a
/// use for what it leaves in `dest`.
pub(crate) fn offline(
    sandbox: &dyn Sandbox,
    image: &Image,
    command: &[&str],
    services: Option<&RunningServices>,
    dest: &Path,
    timeout: Duration,
) -> Result<Outcome> {
    let mut spec = RunSpec::new(image.clone(), dest, command);
    spec.network = Network::None;
    spec.timeout = timeout;
    spec.discard_changes = true;
    if let Some(services) = services {
        services.apply(&mut spec)?;
    }
    sandbox.run(&spec)
}

/// A command as someone would type it.
pub(crate) fn shown(command: &[String]) -> String {
    let plain = |arg: &String| {
        !arg.is_empty()
            && arg
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c))
    };
    command
        .iter()
        .map(|arg| match plain(arg) {
            true => arg.clone(),
            false => format!("'{}'", arg.replace('\'', "'\\''")),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What [`pass_on_broken_code`] puts in place of code: brackets nobody closes, outside and
/// inside PHP's tags, which no language and no data format reads as valid.
const BROKEN: &str = "{[( <?php {[(\n";

/// The names of the `checks` that still pass when every file `scope` lets an agent change is
/// broken, in name order. Passing one of these says nothing about a change. They run as
/// [`run`] runs them, on a copy of `seal` in `dest`, which must not exist yet.
#[allow(clippy::too_many_arguments)]
pub fn pass_on_broken_code(
    sandbox: &dyn Sandbox,
    image: &Image,
    seal: &Seal,
    scope: &EffectiveScope,
    checks: &Checks,
    services: &Services,
    dest: &Path,
    timeout: Duration,
) -> Result<Vec<String>> {
    seal.restore(dest)?;
    for (path, entry) in seal.manifest.iter() {
        let changeable = scope.denial(path).is_none() && submodule_violation(&seal.submodules, path).is_none();
        if entry.kind != EntryKind::Symlink && changeable {
            fs::write(dest.join(path), BROKEN).map_err(|e| Error::io(path, e))?;
        }
    }
    let (results, _) = run_checks(sandbox, image, checks, services, dest, timeout)?;
    Ok(results
        .into_iter()
        .filter(|check| check.exit == Exit::Code(0))
        .map(|check| check.name)
        .collect())
}

/// What an analyze run reports instead of a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Findings {
    /// The agent's findings, as written.
    pub text: String,
}

impl Findings {
    /// Wraps an analyze run's report.
    pub fn new(text: impl Into<String>) -> Findings {
        Findings { text: text.into() }
    }

    /// A hash for the journal.
    pub fn hash(&self) -> Digest {
        let mut hasher = FieldHasher::new("tollgate.findings.v1");
        hasher.text(&self.text);
        hasher.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::ScopeRules;

    fn check(name: &str, command: &[&str]) -> RequiredCheck {
        RequiredCheck::new(name, command).unwrap()
    }

    #[test]
    fn check_names_and_commands_are_validated() {
        assert!(RequiredCheck::new("Tests", &["cargo", "test"]).is_err());
        assert!(RequiredCheck::new("", &["cargo", "test"]).is_err());
        assert!(RequiredCheck::new("tests", &[]).is_err());
        assert!(RequiredCheck::new("tests", &["cargo\0", "test"]).is_err());
        assert!(RequiredCheck::new("unit-tests_2.0", &["cargo", "test"]).is_ok());
    }

    #[test]
    fn levels_only_add_checks_and_conflicts_are_refused() {
        let org = vec![check("secrets", &["gitleaks", "detect"])];
        let repo = vec![
            check("tests", &["cargo", "test"]),
            check("secrets", &["gitleaks", "detect"]),
        ];
        let checks = Checks::resolve(&[("org", org.clone()), ("repo", repo)]).unwrap();
        let names: Vec<&str> = checks.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["secrets", "tests"]);

        let weaker = vec![check("secrets", &["true"])];
        assert!(Checks::resolve(&[("org", org), ("repo", weaker)]).is_err());
    }

    #[test]
    fn fingerprints_ignore_order_but_not_content() {
        let a = Checks::resolve(&[("org", vec![check("a", &["x"]), check("b", &["y"])])]).unwrap();
        let b = Checks::resolve(&[("org", vec![check("b", &["y"]), check("a", &["x"])])]).unwrap();
        let c = Checks::resolve(&[("org", vec![check("a", &["x", "--fast"]), check("b", &["y"])])]).unwrap();
        assert_eq!(a.fingerprint(), b.fingerprint());
        assert_ne!(a.fingerprint(), c.fingerprint());

        let scope = EffectiveScope::resolve(&[ScopeRules::new("org", Some(&["**"]), &[], None).unwrap()]).unwrap();
        let none = Services::default();
        assert_ne!(
            rules_fingerprint(&scope, &a, &none),
            rules_fingerprint(&scope, &c, &none)
        );
    }

    fn report() -> Report {
        Report {
            seal: sha256(b"seal"),
            patch: sha256(b"patch"),
            tree: sha256(b"tree"),
            image: "img@sha256:00".into(),
            sandbox: "docker".into(),
            isolated: true,
            checks: vec![CheckResult {
                name: "tests".into(),
                command: vec!["cargo".into(), "test".into()],
                exit: Exit::Code(0),
                duration: Duration::from_millis(1200),
                stdout: sha256(b"ok"),
                stderr: sha256(b""),
                truncated: false,
                printed: String::new(),
            }],
            services: Vec::new(),
        }
    }

    #[test]
    fn the_report_hash_leaves_out_what_a_check_printed() {
        let base = report();
        let mut other = base.clone();
        other.checks[0].printed = "left: 0, right: 4".into();
        assert_eq!(other.hash(), base.hash());
    }

    #[test]
    fn the_report_hash_covers_every_field() {
        let base = report();
        assert!(base.passed());
        type Change = Box<dyn Fn(&mut Report)>;
        let variants: Vec<Change> = vec![
            Box::new(|r| r.seal = sha256(b"other")),
            Box::new(|r| r.patch = sha256(b"other")),
            Box::new(|r| r.tree = sha256(b"other")),
            Box::new(|r| r.image = "img@sha256:01".into()),
            Box::new(|r| r.sandbox = "local".into()),
            Box::new(|r| r.isolated = false),
            Box::new(|r| r.checks[0].exit = Exit::Code(1)),
            Box::new(|r| r.checks[0].command.push("--ignored".into())),
            Box::new(|r| r.checks[0].stdout = sha256(b"other")),
            Box::new(|r| r.checks[0].duration = Duration::from_millis(1)),
            Box::new(|r| r.checks[0].truncated = true),
            Box::new(|r| r.checks.clear()),
            Box::new(|r| {
                r.services.push(ServiceUsed {
                    name: "postgres".into(),
                    image: "postgres@sha256:00".into(),
                })
            }),
        ];
        for change in variants {
            let mut other = base.clone();
            change(&mut other);
            assert_ne!(other.hash(), base.hash(), "{other:?}");
        }
    }

    #[test]
    fn a_report_with_no_checks_or_a_failure_does_not_pass() {
        let mut empty = report();
        empty.checks.clear();
        assert!(!empty.passed());
        let mut failed = report();
        failed.checks[0].exit = Exit::TimedOut;
        assert!(!failed.passed());
    }
}
