//! The review gate: how many people must approve a change, and who.
//!
//! Requirements come from two places, both decided here from the verified change and
//! the rules, never from anything the agent says about its work:
//!
//! - **The rules name them.** Every change needs some number of approvals (one unless a
//!   level says more), and a change to named paths needs more, or one from a role.
//! - **The risk score adds one.** [`Review::assess`] scores the change from what it
//!   touches, and every point comes with its reason and the paths behind it. A level
//!   with a high-risk threshold adds its requirement when the score reaches it.
//!
//! Every level's requirements apply together, so a level can add a requirement or ask
//! for more approvals, never loosen another level's. Approvals count once per person,
//! and a role requirement counts only people who hold the role ([`Assessment::shortfalls`]).

use std::collections::{BTreeMap, BTreeSet};

use crate::glob::{self, Pattern};
use crate::patch::Patch;
use crate::tree::{Change, ChangeKind, EntryKind, Manifest};
use crate::{Error, Result};

/// The name and version of the scoring below. A change of weights is a new model.
pub const RISK_MODEL: &str = "tollgate.risk.v1";

/// The most approvals a rule may ask for.
pub const MAX_APPROVALS: u32 = 10;

/// Where the medium band starts.
pub const MEDIUM_RISK: u32 = 20;

/// Where the high band starts, and the high-risk threshold when a rule names none.
pub const HIGH_RISK: u32 = 50;

/// More approvals, or one from a role, for changes to some paths.
#[derive(Clone, Debug)]
pub struct PathRule {
    patterns: Vec<Pattern>,
    approvals: u32,
    role: Option<String>,
}

impl PathRule {
    /// Changes to any path `paths` match need `approvals` approvals, from people with
    /// `role` if one is named.
    pub fn new(paths: &[&str], approvals: u32, role: Option<&str>) -> Result<PathRule> {
        if paths.is_empty() {
            return invalid("a path rule names no paths");
        }
        Ok(PathRule {
            patterns: glob::patterns(paths)?,
            approvals: approvals_in_range(approvals)?,
            role: role.map(role_label).transpose()?,
        })
    }
}

/// What a level asks of a change whose risk score reaches its threshold.
#[derive(Clone, Debug)]
pub struct HighRisk {
    score: u32,
    approvals: u32,
    role: Option<String>,
}

impl HighRisk {
    /// A change scoring `score` or more ([`HIGH_RISK`] if none is named) needs
    /// `approvals` approvals, from people with `role` if one is named.
    pub fn new(score: Option<u32>, approvals: u32, role: Option<&str>) -> Result<HighRisk> {
        let score = score.unwrap_or(HIGH_RISK);
        if score == 0 {
            return invalid("a high-risk threshold of 0 would call every change high risk");
        }
        Ok(HighRisk {
            score,
            approvals: approvals_in_range(approvals)?,
            role: role.map(role_label).transpose()?,
        })
    }

    /// The threshold.
    pub fn score(&self) -> u32 {
        self.score
    }
}

/// One level's review rules.
#[derive(Clone, Debug)]
pub struct ReviewRules {
    level: String,
    approvals: Option<u32>,
    sensitive: Vec<Pattern>,
    require: Vec<PathRule>,
    high_risk: Option<HighRisk>,
}

impl ReviewRules {
    /// No review rules yet for the level labelled `level`, such as `org` or `repo:api`.
    pub fn new(level: &str) -> ReviewRules {
        ReviewRules {
            level: level.to_string(),
            approvals: None,
            sensitive: Vec::new(),
            require: Vec::new(),
            high_risk: None,
        }
    }

    /// Every change needs at least `approvals` approvals.
    pub fn approvals(mut self, approvals: u32) -> Result<ReviewRules> {
        self.approvals = Some(approvals_in_range(approvals)?);
        Ok(self)
    }

