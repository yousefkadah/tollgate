//! Code-scope rules and how levels combine.
//!
//! Rules are set at several levels (organization, team, repository). A lower level can
//! only make things stricter:
//!
//! - **Protected paths** are the union of every level's list, plus [`ALWAYS_PROTECTED`].
//! - **Writable paths** must be allowed by *every* level that declares a list. A level
//!   that declares none adds no restriction. If no level declares one, nothing is
//!   writable: the scope fails closed.
//! - **Max changed files** is the smallest limit any level sets.
//!
//! [`EffectiveScope::fingerprint`] gives a stable hash of the resolved rules so every
//! run can record exactly which rules it ran under.

use std::fmt;

use crate::glob::{self, Pattern};
use crate::hash::{Digest, FieldHasher};
use crate::{Error, Result};

/// Paths no rule can make writable: Git internals and Tollgate's own repo settings.
pub const ALWAYS_PROTECTED: [&str; 2] = [".git/**", ".tollgate/**"];

/// How sensitive a repository's code is, from least to most sensitive.
///
/// Routing uses this to decide which model providers may see the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DataClass {
    /// Safe to share with anyone.
    Public,
    /// Internal company code.
    Internal,
    /// Code under contractual or customer confidentiality.
    Confidential,
    /// Code that must stay on approved, usually local, models.
    Restricted,
}

impl DataClass {
    /// Stable lowercase name.
    pub fn as_str(&self) -> &'static str {
        match self {
            DataClass::Public => "public",
            DataClass::Internal => "internal",
            DataClass::Confidential => "confidential",
            DataClass::Restricted => "restricted",
        }
    }

    /// Parses a stable lowercase name.
    pub fn parse(name: &str) -> Option<DataClass> {
        match name {
            "public" => Some(DataClass::Public),
            "internal" => Some(DataClass::Internal),
            "confidential" => Some(DataClass::Confidential),
            "restricted" => Some(DataClass::Restricted),
            _ => None,
        }
    }

    /// Whether code of this class may be handled under a limit; no limit allows any class.
    pub fn within(self, limit: Option<DataClass>) -> bool {
        limit.is_none_or(|limit| self <= limit)
    }
}

impl fmt::Display for DataClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What an agent run is allowed to produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Read-only: the agent can only report findings.
    Analyze,
    /// The agent proposes a diff, but it is never delivered automatically.
    Assist,
    /// The full lifecycle: a verified, approved diff is delivered as a draft PR.
    Build,
}

impl Mode {
    /// Stable lowercase name.
    pub fn as_str(&self) -> &'static str {
        match self {
            Mode::Analyze => "analyze",
            Mode::Assist => "assist",
            Mode::Build => "build",
        }
    }

    /// Parses a stable lowercase name.
    pub fn parse(name: &str) -> Option<Mode> {
        match name {
            "analyze" => Some(Mode::Analyze),
            "assist" => Some(Mode::Assist),
            "build" => Some(Mode::Build),
            _ => None,
        }
    }

    /// Whether this mode may change files at all.
    pub fn writes(&self) -> bool {
        !matches!(self, Mode::Analyze)
    }

    /// Whether the change is verified independently. Analyze runs produce findings
    /// instead of a change.
    pub fn verifies(&self) -> bool {
        self.writes()
    }

    /// Whether an approved change is delivered. Assist runs stop after verification.
    pub fn delivers(&self) -> bool {
        matches!(self, Mode::Build)
    }
}

/// Code-scope rules declared at one level.
#[derive(Clone, Debug, Default)]
pub struct ScopeRules {
    /// A label for reports, such as `org`, `team:payments` or `repo:api`.
    pub level: String,
    /// Paths this level allows changes to. `None` adds no restriction at this level.
    pub writable: Option<Vec<Pattern>>,
    /// Paths this level forbids changing.
    pub protected: Vec<Pattern>,
    /// Upper limit on files changed in one run.
    pub max_changed_files: Option<u32>,
}

impl ScopeRules {
    /// Builds rules for one level from pattern strings.
    pub fn new(
        level: &str,
        writable: Option<&[&str]>,
        protected: &[&str],
        max_changed_files: Option<u32>,
    ) -> Result<ScopeRules> {
        Ok(ScopeRules {
            level: level.to_string(),
            writable: writable.map(glob::patterns).transpose()?,
            protected: glob::patterns(protected)?,
            max_changed_files,
        })
    }
}

