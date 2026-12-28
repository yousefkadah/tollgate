//! Checks an agent's changes against the effective scope rules.
//!
//! This runs after the agent finishes and before independent verification. It is the
//! second line of defense: protected paths are also mounted read-only in the sandbox,
//! but a misconfigured or escaped sandbox must still not produce an acceptable change.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;

use crate::glob::{fold_path, normalize_path};
use crate::rules::{Denial, EffectiveScope, Mode};
use crate::sandbox::protected_paths;
use crate::seal::Seal;
use crate::tree::{Change, ChangeKind, EntryKind, Manifest};
use crate::{Error, Result};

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
    /// A file changed in an analyze run, which may not change anything.
    ReadOnlyRun {
        /// The changed path.
        path: String,
    },
    /// A path that links to another repository was changed, or something was put inside it
    /// or in place of a folder it is in.
    Submodule {
        /// The changed path.
        path: String,
        /// The path that links to another repository.
        submodule: String,
    },
    /// `.gitmodules` was changed in a repository that links to others: it says where their
    /// content comes from.
    SubmoduleSources {
        /// The changed path.
        path: String,
    },
    /// A new path names the same file as another the way macOS and Windows compare names
    /// by default ([`fold_path`]). On such a checkout one would overwrite the other.
    SameName {
        /// The new path.
        path: String,
        /// The path it clashes with.
        other: String,
    },
}

impl Violation {
    /// The changed path that is the reason, unless it is the change as a whole.
    pub fn path(&self) -> Option<&str> {
        match self {
            Violation::Protected { path, .. }
            | Violation::NotWritable { path, .. }
            | Violation::NothingWritable { path }
            | Violation::Symlink { path }
            | Violation::ReadOnlyRun { path }
            | Violation::Submodule { path, .. }
            | Violation::SubmoduleSources { path }
            | Violation::SameName { path, .. } => Some(path),
            Violation::TooManyFiles { .. } => None,
        }
    }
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
            Violation::Submodule { path, submodule } if path == submodule => {
                write!(f, "{path} links to another repository, and such links stay as they are")
            }
            Violation::Submodule { path, submodule } => write!(
                f,
                "{path} would change {submodule}, which links to another repository, and such links stay as they are"
            ),
            Violation::SubmoduleSources { path } => {
                write!(
                    f,
                    "{path} says where the repository's submodules come from, which stays as it is"
                )
            }
            Violation::ReadOnlyRun { path } => write!(f, "{path} changed, but analyze runs change nothing"),
            Violation::SameName { path, other } => {
                write!(f, "{path} names the same file as {other} on macOS and Windows")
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

/// What an agent changed, and whether that is acceptable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inspection {
    /// Every change from the sealed tree to the work tree, in path order.
    pub changes: Vec<Change>,
    /// The scope check of those changes.
    pub report: ScopeReport,
}

/// The one of `submodules`, a seal's links to other repositories, that a change to `path`
/// would touch: the link itself, something inside it, or a file in place of a folder it is
/// in. Names are compared the way macOS and Windows compare them ([`fold_path`]).
pub fn submodule_at<'a>(submodules: &'a [String], path: &str) -> Option<&'a str> {
    let path = fold_path(path);
    let holds = |folder: &str, inner: &str| inner.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'));
    submodules
        .iter()
        .find(|submodule| {
            let submodule = fold_path(submodule);
            submodule == path || holds(&submodule, &path) || holds(&path, &submodule)
        })
        .map(String::as_str)
}

/// Every change in `changes` that would touch one of `submodules`, a seal's links to other
/// repositories, or say that one comes from somewhere else. A manifest never shows the links
/// themselves, so this is what keeps them as they are. With links in the repository its
/// `.gitmodules` stays as it is too.
pub fn submodules_touched(submodules: &[String], changes: &[Change]) -> Vec<Violation> {
    changes
        .iter()
        .filter_map(|change| submodule_violation(submodules, &change.path))
        .collect()
}

/// What is wrong with changing `path` in a repository with these links to others, if
/// anything.
pub(crate) fn submodule_violation(submodules: &[String], path: &str) -> Option<Violation> {
    if !submodules.is_empty() && fold_path(path) == ".gitmodules" {
        return Some(Violation::SubmoduleSources { path: path.to_string() });
    }
    submodule_at(submodules, path).map(|submodule| Violation::Submodule {
        path: path.to_string(),
        submodule: submodule.to_string(),
    })
}

/// Every new path in `changes` that names the same file as another path of `after`, the
/// tree with the changes made, compared the way macOS and Windows compare names
/// ([`fold_path`]). A directory counts by its name too, so `Docs/new.md` clashes with an
/// existing `docs/`, and so does the path of one of `submodules`. Changing or deleting a
/// path adds no clash, so only new paths are checked, and clashes already in the
/// repository don't block other changes.
pub fn same_names(after: &Manifest, submodules: &[String], changes: &[Change]) -> Vec<Violation> {
    let mut names: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
    let paths = after.iter().map(|(path, _)| path);
    for path in paths.chain(submodules.iter().map(String::as_str)) {
        for prefix in prefixes(path) {
            names.entry(fold_path(prefix)).or_default().insert(prefix);
        }
    }
    changes
        .iter()
        .filter(|change| change.kind == ChangeKind::Added)
        .filter_map(|change| {
            let other = prefixes(&change.path).find_map(|prefix| {
                let same = names.get(&fold_path(prefix))?;
                same.iter()
                    .find(|other| **other != prefix)
                    .map(|other| other.to_string())
            })?;
            Some(Violation::SameName {
                path: change.path.clone(),
                other,
            })
        })
        .collect()
}

