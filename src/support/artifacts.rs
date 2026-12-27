//! How run artifacts from the trust core are stored. The core has no serialization of
//! its own, so these types mirror its values field for field and convert both ways:
//! delivery rebuilds the candidate from them, and any lossy step would break that.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use tollgate_core::audit::Audit;
use tollgate_core::hash::Digest;
use tollgate_core::proof::{Proof, Steps, Thing, Tried};
use tollgate_core::review::{Assessment, Requirement, Severity, Shortfall, Verdict};
use tollgate_core::sandbox::{Exit, ServiceUsed};
use tollgate_core::security::{Found, Point, Topic};
use tollgate_core::tree::{Change, ChangeKind, Entry, EntryKind};
use tollgate_core::verify::{self, CheckResult, Report};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredChange {
    pub path: String,
    pub kind: StoredChangeKind,
    pub before: Option<StoredEntry>,
    pub after: Option<StoredEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StoredChangeKind {
    Added,
    Modified,
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredEntry {
    /// `file`, `exec` or `link`.
    pub kind: String,
    pub digest: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredReport {
    pub seal: String,
    pub patch: String,
    pub tree: String,
    pub image: String,
    pub sandbox: String,
    pub isolated: bool,
    pub checks: Vec<StoredCheck>,
    /// The services the checks ran beside, with their images. Absent from reports made
    /// before services existed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<StoredService>,
}

/// A service a report says the checks ran beside.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredService {
    pub name: String,
    pub image: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredCheck {
    pub name: String,
    pub command: Vec<String>,
    /// `code:N`, `signal` or `timed_out`.
    pub exit: String,
    pub duration_ms: u64,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub passed: bool,
    /// The end of what a failed check printed. Absent from reports made before it was kept.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub printed: String,
}

/// Steps that show a bug, and what came out of them on the code before a change and with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredProof {
    pub seal: String,
    pub patch: String,
    pub tree: String,
    pub image: String,
    pub sandbox: String,
    pub isolated: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<StoredService>,
    pub script: String,
    pub shows: String,
    pub not_checked: String,
    pub before: StoredTry,
    /// `None` where the bug didn't show before the change, so nobody tried them with it.
    pub after: Option<StoredTry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredTry {
    /// As a check's.
    pub exit: String,
    pub duration_ms: u64,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub things: Vec<StoredThing>,
    pub left_out: usize,
    pub printed: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredThing {
    pub did: String,
    pub got: String,
    pub should: String,
    pub right: Option<bool>,
}

/// A change's risk score and what its approval needs, kept for the run page. Never read
/// back to decide anything: approval and delivery work it out again from the seal.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredAssessment {
    pub model: String,
    pub score: u32,
    /// `low`, `medium` or `high`.
    pub tier: String,
    pub factors: Vec<StoredFactor>,
    pub requirements: Vec<StoredRequirement>,
    /// What each reviewer the rules ask for said.
    #[serde(default)]
    pub reviews: Vec<StoredVerdict>,
}

/// What a post-merge audit found: the change's fate, and each file's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredAudit {
    /// `kept`, `reworked` or `reverted`.
    pub fate: String,
    pub files: Vec<StoredAuditedFile>,
    /// The branch the change merged into, and the commit of it the audit read.
    pub branch: String,
    pub tip: String,
    /// How long after the merge the audit read it.
    pub days_after_merge: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredAuditedFile {
    pub path: String,
    /// `kept`, `changed` or `undone`.
    pub fate: String,
}

impl StoredAudit {
    pub fn new(audit: &Audit, branch: &str, tip: &str, days_after_merge: i64) -> StoredAudit {
        StoredAudit {
            fate: audit.fate.as_str().to_string(),
            files: audit
                .files
                .iter()
                .map(|file| StoredAuditedFile {
                    path: file.path.clone(),
                    fate: file.fate.as_str().to_string(),
                })
                .collect(),
            branch: branch.to_string(),
            tip: tip.to_string(),
            days_after_merge,
        }
    }

    /// The paths not as the change left them.
    pub fn not_kept(&self) -> Vec<String> {
        self.files
            .iter()
            .filter(|file| file.fate != "kept")
            .map(|file| file.path.clone())
            .collect()
    }
}

/// A security list as an agent was told it or asked about it, every word of it: Tollgate's
/// lists change with its versions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredTopic {
    pub key: String,
    pub name: String,
    pub about: String,
    pub points: Vec<StoredPoint>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredPoint {
    pub key: String,
    pub title: String,
    pub detail: String,
    /// `medium`, `high` or `critical`.
    pub weight: String,
}

/// The security lists that are about one run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSecurity {
    pub lists: Vec<StoredTopic>,
    /// Why its agents were told a list, for each they were told.
    pub told: Vec<StoredFound>,
    /// What its change touches, once there is one.
    #[serde(default)]
    pub touched: Vec<StoredFound>,
}

/// Why a security list is about a run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredFound {
    /// The list's key.
    pub topic: String,
    pub how: FoundHow,
    /// The phrase that told it, where words did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub word: Option<String>,
    /// The changed file the phrase is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoundHow {
    /// The words of its task.
    Task,
    /// A person added it.
    Person,
    /// It was about the attempt before.
    Earlier,
    /// The change itself.
    Change,
}

impl From<&Topic> for StoredTopic {
    fn from(topic: &Topic) -> Self {
        StoredTopic {
            key: topic.key.clone(),
            name: topic.name.clone(),
            about: topic.about.clone(),
            points: topic
                .points
                .iter()
                .map(|point| StoredPoint {
                    key: point.key.clone(),
                    title: point.title.clone(),
                    detail: point.detail.clone(),
                    weight: point.weight.as_str().to_string(),
                })
                .collect(),
        }
    }
}

impl TryFrom<&StoredTopic> for Topic {
    type Error = Malformed;

    fn try_from(stored: &StoredTopic) -> Result<Self, Malformed> {
        let points = stored
            .points
            .iter()
            .map(|point| {
                Ok(Point {
                    key: point.key.clone(),
                    title: point.title.clone(),
                    detail: point.detail.clone(),
                    weight: Severity::parse(&point.weight).ok_or(Malformed("security point's weight"))?,
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(Topic {
            key: stored.key.clone(),
            name: stored.name.clone(),
            about: stored.about.clone(),
            points,
        })
    }
}

impl StoredFound {
    pub fn new(found: Found, how: FoundHow) -> StoredFound {
        StoredFound {
            topic: found.topic,
            how,
            word: Some(found.word),
            path: found.path,
        }
    }

    /// One that no words told.
    pub fn plain(topic: &str, how: FoundHow) -> StoredFound {
        StoredFound {
            topic: topic.to_string(),
            how,
            word: None,
            path: None,
        }
    }
}

/// One reviewer's verdict, as the trust core read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredVerdict {
    pub reviewer: String,
    pub findings: Vec<StoredFinding>,
    /// Why it gave no verdict, if it didn't.
    pub failure: Option<String>,
    pub hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredFinding {
    /// `low`, `medium`, `high` or `critical`.
    pub severity: String,
    pub path: Option<String>,
    pub line: Option<u32>,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredFactor {
    pub name: String,
    pub points: u32,
    pub reason: String,
    pub paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredRequirement {
    pub level: String,
    pub reason: String,
    pub approvals: u32,
    pub role: Option<String>,
    pub paths: Vec<String>,
    /// How many approvals count toward it, where that is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub have: Option<u32>,
}

impl From<&Assessment> for StoredAssessment {
    fn from(assessment: &Assessment) -> Self {
        StoredAssessment {
            model: assessment.model.to_string(),
            score: assessment.score,
            tier: assessment.tier().as_str().to_string(),
            factors: assessment
                .factors
                .iter()
                .map(|factor| StoredFactor {
                    name: factor.name.to_string(),
                    points: factor.points,
                    reason: factor.reason.clone(),
                    paths: factor.paths.clone(),
                })
                .collect(),
            requirements: assessment.requirements.iter().map(StoredRequirement::from).collect(),
            reviews: assessment.reviews.iter().map(StoredVerdict::from).collect(),
        }
    }
}

impl From<&Verdict> for StoredVerdict {
    fn from(verdict: &Verdict) -> Self {
        StoredVerdict {
            reviewer: verdict.reviewer().to_string(),
            findings: verdict
                .findings()
                .iter()
                .map(|finding| StoredFinding {
                    severity: finding.severity.as_str().to_string(),
                    path: finding.path.clone(),
                    line: finding.line,
                    message: finding.message.clone(),
                })
                .collect(),
            failure: verdict.failure().map(String::from),
            hash: verdict.hash().to_hex(),
        }
    }
}

impl From<&Requirement> for StoredRequirement {
    fn from(requirement: &Requirement) -> Self {
        StoredRequirement {
            level: requirement.level.clone(),
            reason: requirement.reason.clone(),
            approvals: requirement.approvals,
            role: requirement.role.clone(),
            paths: requirement.paths.clone(),
            have: None,
        }
    }
}

impl From<&Shortfall> for StoredRequirement {
    fn from(shortfall: &Shortfall) -> Self {
        StoredRequirement {
            have: Some(shortfall.have),
            ..StoredRequirement::from(&shortfall.requirement)
        }
    }
}

/// A stored artifact that no longer converts back to the value it came from.
#[derive(Debug, thiserror::Error)]
#[error("stored {0} is malformed")]
pub struct Malformed(pub &'static str);

impl From<&Change> for StoredChange {
    fn from(change: &Change) -> Self {
        StoredChange {
            path: change.path.clone(),
            kind: match change.kind {
                ChangeKind::Added => StoredChangeKind::Added,
                ChangeKind::Modified => StoredChangeKind::Modified,
                ChangeKind::Deleted => StoredChangeKind::Deleted,
            },
            before: change.before.as_ref().map(StoredEntry::from),
            after: change.after.as_ref().map(StoredEntry::from),
        }
    }
}

impl TryFrom<&StoredChange> for Change {
    type Error = Malformed;

    fn try_from(stored: &StoredChange) -> Result<Self, Malformed> {
        Ok(Change {
            path: stored.path.clone(),
            kind: match stored.kind {
                StoredChangeKind::Added => ChangeKind::Added,
                StoredChangeKind::Modified => ChangeKind::Modified,
                StoredChangeKind::Deleted => ChangeKind::Deleted,
            },
            before: stored.before.as_ref().map(Entry::try_from).transpose()?,
            after: stored.after.as_ref().map(Entry::try_from).transpose()?,
        })
    }
}

impl From<&Entry> for StoredEntry {
    fn from(entry: &Entry) -> Self {
        let kind = match entry.kind {
            EntryKind::File { executable: false } => "file",
            EntryKind::File { executable: true } => "exec",
            EntryKind::Symlink => "link",
        };
        StoredEntry {
            kind: kind.to_string(),
            digest: entry.digest.to_hex(),
            size: entry.size,
        }
    }
}

impl TryFrom<&StoredEntry> for Entry {
    type Error = Malformed;

    fn try_from(stored: &StoredEntry) -> Result<Self, Malformed> {
        let kind = match stored.kind.as_str() {
            "file" => EntryKind::File { executable: false },
            "exec" => EntryKind::File { executable: true },
            "link" => EntryKind::Symlink,
            _ => return Err(Malformed("entry kind")),
        };
        Ok(Entry {
            kind,
            digest: digest(&stored.digest, "entry digest")?,
            size: stored.size,
        })
    }
}

impl From<&Report> for StoredReport {
    fn from(report: &Report) -> Self {
        StoredReport {
            seal: report.seal.to_hex(),
            patch: report.patch.to_hex(),
            tree: report.tree.to_hex(),
            image: report.image.clone(),
            sandbox: report.sandbox.clone(),
            isolated: report.isolated,
            checks: report.checks.iter().map(StoredCheck::from).collect(),
            services: report.services.iter().map(StoredService::from).collect(),
        }
    }
}

impl TryFrom<&StoredReport> for Report {
    type Error = Malformed;

    fn try_from(stored: &StoredReport) -> Result<Self, Malformed> {
        Ok(Report {
            seal: digest(&stored.seal, "report seal")?,
            patch: digest(&stored.patch, "report patch")?,
            tree: digest(&stored.tree, "report tree")?,
            image: stored.image.clone(),
            sandbox: stored.sandbox.clone(),
            isolated: stored.isolated,
            checks: stored
                .checks
                .iter()
                .map(CheckResult::try_from)
                .collect::<Result<_, _>>()?,
            services: stored.services.iter().map(ServiceUsed::from).collect(),
        })
    }
}

impl From<&CheckResult> for StoredCheck {
    fn from(check: &CheckResult) -> Self {
        StoredCheck {
            name: check.name.clone(),
            command: check.command.clone(),
            exit: exit_code(check.exit),
            duration_ms: u64::try_from(check.duration.as_millis()).unwrap_or(u64::MAX),
            stdout: check.stdout.to_hex(),
            stderr: check.stderr.to_hex(),
            truncated: check.truncated,
            passed: check.passed(),
            printed: check.printed.clone(),
        }
    }
}

impl TryFrom<&StoredCheck> for CheckResult {
    type Error = Malformed;

    fn try_from(stored: &StoredCheck) -> Result<Self, Malformed> {
        let exit = parse_exit(&stored.exit).ok_or(Malformed("check exit"))?;
        Ok(CheckResult {
            name: stored.name.clone(),
            command: stored.command.clone(),
            exit,
            duration: Duration::from_millis(stored.duration_ms),
            stdout: digest(&stored.stdout, "check output digest")?,
            stderr: digest(&stored.stderr, "check output digest")?,
            truncated: stored.truncated,
            // A worker may have sent it, so it is cut and cleaned here again.
            printed: match exit {
                Exit::Code(0) => String::new(),
                _ => verify::printed(stored.printed.as_bytes(), b""),
            },
        })
    }
}

impl From<&ServiceUsed> for StoredService {
    fn from(service: &ServiceUsed) -> Self {
        StoredService {
            name: service.name.clone(),
            image: service.image.clone(),
        }
    }
}

impl From<&StoredService> for ServiceUsed {
    fn from(stored: &StoredService) -> Self {
        ServiceUsed {
            name: stored.name.clone(),
            image: stored.image.clone(),
        }
    }
}

impl From<&Proof> for StoredProof {
    fn from(proof: &Proof) -> Self {
        StoredProof {
            seal: proof.seal.to_hex(),
            patch: proof.patch.to_hex(),
            tree: proof.tree.to_hex(),
            image: proof.image.clone(),
            sandbox: proof.sandbox.clone(),
            isolated: proof.isolated,
            services: proof.services.iter().map(StoredService::from).collect(),
            script: proof.steps.script.clone(),
            shows: proof.steps.shows.clone(),
            not_checked: proof.steps.not_checked.clone(),
            before: StoredTry::from(&proof.before),
            after: proof.after.as_ref().map(StoredTry::from),
        }
    }
}

impl TryFrom<&StoredProof> for Proof {
    type Error = Malformed;

    fn try_from(stored: &StoredProof) -> Result<Self, Malformed> {
        Ok(Proof {
            seal: digest(&stored.seal, "proof seal")?,
            patch: digest(&stored.patch, "proof patch")?,
            tree: digest(&stored.tree, "proof tree")?,
            image: stored.image.clone(),
            sandbox: stored.sandbox.clone(),
            isolated: stored.isolated,
            services: stored.services.iter().map(ServiceUsed::from).collect(),
            steps: Steps {
                script: stored.script.clone(),
                shows: stored.shows.clone(),
                not_checked: stored.not_checked.clone(),
            },
            before: Tried::try_from(&stored.before)?,
            after: stored.after.as_ref().map(Tried::try_from).transpose()?,
        })
    }
}

impl From<&Tried> for StoredTry {
    fn from(tried: &Tried) -> Self {
        StoredTry {
            exit: exit_code(tried.exit),
            duration_ms: u64::try_from(tried.duration.as_millis()).unwrap_or(u64::MAX),
            stdout: tried.stdout.to_hex(),
            stderr: tried.stderr.to_hex(),
            truncated: tried.truncated,
            things: tried.things.iter().map(StoredThing::from).collect(),
            left_out: tried.left_out,
            printed: tried.printed.clone(),
        }
    }
}

impl TryFrom<&StoredTry> for Tried {
    type Error = Malformed;

    fn try_from(stored: &StoredTry) -> Result<Self, Malformed> {
        Ok(Tried {
            exit: parse_exit(&stored.exit).ok_or(Malformed("proof exit"))?,
            duration: Duration::from_millis(stored.duration_ms),
            stdout: digest(&stored.stdout, "proof output digest")?,
            stderr: digest(&stored.stderr, "proof output digest")?,
            truncated: stored.truncated,
            things: stored.things.iter().map(Thing::from).collect(),
            left_out: stored.left_out,
            printed: stored.printed.clone(),
        })
    }
}

impl From<&Thing> for StoredThing {
    fn from(thing: &Thing) -> Self {
        StoredThing {
            did: thing.did.clone(),
            got: thing.got.clone(),
            should: thing.should.clone(),
            right: thing.right,
        }
    }
}

impl From<&StoredThing> for Thing {
    fn from(stored: &StoredThing) -> Self {
        Thing {
            did: stored.did.clone(),
            got: stored.got.clone(),
            should: stored.should.clone(),
            right: stored.right,
        }
    }
}

/// An exit as it is stored: `code:N`, `signal`, `timed_out` or `stopped`.
pub fn exit_code(exit: Exit) -> String {
    match exit {
        Exit::Code(code) => format!("code:{code}"),
        Exit::Signal => "signal".to_string(),
        Exit::TimedOut => "timed_out".to_string(),
        Exit::Stopped => "stopped".to_string(),
    }
}

/// Reads an exit as [`exit_code`] stores it.
pub fn parse_exit(stored: &str) -> Option<Exit> {
    match stored {
        "signal" => Some(Exit::Signal),
        "timed_out" => Some(Exit::TimedOut),
        "stopped" => Some(Exit::Stopped),
        other => other.strip_prefix("code:")?.parse().ok().map(Exit::Code),
    }
}

pub fn digest(hex: &str, what: &'static str) -> Result<Digest, Malformed> {
    Digest::from_hex(hex).ok_or(Malformed(what))
}

#[cfg(test)]
mod tests {
    use tollgate_core::hash::sha256;
    use tollgate_core::proof::Verdict;

    use super::*;

    #[test]
    fn reports_survive_storage_with_the_same_hash() {
        let report = Report {
            seal: sha256(b"seal"),
            patch: sha256(b"patch"),
            tree: sha256(b"tree"),
            image: "busybox@sha256:00".into(),
            sandbox: "docker".into(),
            isolated: true,
            checks: vec![
                CheckResult {
                    name: "tests".into(),
                    command: vec!["sh".into(), "-c".into(), "true".into()],
                    exit: Exit::Code(-1),
                    duration: Duration::from_millis(1234),
                    stdout: sha256(b"out"),
                    stderr: sha256(b"err"),
                    truncated: true,
                    printed: "out\nerr".into(),
                },
                CheckResult {
                    name: "lint".into(),
                    command: vec!["lint".into()],
                    exit: Exit::TimedOut,
                    duration: Duration::from_millis(1),
                    stdout: sha256(b""),
                    stderr: sha256(b""),
                    truncated: false,
                    printed: String::new(),
                },
            ],
            services: Vec::new(),
        };
        let json = serde_json::to_string(&StoredReport::from(&report)).unwrap();
        assert!(
            !json.contains("services"),
            "reports without services are stored as before"
        );
        let stored: StoredReport = serde_json::from_str(&json).unwrap();
        assert_eq!(Report::try_from(&stored).unwrap().hash(), report.hash());

        let beside = Report {
            services: vec![ServiceUsed {
                name: "postgres".into(),
                image: "postgres@sha256:00".into(),
            }],
            ..report
        };
        let json = serde_json::to_string(&StoredReport::from(&beside)).unwrap();
        let stored: StoredReport = serde_json::from_str(&json).unwrap();
        assert_eq!(Report::try_from(&stored).unwrap(), beside);
    }

    #[test]
    fn proofs_survive_storage_with_the_same_verdict() {
        let tried = |code: i32, right: bool| Tried {
            exit: Exit::Code(code),
            duration: Duration::from_millis(1234),
            stdout: sha256(b"out"),
            stderr: sha256(b"err"),
            truncated: false,
            things: vec![Thing {
                did: "added 3 and 2".into(),
                got: "1".into(),
                should: "5".into(),
                right: Some(right),
            }],
            left_out: 0,
            printed: "DID: added 3 and 2".into(),
        };
        let proof = Proof {
            seal: sha256(b"seal"),
            patch: sha256(b"patch"),
            tree: sha256(b"tree"),
            image: "busybox@sha256:00".into(),
            sandbox: "docker".into(),
            isolated: true,
            services: vec![ServiceUsed {
                name: "postgres".into(),
                image: "postgres@sha256:00".into(),
            }],
            steps: Steps {
                script: "exit 20".into(),
                shows: "Adding takes away.".into(),
                not_checked: "Nothing.".into(),
            },
            before: tried(20, false),
            after: Some(tried(0, true)),
        };
        assert_eq!(proof.verdict(), Verdict::Gone);
        let cut = Tried {
            truncated: true,
            left_out: 2,
            ..tried(0, true)
        };
        for after in [Some(tried(0, true)), Some(cut), None] {
            let proof = Proof { after, ..proof.clone() };
            let json = serde_json::to_string(&StoredProof::from(&proof)).unwrap();
            let stored: StoredProof = serde_json::from_str(&json).unwrap();
            let read = Proof::try_from(&stored).unwrap();
            assert_eq!((&read, read.hash()), (&proof, proof.hash()));
        }
    }

    #[test]
    fn changes_survive_storage() {
        let change = Change {
            path: "src/lib.rs".into(),
            kind: ChangeKind::Modified,
            before: Some(Entry {
                kind: EntryKind::File { executable: false },
                digest: sha256(b"a"),
                size: 1,
            }),
            after: Some(Entry {
                kind: EntryKind::File { executable: true },
                digest: sha256(b"b"),
                size: 2,
            }),
        };
        assert_eq!(Change::try_from(&StoredChange::from(&change)).unwrap(), change);
    }
}
