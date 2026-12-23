//! Error type shared by the trust core.

use std::fmt;
use std::io;

/// Errors returned by the trust core.
#[derive(Debug)]
pub enum Error {
    /// A filesystem operation failed.
    Io {
        /// The path being read or written.
        path: String,
        /// The underlying I/O error.
        source: io::Error,
    },
    /// A path pattern could not be parsed.
    InvalidPattern {
        /// The pattern as written.
        pattern: String,
        /// Why it was rejected.
        reason: &'static str,
    },
    /// A path is not a clean, repo-relative path, or names an unsupported file type.
    InvalidPath {
        /// The offending path.
        path: String,
        /// Why it was rejected.
        reason: &'static str,
    },
    /// The approver is the author of the change.
    SelfApproval,
    /// The confirmation code typed by the approver does not match the candidate.
    ConfirmationMismatch,
    /// The approval was given for a different candidate than the one being delivered.
    ApprovalMismatch {
        /// Candidate hash the approval was bound to.
        approved: String,
        /// Candidate hash recomputed at delivery time.
        current: String,
    },
    /// A journal does not verify.
    JournalBroken {
        /// Sequence number of the first event that fails.
        seq: u64,
        /// Why it fails.
        reason: &'static str,
    },
    /// An external program (`git`, `docker`) failed or gave output the core does not accept.
    Command {
        /// What was run, such as `git ls-tree`.
        command: String,
        /// What went wrong, usually from the program's error output.
        message: String,
    },
    /// A sandbox run specification is not acceptable.
    InvalidRunSpec {
        /// Why it was rejected.
        reason: String,
    },
    /// A sandbox driver refuses to run in this configuration.
    SandboxRefused {
        /// Why it refuses.
        reason: &'static str,
    },
    /// The run was asked to [`Stop`](crate::sandbox::Stop), so it was killed or never started.
    Stopped,
    /// A tree on disk does not match the manifest it must have.
    TreeMismatch {
        /// Which tree, such as `sealed tree`.
        what: &'static str,
        /// The tree hash it must have.
        expected: String,
        /// The tree hash it has.
        actual: String,
    },
    /// A change has not passed the checks needed for the next step.
    NotVerified {
        /// What is missing.
        reason: &'static str,
    },
    /// Bytes that should be a bundle are not exactly one well-formed bundle.
    InvalidBundle {
        /// Why they were refused.
        reason: &'static str,
    },
    /// Bytes that should be a tar archive of a tree are not exactly one well-formed
    /// archive.
    InvalidArchive {
        /// Why they were refused.
        reason: &'static str,
    },
    /// A review rule asks for something that can't be met as written, or reviewers'
    /// verdicts don't fit the rules.
    InvalidReview {
        /// Why it was refused.
        reason: String,
    },
    /// A rule about the pull requests changes open can't be read as written.
    InvalidRequest {
        /// Why it was refused.
        reason: String,
    },
    /// A rule about what starts by itself can't be read as written.
    InvalidAutomatic {
        /// Why it was refused.
        reason: String,
    },
    /// A rule about how many agents may share a task can't be read as written.
    InvalidTeam {
        /// Why it was refused.
        reason: String,
    },
    /// What the agents of a team made doesn't add up to one change.
    NotJoined {
        /// Why it was refused.
        reason: String,
    },
    /// A later attempt at a change that can't be one, such as one without notes.
    InvalidAttempt {
        /// Why it was refused.
        reason: &'static str,
    },
}

/// Result type used across the trust core.
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub(crate) fn io(path: impl Into<String>, source: io::Error) -> Self {
        Error::Io {
            path: path.into(),
            source,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io { path, source } => write!(f, "I/O error at {path}: {source}"),
            Error::InvalidPattern { pattern, reason } => {
                write!(f, "invalid pattern {pattern:?}: {reason}")
            }
            Error::InvalidPath { path, reason } => write!(f, "invalid path {path:?}: {reason}"),
            Error::SelfApproval => write!(f, "the author of a change cannot approve it"),
            Error::ConfirmationMismatch => {
                write!(f, "confirmation code does not match this candidate")
            }
            Error::ApprovalMismatch { approved, current } => write!(
                f,
                "approval was given for candidate {approved}, but the change is now {current}"
            ),
            Error::JournalBroken { seq, reason } => {
                write!(f, "journal broken at event {seq}: {reason}")
            }
            Error::Command { command, message } => write!(f, "{command} failed: {message}"),
            Error::InvalidRunSpec { reason } => write!(f, "invalid sandbox run: {reason}"),
            Error::SandboxRefused { reason } => write!(f, "sandbox refused to run: {reason}"),
            Error::Stopped => write!(f, "the run was stopped"),
            Error::TreeMismatch { what, expected, actual } => {
                write!(f, "{what} changed on disk: expected tree {expected}, found {actual}")
            }
            Error::NotVerified { reason } => write!(f, "not verified: {reason}"),
            Error::InvalidBundle { reason } => write!(f, "not a valid bundle: {reason}"),
            Error::InvalidReview { reason } => write!(f, "invalid review: {reason}"),
            Error::InvalidRequest { reason } => write!(f, "invalid rule for pull requests: {reason}"),
            Error::InvalidAutomatic { reason } => write!(f, "invalid rule for starting by itself: {reason}"),
            Error::InvalidTeam { reason } => write!(f, "invalid rule for teams: {reason}"),
            Error::NotJoined { reason } => write!(f, "the parts can't be joined: {reason}"),
            Error::InvalidAttempt { reason } => write!(f, "not a valid attempt: {reason}"),
            Error::InvalidArchive { reason } => write!(f, "not a valid tar archive: {reason}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