    /// Changes to paths `paths` match add to the risk score.
    pub fn sensitive(mut self, paths: &[&str]) -> Result<ReviewRules> {
        self.sensitive.extend(glob::patterns(paths)?);
        Ok(self)
    }

    /// Adds a path rule.
    pub fn require(mut self, rule: PathRule) -> ReviewRules {
        self.require.push(rule);
        self
    }

    /// Sets what a high-risk change needs at this level.
    pub fn high_risk(mut self, rule: HighRisk) -> ReviewRules {
        self.high_risk = Some(rule);
        self
    }
}

/// The review rules of every level, most general first.
#[derive(Clone, Debug, Default)]
pub struct Review {
    levels: Vec<ReviewRules>,
}

impl Review {
    /// Combines the levels. They don't conflict: each one's requirements all apply.
    pub fn resolve(levels: Vec<ReviewRules>) -> Review {
        Review { levels }
    }

    /// Scores a change and says what its approval needs.
    ///
    /// `changes` must be exactly the difference between `seal` and the tree the patch
    /// was verified to produce, as [`Manifest::diff`] gives it, or this refuses: a stored
    /// change list is checked, not trusted. `checks` is how many checks the rules
    /// require.
    pub fn assess(&self, seal: &Manifest, changes: &[Change], patch: &Patch, checks: usize) -> Result<Assessment> {
        let after = seal.apply(changes);
        if after.tree_hash() != patch.tree() || seal.diff(&after) != changes {
            return Err(Error::TreeMismatch {
                what: "reviewed change",
                expected: patch.tree().to_hex(),
                actual: after.tree_hash().to_hex(),
            });
        }
        let factors = self.factors(changes, patch, checks);
        let score = factors.iter().map(|factor| factor.points).sum();
        let requirements = self.requirements(changes, score);
        Ok(Assessment {
            model: RISK_MODEL,
            score,
            factors,
            requirements,
        })
    }

    fn factors(&self, changes: &[Change], patch: &Patch, checks: usize) -> Vec<Factor> {
        let paths = |keep: &dyn Fn(&Change) -> bool| -> Vec<String> {
            changes.iter().filter(|c| keep(c)).map(|c| c.path.clone()).collect()
        };
        let deleted = paths(&|c| c.kind == ChangeKind::Deleted);
        let sensitive = paths(&|c| {
            self.levels
                .iter()
                .flat_map(|level| &level.sensitive)
                .any(|pattern| pattern.matches_any_case(&c.path))
        });
        let dependencies = paths(&|c| is_dependency(&c.path));
        let build = paths(&|c| is_build(&c.path));
        let tests_deleted = paths(&|c| c.kind == ChangeKind::Deleted && is_test(&c.path));
        let tests_changed = paths(&|c| c.kind == ChangeKind::Modified && is_test(&c.path));
        let executable = paths(&|c| {
            let exec = |entry: Option<_>| matches!(entry, Some(EntryKind::File { executable: true }));
            exec(c.after.map(|e| e.kind)) && !exec(c.before.map(|e| e.kind))
        });
        let size = patch.bytes().len();

        let mut factors = Vec::new();
        let mut add = |name, points: u32, reason: String, paths: Vec<String>| {
            if points > 0 {
                factors.push(Factor {
                    name,
                    points,
                    reason,
                    paths,
                });
            }
        };
        let n = changes.len();
        add(
            "files",
            per(n, 2, 20),
            format!("Changes {}.", count(n, "file")),
            Vec::new(),
        );
        add(
            "deletions",
            per(deleted.len(), 3, 15),
            format!("Deletes {}.", count(deleted.len(), "file")),
            deleted,
        );
        add(
            "sensitive",
            per(sensitive.len(), 10, 30),
            format!("Changes {} the rules call sensitive.", count(sensitive.len(), "path")),
            sensitive,
        );
        add(
            "dependencies",
            if dependencies.is_empty() { 0 } else { 10 },
            "Changes what the code depends on.".into(),
            dependencies,
        );
        add(
            "build",
            if build.is_empty() { 0 } else { 15 },
            "Changes how the code is built, tested or deployed.".into(),
            build,
        );
        add(
            "tests_deleted",
            per(tests_deleted.len(), 10, 20),
            format!("Deletes {}.", count(tests_deleted.len(), "test file")),
            tests_deleted,
        );
        add(
            "tests_changed",
            per(tests_changed.len(), 3, 15),
            format!("Changes {}.", count(tests_changed.len(), "test file")),
            tests_changed,
        );
        add(
            "executable",
            per(executable.len(), 5, 15),
            format!("Makes {} executable.", count(executable.len(), "file")),
            executable,
        );
        let (points, reason) = match size {
            s if s >= 1024 * 1024 => (20, format!("The patch is {} KiB, too long to read closely.", s / 1024)),
            s if s >= 100 * 1024 => (10, format!("The patch is {} KiB.", s / 1024)),
            _ => (0, String::new()),
        };
        add("size", points, reason, Vec::new());
        add(
            "unchecked",
            if checks == 0 { 15 } else { 0 },
            "The rules require no checks, so only people check this change.".into(),
            Vec::new(),
        );
        factors
    }