/// The rules in force for one run, after combining every level.
#[derive(Clone, Debug)]
pub struct EffectiveScope {
    writable_layers: Vec<(String, Vec<Pattern>)>,
    protected: Vec<(String, Pattern)>,
    max_changed_files: Option<u32>,
}

/// Why a path may not be changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Denial {
    /// A protected pattern matched.
    Protected {
        /// The level that declared the pattern.
        level: String,
        /// The pattern that matched.
        pattern: String,
    },
    /// A level's writable list does not include the path.
    NotWritable {
        /// The level whose writable list excludes the path.
        level: String,
    },
    /// No level declared any writable paths, so nothing is writable.
    NothingWritable,
}

impl EffectiveScope {
    /// Combines rules from the most general level (first) to the most specific (last).
    pub fn resolve(levels: &[ScopeRules]) -> Result<EffectiveScope> {
        let mut protected = Vec::new();
        for source in ALWAYS_PROTECTED {
            protected.push(("built-in".to_string(), Pattern::new(source)?));
        }
        let mut writable_layers = Vec::new();
        let mut max_changed_files: Option<u32> = None;

        for level in levels {
            if level.level.trim().is_empty() {
                return Err(Error::InvalidPattern {
                    pattern: String::new(),
                    reason: "every rules level needs a label",
                });
            }
            for pattern in &level.protected {
                protected.push((level.level.clone(), pattern.clone()));
            }
            if let Some(writable) = &level.writable {
                writable_layers.push((level.level.clone(), writable.clone()));
            }
            if let Some(limit) = level.max_changed_files {
                max_changed_files = Some(max_changed_files.map_or(limit, |m| m.min(limit)));
            }
        }

        Ok(EffectiveScope {
            writable_layers,
            protected,
            max_changed_files,
        })
    }

    /// Why `path` may not be changed, or `None` if it may.
    ///
    /// Protected rules win over writable ones, and match whatever the letter case
    /// ([`Pattern::matches_any_case`]); writable rules match exactly, so neither can let
    /// more through. `path` must be normalized.
    pub fn denial(&self, path: &str) -> Option<Denial> {
        if let Some((level, pattern)) = self.protected.iter().find(|(_, p)| p.matches_any_case(path)) {
            return Some(Denial::Protected {
                level: level.clone(),
                pattern: pattern.as_str().to_string(),
            });
        }
        if self.writable_layers.is_empty() {
            return Some(Denial::NothingWritable);
        }
        self.writable_layers
            .iter()
            .find(|(_, patterns)| glob::first_match(patterns, path).is_none())
            .map(|(level, _)| Denial::NotWritable { level: level.clone() })
    }