/// `a`, `a/b` and `a/b/c` for `a/b/c`.
pub(crate) fn prefixes(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/')
        .map(|(end, _)| &path[..end])
        .chain(std::iter::once(path))
}

/// Diffs the work tree against the seal and checks the changes for a run in `mode`.
/// Nothing the agent wrote to `.git` or elsewhere is trusted: the changes come from the
/// manifests alone. In an analyze run every change is a violation.
pub fn inspect(mode: Mode, scope: &EffectiveScope, seal: &Seal, work_tree: &Path) -> Result<Inspection> {
    let after = Manifest::scan(work_tree)?;
    let changes = seal.manifest.diff(&after);
    let mut report = check(scope, &changes);
    report.violations.extend(submodules_touched(&seal.submodules, &changes));
    report.violations.extend(same_names(&after, &seal.submodules, &changes));
    if !mode.writes() {
        report
            .violations
            .extend(changes.iter().map(|c| Violation::ReadOnlyRun { path: c.path.clone() }));
    }
    Ok(Inspection { changes, report })
}

/// The paths in `work_tree` to mount read-only for a run in `mode`: the protected
/// paths, or for an analyze run every top-level entry. Symlinks are never mounted.
pub fn read_only_paths(mode: Mode, scope: &EffectiveScope, work_tree: &Path) -> Result<Vec<String>> {
    if mode.writes() {
        return protected_paths(scope, work_tree);
    }
    let mut paths = Vec::new();
    let listing = fs::read_dir(work_tree).map_err(|e| Error::io(work_tree.display().to_string(), e))?;
    for item in listing {
        let item = item.map_err(|e| Error::io(work_tree.display().to_string(), e))?;
        let file_type = item
            .file_type()
            .map_err(|e| Error::io(item.path().display().to_string(), e))?;
        if file_type.is_dir() || file_type.is_file() {
            let name = item.file_name();
            let name = name.to_str().ok_or_else(|| Error::InvalidPath {
                path: item.path().display().to_string(),
                reason: "file name is not valid UTF-8",
            })?;
            paths.push(normalize_path(name)?);
        }
    }
    paths.sort();
    Ok(paths)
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

    // THREAT-MODEL.md, T8: on a macOS or Windows checkout these overwrite the protected
    // file, so they are protected too.
    #[test]
    fn protected_paths_hold_whatever_the_letter_case() {
        for path in [
            "src/Auth/login.rs",
            "SRC/AUTH/login.rs",
            "src/auth./login.rs",
            "src/auth /login.rs",
            "src/auth/login.rs::$DATA",
            ".Git/hooks/pre-commit",
            ".TOLLGATE/rules.json",
        ] {
            let report = check(&scope(None), &[change(path, ChangeKind::Added, false)]);
            assert!(
                report
                    .violations
                    .iter()
                    .any(|v| matches!(v, Violation::Protected { .. })),
                "{path}: {:?}",
                report.violations
            );
        }
        // Writable paths stay exact: case never makes more writable.
        let report = check(&scope(None), &[change("SRC/lib.rs", ChangeKind::Added, false)]);
        assert_eq!(
            report.violations,
            [Violation::NotWritable {
                path: "SRC/lib.rs".into(),
                level: "repo".into()
            }]
        );
    }

    #[test]
    fn a_new_path_may_not_name_the_same_file_as_another() {
        let mut after = Manifest::new();
        let file = change("x", ChangeKind::Added, false).after.unwrap();
        for path in [
            "README.md",
            "readme.MD",
            "docs/guide.md",
            "Docs/new.md",
            "src/new.rs",
            "notes.",
            "keep/a",
            "KEEP/b",
        ] {
            after.insert(path, file).unwrap();
        }
        let changes = [
            change("readme.MD", ChangeKind::Added, false),
            change("Docs/new.md", ChangeKind::Added, false),
            change("src/new.rs", ChangeKind::Added, false),
            change("notes.", ChangeKind::Added, false),
            change("README.md", ChangeKind::Modified, false),
            change("keep/a", ChangeKind::Modified, false),
        ];
        assert_eq!(
            same_names(&after, &[], &changes),
            [
                Violation::SameName {
                    path: "readme.MD".into(),
                    other: "README.md".into()
                },
                Violation::SameName {
                    path: "Docs/new.md".into(),
                    other: "docs".into()
                },
            ]
        );
        assert_eq!(
            Violation::SameName {
                path: "Docs/new.md".into(),
                other: "docs".into()
            }
            .to_string(),
            "Docs/new.md names the same file as docs on macOS and Windows"
        );

        let mut after = Manifest::new();
        after.insert("notes", file).unwrap();
        after.insert("notes.", file).unwrap();
        assert_eq!(
            same_names(&after, &[], &[change("notes.", ChangeKind::Added, false)]),
            [Violation::SameName {
                path: "notes.".into(),
                other: "notes".into()
            }]
        );

        // A folder that holds nothing but a link to another repository counts too.
        let mut after = Manifest::new();
        after.insert("Vendor/notes", file).unwrap();
        assert_eq!(
            same_names(
                &after,
                &["vendor/lib".to_string()],
                &[change("Vendor/notes", ChangeKind::Added, false)]
            ),
            [Violation::SameName {
                path: "Vendor/notes".into(),
                other: "vendor".into()
            }]
        );
    }

    #[test]
    fn deleting_a_symlink_is_not_a_symlink_violation() {
        let report = check(&scope(None), &[change("src/old-link", ChangeKind::Deleted, true)]);
        assert!(report.passed());
    }
}