    fn requirements(&self, changes: &[Change], score: u32) -> Vec<Requirement> {
        let baseline = self
            .levels
            .iter()
            .filter_map(|level| level.approvals.map(|approvals| (level.level.as_str(), approvals)))
            .fold(("default", 1), |most, (level, approvals)| {
                if approvals > most.1 { (level, approvals) } else { most }
            });
        let mut requirements = vec![Requirement {
            level: baseline.0.to_string(),
            reason: "every change".into(),
            approvals: baseline.1,
            role: None,
            paths: Vec::new(),
        }];
        for level in &self.levels {
            for rule in &level.require {
                let paths: Vec<String> = changes
                    .iter()
                    .filter(|c| rule.patterns.iter().any(|p| p.matches_any_case(&c.path)))
                    .map(|c| c.path.clone())
                    .collect();
                if !paths.is_empty() {
                    let patterns: Vec<&str> = rule.patterns.iter().map(Pattern::as_str).collect();
                    requirements.push(Requirement {
                        level: level.level.clone(),
                        reason: format!("changes to {}", patterns.join(", ")),
                        approvals: rule.approvals,
                        role: rule.role.clone(),
                        paths,
                    });
                }
            }
        }
        for level in &self.levels {
            if let Some(high) = level.high_risk.as_ref().filter(|high| score >= high.score) {
                requirements.push(Requirement {
                    level: level.level.clone(),
                    reason: format!("a risk score of {score}, at or above {}", high.score),
                    approvals: high.approvals,
                    role: high.role.clone(),
                    paths: Vec::new(),
                });
            }
        }
        requirements
    }
}

/// A change's risk score, its reasons and the approvals it needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assessment {
    /// The scoring used ([`RISK_MODEL`]).
    pub model: &'static str,
    /// The sum of the factors' points.
    pub score: u32,
    /// Why the change scored what it did, in a fixed order.
    pub factors: Vec<Factor>,
    /// What its approval needs, every change's requirement first.
    pub requirements: Vec<Requirement>,
}

impl Assessment {
    /// The band the score falls in.
    pub fn tier(&self) -> Tier {
        match self.score {
            s if s >= HIGH_RISK => Tier::High,
            s if s >= MEDIUM_RISK => Tier::Medium,
            _ => Tier::Low,
        }
    }

