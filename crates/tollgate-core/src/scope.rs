//! Checks an agent's changes against the effective scope rules.
//!
//! This runs after the agent finishes and before independent verification. It is the
//! second line of defense: protected paths are also mounted read-only in the sandbox,
//! but a misconfigured or escaped sandbox must still not produce an acceptable change.

use std::fmt;

use crate::rules::{Denial, EffectiveScope};
use crate::tree::{Change, ChangeKind, EntryKind};

/// One reason a set of changes is not acceptable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Violation {
    /// A protected path was added, modified or deleted.
    Protected {
        /// The changed path.
        path: String,
        /// The level that protects it.
        level: String,
        /// The protecting pattern.
        pattern: String,
    },
    /// A path outside the writable scope was changed.
    NotWritable {
        /// The changed path.
        path: String,
        /// The level whose writable list excludes it.
        level: String,
    },
    /// No level allows any writes.
    NothingWritable {
        /// The changed path.
        path: String,
    },
    /// The change creates a symlink, which could point outside the repository.
    Symlink {
        /// The symlink's path.
        path: String,
    },
    /// More files changed than the rules allow.
    TooManyFiles {
        /// Number of changed paths.
        changed: usize,
        /// The limit in force.
        limit: u32,
    },
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Violation::Protected { path, level, pattern } => write!(f, "{path} is protected by {level} rule {pattern}"),
            Violation::NotWritable { path, level } => {
                write!(f, "{path} is outside the writable paths set by {level}")
            }
            Violation::NothingWritable { path } => {
                write!(f, "{path} changed, but no rules allow any writes")
            }
            Violation::Symlink { path } => write!(f, "{path} is a symlink, which is not allowed"),
            Violation::TooManyFiles { changed, limit } => {
                write!(f, "{changed} files changed; the limit is {limit}")
            }
        }
    }
}

/// The result of a scope check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeReport {
    /// How many paths changed.
    pub changed: usize,
    /// Everything wrong with the changes. Empty means the scope check passed.
    pub violations: Vec<Violation>,
}

impl ScopeReport {
    /// Whether the changes are within scope.
    pub fn passed(&self) -> bool {
        self.violations.is_empty()
    }
}

/// Checks every change against the scope. Reports all violations, not just the first.
pub fn check(scope: &EffectiveScope, changes: &[Change]) -> ScopeReport {
    let mut violations = Vec::new();

    if let Some(limit) = scope.max_changed_files() {
        if changes.len() > limit as usize {
            violations.push(Violation::TooManyFiles {
                changed: changes.len(),
                limit,
            });
        }
    }

    for change in changes {
        let path = change.path.clone();
        if change.kind != ChangeKind::Deleted && change.after.is_some_and(|e| e.kind == EntryKind::Symlink) {
            violations.push(Violation::Symlink { path: path.clone() });
        }
        match scope.denial(&change.path) {
            None => {}
            Some(Denial::Protected { level, pattern }) => {
                violations.push(Violation::Protected { path, level, pattern })
            }
            Some(Denial::NotWritable { level }) => violations.push(Violation::NotWritable { path, level }),
            Some(Denial::NothingWritable) => violations.push(Violation::NothingWritable { path }),
        }
    }

    ScopeReport {
        changed: changes.len(),
        violations,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::sha256;
    use crate::rules::ScopeRules;
    use crate::tree::Entry;

    fn change(path: &str, kind: ChangeKind, symlink: bool) -> Change {
        let entry = Entry {
            kind: if symlink {
                EntryKind::Symlink
            } else {
                EntryKind::File { executable: false }
            },
            digest: sha256(path.as_bytes()),
            size: 1,
        };
        Change {
            path: path.to_string(),
            kind,
            before: (kind != ChangeKind::Added).then_some(entry),
            after: (kind != ChangeKind::Deleted).then_some(entry),
        }
    }

    fn scope(max: Option<u32>) -> EffectiveScope {
        let rules = ScopeRules::new("repo", Some(&["src/**"]), &["src/auth/**"], max).unwrap();
        EffectiveScope::resolve(&[rules]).unwrap()
    }

    #[test]
    fn clean_changes_pass() {
        let report = check(&scope(None), &[change("src/lib.rs", ChangeKind::Modified, false)]);
        assert!(report.passed());
        assert_eq!(report.changed, 1);
    }

    #[test]
    fn reports_every_violation() {
        let changes = [
            change("src/auth/login.rs", ChangeKind::Deleted, false),
            change("Cargo.toml", ChangeKind::Modified, false),
            change("src/escape", ChangeKind::Added, true),
            change(".git/hooks/pre-commit", ChangeKind::Added, false),
        ];
        let report = check(&scope(Some(2)), &changes);
        assert!(!report.passed());
        assert!(
            report
                .violations
                .contains(&Violation::TooManyFiles { changed: 4, limit: 2 })
        );
        assert!(
            report
                .violations
                .iter()
                .any(|v| matches!(v, Violation::Protected { path, .. } if path == "src/auth/login.rs"))
        );
        assert!(report.violations.iter().any(
            |v| matches!(v, Violation::Protected { path, level, .. } if path == ".git/hooks/pre-commit" && level == "built-in")
        ));
        assert!(report.violations.contains(&Violation::Symlink {
            path: "src/escape".into()
        }));
        assert!(report.violations.contains(&Violation::NotWritable {
            path: "Cargo.toml".into(),
            level: "repo".into()
        }));
    }

    #[test]
    fn deleting_a_symlink_is_not_a_symlink_violation() {
        let report = check(&scope(None), &[change("src/old-link", ChangeKind::Deleted, true)]);
        assert!(report.passed());
    }
}