    /// Why nothing that `wanted` matches may be changed, one reason for each of its patterns.
    /// Empty unless that is certain, so what is refused for it had nowhere to write.
    pub fn closed_to<'a>(&self, wanted: impl IntoIterator<Item = &'a Pattern>) -> Vec<Denial> {
        let reasons = self.closed_to_each(wanted);
        if !reasons.is_empty() {
            return reasons;
        }
        // Where one level leaves nothing, nothing is left at all.
        self.writable_layers
            .iter()
            .map(|(_, patterns)| self.closed_to_each(patterns))
            .find(|reasons| !reasons.is_empty())
            .unwrap_or_default()
    }

    fn closed_to_each<'a>(&self, wanted: impl IntoIterator<Item = &'a Pattern>) -> Vec<Denial> {
        let mut reasons = Vec::new();
        for pattern in wanted {
            match self.shuts(pattern) {
                None => return Vec::new(),
                Some(reason) if reasons.contains(&reason) => {}
                Some(reason) => reasons.push(reason),
            }
        }
        reasons
    }

    /// Why no path that `wanted` matches may be changed, if the patterns show it.
    fn shuts(&self, wanted: &Pattern) -> Option<Denial> {
        let protecting = |pattern: &Pattern| {
            let (level, kept) = self.protected.iter().find(|(_, kept)| kept.covers(pattern))?;
            Some(Denial::Protected {
                level: level.clone(),
                pattern: kept.as_str().to_string(),
            })
        };
        if let Some(reason) = protecting(wanted) {
            return Some(reason);
        }
        if self.writable_layers.is_empty() {
            return Some(Denial::NothingWritable);
        }
        self.writable_layers.iter().find_map(|(level, patterns)| {
            let near = patterns.iter().filter(|pattern| pattern.meets(wanted));
            let shut: Option<Vec<Denial>> = near.map(protecting).collect();
            let left_out = || Denial::NotWritable { level: level.clone() };
            Some(shut?.into_iter().next().unwrap_or_else(left_out))
        })
    }

    /// Whether `path` is protected at any level, whatever its letter case.
    pub fn is_protected(&self, path: &str) -> bool {
        self.protected.iter().any(|(_, p)| p.matches_any_case(path))
    }

    /// The smallest max-changed-files limit across levels.
    pub fn max_changed_files(&self) -> Option<u32> {
        self.max_changed_files
    }

    /// Protected patterns with the level that declared each.
    pub fn protected(&self) -> impl Iterator<Item = (&str, &Pattern)> {
        self.protected.iter().map(|(l, p)| (l.as_str(), p))
    }

    /// The writable patterns of each level that limits them. A path needs one from every level.
    pub fn writable(&self) -> impl Iterator<Item = &[Pattern]> {
        self.writable_layers.iter().map(|(_, patterns)| patterns.as_slice())
    }

    /// These rules with one more list of writable paths, set by `level`. It never allows more.
    pub(crate) fn narrowed(&self, level: &str, writable: Vec<Pattern>) -> EffectiveScope {
        let mut narrowed = self.clone();
        narrowed.writable_layers.push((level.to_string(), writable));
        narrowed
    }

    /// These rules with more protected paths, set by `level`. It never allows more.
    pub(crate) fn protecting(&self, level: &str, protected: &[Pattern]) -> EffectiveScope {
        let mut narrowed = self.clone();
        let more = protected.iter().map(|pattern| (level.to_string(), pattern.clone()));
        narrowed.protected.extend(more);
        narrowed
    }

    /// A stable hash of the resolved rules.
    ///
    /// Two scopes that enforce the same rules get the same fingerprint, whatever the
    /// order in which patterns were declared.
    pub fn fingerprint(&self) -> Digest {
        let mut protected: Vec<&str> = self.protected.iter().map(|(_, p)| p.as_str()).collect();
        protected.sort_unstable();
        protected.dedup();

        let mut layers: Vec<Vec<&str>> = self
            .writable_layers
            .iter()
            .map(|(_, patterns)| {
                let mut layer: Vec<&str> = patterns.iter().map(Pattern::as_str).collect();
                layer.sort_unstable();
                layer.dedup();
                layer
            })
            .collect();
        layers.sort();
        layers.dedup();

        let mut hasher = FieldHasher::new("tollgate.scope.v1");
        hasher.text(&protected.len().to_string());
        for pattern in protected {
            hasher.text(pattern);
        }
        hasher.text(&layers.len().to_string());
        for layer in layers {
            hasher.text(&layer.len().to_string());
            for pattern in layer {
                hasher.text(pattern);
            }
        }
        hasher.text(
            &self
                .max_changed_files
                .map_or_else(|| "none".to_string(), |n| n.to_string()),
        );
        hasher.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn org() -> ScopeRules {
        ScopeRules::new("org", Some(&["**"]), &[".github/**", "**/migrations/**"], Some(50)).unwrap()
    }

    fn repo() -> ScopeRules {
        ScopeRules::new("repo:api", Some(&["src/**", "docs/**"]), &["tests/**"], Some(20)).unwrap()
    }

    #[test]
    fn data_classes_are_checked_against_a_limit() {
        assert!(DataClass::Restricted.within(None));
        assert!(DataClass::Internal.within(Some(DataClass::Internal)));
        assert!(DataClass::Public.within(Some(DataClass::Internal)));
        assert!(!DataClass::Confidential.within(Some(DataClass::Internal)));
    }

    #[test]
    fn lower_levels_only_tighten() {
        let scope = EffectiveScope::resolve(&[org(), repo()]).unwrap();
        assert_eq!(scope.denial("src/lib.rs"), None);
        assert_eq!(
            scope.denial("Cargo.toml"),
            Some(Denial::NotWritable {
                level: "repo:api".into()
            })
        );
        assert!(matches!(
            scope.denial("tests/api.rs"),
            Some(Denial::Protected { level, .. }) if level == "repo:api"
        ));
        assert!(matches!(
            scope.denial("src/db/migrations/001.sql"),
            Some(Denial::Protected { level, .. }) if level == "org"
        ));
        assert_eq!(scope.max_changed_files(), Some(20));
    }

    #[test]
    fn a_repo_cannot_unprotect_or_widen() {
        let loose = ScopeRules::new("repo:loose", Some(&["**"]), &[], Some(500)).unwrap();
        let scope = EffectiveScope::resolve(&[org(), loose]).unwrap();
        assert!(scope.is_protected(".github/workflows/ci.yml"));
        assert_eq!(scope.max_changed_files(), Some(50));
    }

    #[test]
    fn built_ins_are_always_protected() {
        let open = ScopeRules::new("org", Some(&["**"]), &[], None).unwrap();
        let scope = EffectiveScope::resolve(&[open]).unwrap();
        assert!(scope.is_protected(".git/config"));
        assert!(scope.is_protected(".tollgate/rules.toml"));
    }

    #[test]
    fn fails_closed_without_writable_rules() {
        let only_protected = ScopeRules::new("org", None, &["secrets/**"], None).unwrap();
        let scope = EffectiveScope::resolve(&[only_protected]).unwrap();
        assert_eq!(scope.denial("src/lib.rs"), Some(Denial::NothingWritable));
    }

    /// What keeps every path of `wanted` shut under an organization's and a project's rules.
    fn shut(org: ScopeRules, repo: ScopeRules, wanted: &[&str]) -> Vec<Denial> {
        let scope = EffectiveScope::resolve(&[org, repo]).unwrap();
        scope.closed_to(&glob::patterns(wanted).unwrap())
    }

    #[test]
    fn says_what_keeps_every_wanted_path_shut() {
        let protected = |level: &str, pattern: &str| Denial::Protected {
            level: level.into(),
            pattern: pattern.into(),
        };
        let left_out = |level: &str| Denial::NotWritable { level: level.into() };

        assert_eq!(shut(org(), repo(), &["tests/**"]), [protected("repo:api", "tests/**")]);
        assert_eq!(shut(org(), repo(), &["monitoring/**"]), [left_out("repo:api")]);
        assert_eq!(
            shut(org(), repo(), &["monitoring/**", "Tests/unit/**", "ops/**"]),
            [left_out("repo:api"), protected("repo:api", "tests/**")]
        );
        // One that may be open is enough.
        assert_eq!(shut(org(), repo(), &["monitoring/**", "docs/runbooks/**"]), []);
        // So is one that only some of the rules' patterns reach.
        assert_eq!(shut(org(), repo(), &["**/runbooks/**"]), []);
        assert_eq!(shut(org(), repo(), &["**"]), []);

        // All that a level lets anyone write near it is protected by another.
        let api = ScopeRules::new("repo:api", Some(&["db/migrations/**"]), &[], None).unwrap();
        assert_eq!(shut(org(), api, &["db/**"]), [protected("org", "**/migrations/**")]);
        let silent = |level| ScopeRules::new(level, None, &[], None).unwrap();
        assert_eq!(
            shut(silent("org"), silent("repo:api"), &["src/**"]),
            [Denial::NothingWritable]
        );

        // A path has to match one of every level's, and these two have none in common.
        let docs = ScopeRules::new("org", Some(&["docs/**"]), &[], None).unwrap();
        let src = ScopeRules::new("repo:api", Some(&["src/**"]), &[], None).unwrap();
        assert_eq!(shut(docs, src, &["**/runbooks/**"]), [left_out("repo:api")]);
    }

    #[test]
    fn fingerprint_ignores_declaration_order() {
        let a = ScopeRules::new("org", Some(&["src/**", "docs/**"]), &["a/**", "b/**"], None).unwrap();
        let b = ScopeRules::new("org", Some(&["docs/**", "src/**"]), &["b/**", "a/**"], None).unwrap();
        let fa = EffectiveScope::resolve(&[a]).unwrap().fingerprint();
        let fb = EffectiveScope::resolve(&[b]).unwrap().fingerprint();
        assert_eq!(fa, fb);

        let c = ScopeRules::new("org", Some(&["src/**"]), &["a/**", "b/**"], None).unwrap();
        assert_ne!(fa, EffectiveScope::resolve(&[c]).unwrap().fingerprint());
    }

    #[test]
    fn names_round_trip() {
        for class in [
            DataClass::Public,
            DataClass::Internal,
            DataClass::Confidential,
            DataClass::Restricted,
        ] {
            assert_eq!(DataClass::parse(class.as_str()), Some(class));
        }
        assert!(DataClass::Public < DataClass::Restricted);
        for mode in [Mode::Analyze, Mode::Assist, Mode::Build] {
            assert_eq!(Mode::parse(mode.as_str()), Some(mode));
        }
        assert!(!Mode::Analyze.writes());
    }
}