    /// The requirements `approvers` don't meet yet, each with how many count toward it.
    /// A person counts once however often they appear, and only toward a role
    /// requirement whose role they hold.
    pub fn shortfalls(&self, approvers: &[Approver]) -> Vec<Shortfall> {
        let mut people: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for approver in approvers {
            let id = approver.id.trim();
            if !id.is_empty() {
                people
                    .entry(id)
                    .or_default()
                    .extend(approver.roles.iter().map(String::as_str));
            }
        }
        self.requirements
            .iter()
            .filter_map(|requirement| {
                let have = people
                    .values()
                    .filter(|roles| requirement.role.as_deref().is_none_or(|role| roles.contains(role)))
                    .count();
                let have = u32::try_from(have).unwrap_or(u32::MAX);
                (have < requirement.approvals).then(|| Shortfall {
                    requirement: requirement.clone(),
                    have,
                })
            })
            .collect()
    }

    /// Whether `approvers` meet every requirement.
    pub fn met(&self, approvers: &[Approver]) -> bool {
        self.shortfalls(approvers).is_empty()
    }
}

/// One reason a change scored what it did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Factor {
    /// A stable name, such as `deletions`.
    pub name: &'static str,
    /// Points it adds.
    pub points: u32,
    /// Why, in a sentence.
    pub reason: String,
    /// The changed paths behind it, if it is about particular paths.
    pub paths: Vec<String>,
}

/// The band a risk score falls in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Below [`MEDIUM_RISK`].
    Low,
    /// From [`MEDIUM_RISK`] up to [`HIGH_RISK`].
    Medium,
    /// [`HIGH_RISK`] or more.
    High,
}

impl Tier {
    /// `low`, `medium` or `high`.
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Low => "low",
            Tier::Medium => "medium",
            Tier::High => "high",
        }
    }
}

/// Approvals a change needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Requirement {
    /// The level that asks for them, or `default` for the one approval every change needs.
    pub level: String,
    /// What brings it on, such as `changes to migrations/**`.
    pub reason: String,
    /// How many people must approve.
    pub approvals: u32,
    /// The role they must hold, if any.
    pub role: Option<String>,
    /// The changed paths that brought it on, for a path rule.
    pub paths: Vec<String>,
}

/// Someone who approved the change, with the roles they hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approver {
    /// Who, such as `user:7`.
    pub id: String,
    /// Their roles, such as `chief_engineer`.
    pub roles: Vec<String>,
}

/// A requirement not met yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortfall {
    /// The requirement.
    pub requirement: Requirement,
    /// How many approvals count toward it so far.
    pub have: u32,
}

fn invalid<T>(reason: &str) -> Result<T> {
    Err(Error::InvalidReview { reason: reason.into() })
}

fn approvals_in_range(approvals: u32) -> Result<u32> {
    if (1..=MAX_APPROVALS).contains(&approvals) {
        Ok(approvals)
    } else {
        Err(Error::InvalidReview {
            reason: format!("{approvals} approvals: a rule asks for 1 to {MAX_APPROVALS}"),
        })
    }
}

fn role_label(role: &str) -> Result<String> {
    let valid = role.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && role.len() <= 32
        && role.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
    if valid {
        Ok(role.to_string())
    } else {
        Err(Error::InvalidReview {
            reason: format!("{role:?} is not a role name such as chief_engineer"),
        })
    }
}

/// `each` points for every one of `n`, at most `most`.
fn per(n: usize, each: u32, most: u32) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX).saturating_mul(each).min(most)
}

fn count(n: usize, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Manifests and lock files that say what the code depends on.
fn is_dependency(path: &str) -> bool {
    const NAMES: &[&str] = &[
        "Cargo.toml",
        "Cargo.lock",
        "package.json",
        "package-lock.json",
        "npm-shrinkwrap.json",
        "yarn.lock",
        "pnpm-lock.yaml",
        "bun.lock",
        "bun.lockb",
        "deno.json",
        "deno.lock",
        "go.mod",
        "go.sum",
        "requirements.txt",
        "Pipfile",
        "Pipfile.lock",
        "poetry.lock",
        "pyproject.toml",
        "uv.lock",
        "setup.py",
        "setup.cfg",
        "Gemfile",
        "Gemfile.lock",
        "composer.json",
        "composer.lock",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "settings.gradle",
        "settings.gradle.kts",
        "gradle.lockfile",
        "mix.exs",
        "mix.lock",
        "Package.swift",
        "Package.resolved",
        "Podfile",
        "Podfile.lock",
        "packages.lock.json",
        "Directory.Packages.props",
        "pubspec.yaml",
        "pubspec.lock",
        "flake.nix",
        "flake.lock",
    ];
    let name = name(path);
    NAMES.contains(&name)
        || name.ends_with(".gemspec")
        || name.ends_with(".csproj")
        || (name.starts_with("requirements") && name.ends_with(".txt"))
}

/// Files that say how the code is built, tested or deployed.
fn is_build(path: &str) -> bool {
    const NAMES: &[&str] = &[
        "dockerfile",
        "containerfile",
        "makefile",
        "justfile",
        "jenkinsfile",
        "build.rs",
        ".gitlab-ci.yml",
        "azure-pipelines.yml",
        "bitbucket-pipelines.yml",
        "docker-compose.yml",
        "docker-compose.yaml",
        "compose.yml",
        "compose.yaml",
        "procfile",
    ];
    const DIRECTORIES: &[&str] = &[
        ".github/workflows/",
        ".github/actions/",
        ".circleci/",
        ".buildkite/",
        ".gitlab/",
    ];
    let lower = path.to_ascii_lowercase();
    let name = name(&lower);
    NAMES.contains(&name)
        || name.ends_with(".dockerfile")
        || name.starts_with("dockerfile.")
        || [".tf", ".tfvars", ".hcl"].iter().any(|ext| name.ends_with(ext))
        || DIRECTORIES.iter().any(|dir| lower.starts_with(dir))
}

/// Test files, by the names test runners look for.
fn is_test(path: &str) -> bool {
    const DIRECTORIES: &[&str] = &["test", "tests", "spec", "specs", "__tests__"];
    let segments: Vec<&str> = path.split('/').collect();
    let (file, directories) = segments.split_last().expect("split always yields a segment");
    if directories
        .iter()
        .any(|segment| DIRECTORIES.contains(&segment.to_ascii_lowercase().as_str()))
    {
        return true;
    }
    let stem = file.split('.').next().unwrap_or(file);
    let lower = file.to_ascii_lowercase();
    lower.starts_with("test_")
        || lower.contains(".test.")
        || lower.contains(".spec.")
        || stem.ends_with("_test")
        || stem.ends_with("_spec")
        || stem.ends_with("Test")
        || stem.ends_with("Tests")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_recognized_by_what_they_do() {
        for path in [
            "Cargo.lock",
            "web/package.json",
            "api/requirements-dev.txt",
            "app.gemspec",
            "src/App.csproj",
        ] {
            assert!(is_dependency(path), "{path}");
        }
        for path in ["src/cargo.rs", "docs/package.md", "requirements.md"] {
            assert!(!is_dependency(path), "{path}");
        }
        for path in [
            ".github/workflows/ci.yml",
            "Dockerfile",
            "deploy/api.Dockerfile",
            "infra/main.tf",
            "build.rs",
            "Makefile",
        ] {
            assert!(is_build(path), "{path}");
        }
        for path in ["src/build.rs.md", "docs/github/workflows.md", "src/docker.rs"] {
            assert!(!is_build(path), "{path}");
        }
        for path in [
            "tests/add.rs",
            "src/__tests__/a.js",
            "lib_test.go",
            "test_models.py",
            "Button.test.tsx",
            "FooTest.java",
            "user_spec.rb",
        ] {
            assert!(is_test(path), "{path}");
        }
        for path in ["src/latest.rs", "src/contest.rs", "src/testing.rs", "tests"] {
            assert!(!is_test(path), "{path}");
        }
    }
}
