//! Binding an approval to the exact change that was reviewed.
//!
//! A [`Candidate`] is everything a human is asked to approve: the sealed source, the
//! patch, the verification results, the rules in force, who or what produced it and,
//! where the rules ask for reviewers, their verdicts, and for a change sent back to its
//! agent, which attempt it is and the notes it answers.
//! Its hash is what the approval is bound to. At delivery time the candidate is
//! rebuilt from the stored artifacts; if a single byte of the patch, the checks or the
//! rules differs, [`Approval::check`] fails and nothing is delivered.

use crate::hash::{Digest, FieldHasher, sha256};
use crate::patch::Patch;
use crate::seal::Seal;
use crate::verify::Report;
use crate::{Error, Result};

/// Everything an approver signs off on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Commit the source was sealed from.
    pub base_commit: String,
    /// Tree hash of the sealed source (see `tree::Manifest::tree_hash`).
    pub seal: Digest,
    /// SHA-256 of the patch bytes that will be delivered.
    pub patch: Digest,
    /// Hash of the independent verification report.
    pub verification: Digest,
    /// Fingerprint of the rules the run used (see `rules::EffectiveScope::fingerprint`).
    pub rules: Digest,
    /// The agent that wrote the change, with its version or image digest.
    pub agent: String,
    /// The person or service that requested the run, such as `user:42`.
    pub requested_by: String,
    /// The digest of the reviewers' verdicts (`review::Assessment::verdicts`), when the
    /// rules ask for reviewers.
    pub reviews: Option<Digest>,
    /// Which later attempt this is, when an earlier one was sent back or failed its checks.
    pub attempt: Option<Attempt>,
}

/// A later attempt at a change someone sent back to its agent, or whose required checks
/// failed: its number, what it was told and what it answers. Bound in the candidate, so no
/// approval of an earlier attempt applies to it, even when the patch is the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    /// 2 for the first attempt after one was sent back, and so on.
    pub number: u32,
    /// SHA-256 of the notes the attempt answers, or for one after failed checks, the digest
    /// of everything it was told.
    pub notes: Digest,
    /// The hash of the candidate that was sent back, or the digest of the attempt whose
    /// checks failed.
    pub previous: Digest,
}

impl Attempt {
    /// The attempt numbered `number` that answers `notes`, written about the candidate
    /// hashed `previous`. Refuses a first attempt, which answers no notes, and blank notes.
    pub fn after(previous: Digest, number: u32, notes: &str) -> Result<Attempt> {
        if number < 2 {
            return Err(Error::InvalidAttempt {
                reason: "only a change sent back has a later attempt, numbered from 2",
            });
        }
        if notes.trim().is_empty() {
            return Err(Error::InvalidAttempt {
                reason: "a change is sent back with notes saying what to change",
            });
        }
        Ok(Attempt {
            number,
            notes: sha256(notes.as_bytes()),
            previous,
        })
    }

    /// The attempt numbered `number` after one whose required checks failed with the report
    /// hashed `report`. `failed` is what its agent was told about them, and `notes` the
    /// reviewer's notes an earlier attempt was sent back with, which still hold. Its digests
    /// have domains of their own, so it can't pass for the answer to a candidate.
    pub fn after_failed_checks(report: Digest, number: u32, notes: Option<&str>, failed: &str) -> Result<Attempt> {
        if number < 2 {
            return Err(Error::InvalidAttempt {
                reason: "only a change whose checks failed has a later attempt, numbered from 2",
            });
        }
        if failed.trim().is_empty() {
            return Err(Error::InvalidAttempt {
                reason: "another attempt is told which checks failed",
            });
        }
        let mut told = FieldHasher::new("tollgate.failed-checks.v1");
        told.text(if notes.is_some() { "with notes" } else { "without notes" })
            .text(notes.unwrap_or_default())
            .text(failed);
        let mut previous = FieldHasher::new("tollgate.failed-attempt.v1");
        previous.digest(&report);
        Ok(Attempt {
            number,
            notes: told.finish(),
            previous: previous.finish(),
        })
    }

    /// The attempt numbered `number` after the candidate hashed `delivered` went out and its
    /// pull request was answered: with comments the team wrote, in `notes`, with checks that
    /// failed, in `failed`, or with both. Its digests have domains of their own.
    pub fn after_delivery(
        delivered: Digest,
        number: u32,
        notes: Option<&str>,
        failed: Option<&str>,
    ) -> Result<Attempt> {
        if number < 2 {
            return Err(Error::InvalidAttempt {
                reason: "only a delivered change has a later attempt, numbered from 2",
            });
        }
        let says = |text: Option<&str>| text.is_some_and(|text| !text.trim().is_empty());
        if !says(notes) && !says(failed) {
            return Err(Error::InvalidAttempt {
                reason: "another attempt is told what its pull request was answered with",
            });
        }
        let mut told = FieldHasher::new("tollgate.request-answer.v1");
        for (given, absent, text) in [("notes", "no notes", notes), ("failed", "none failed", failed)] {
            told.text(if text.is_some() { given } else { absent })
                .text(text.unwrap_or_default());
        }
        let mut previous = FieldHasher::new("tollgate.delivered-attempt.v1");
        previous.digest(&delivered);
        Ok(Attempt {
            number,
            notes: told.finish(),
            previous: previous.finish(),
        })
    }
}

impl Candidate {
    /// Builds the candidate for a verified patch.
    ///
    /// Refuses unless verification passed, ran in an isolated sandbox, and covered this
    /// exact seal, patch and resulting tree. `rules` is the run's rule fingerprint (see
    /// `verify::rules_fingerprint`).
    pub fn assemble(
        seal: &Seal,
        patch: &Patch,
        report: &Report,
        rules: Digest,
        agent: &str,
        requested_by: &str,
    ) -> Result<Candidate> {
        if !report.passed() {
            return Err(Error::NotVerified {
                reason: "verification did not pass",
            });
        }
        if !report.isolated {
            return Err(Error::NotVerified {
                reason: "verification did not run in an isolated sandbox",
            });
        }
        if report.seal != seal.tree_hash() || report.patch != patch.digest() || report.tree != patch.tree() {
            return Err(Error::NotVerified {
                reason: "the verification report is for a different seal or patch",
            });
        }
        Ok(Candidate {
            base_commit: seal.base_commit.clone(),
            seal: seal.tree_hash(),
            patch: patch.digest(),
            verification: report.hash(),
            rules,
            agent: agent.to_string(),
            requested_by: requested_by.to_string(),
            reviews: None,
            attempt: None,
        })
    }

    /// The same candidate, with the reviewers' verdicts it was shown with.
    pub fn reviewed(self, reviews: Option<Digest>) -> Candidate {
        Candidate { reviews, ..self }
    }

    /// The same candidate, as the later attempt `attempt`, or a first attempt for `None`.
    pub fn attempted(self, attempt: Option<Attempt>) -> Candidate {
        Candidate { attempt, ..self }
    }

    /// The hash every approval is bound to. A first attempt without reviewers hashes as
    /// candidates always have, and one with them binds their verdicts too. A later
    /// attempt is a third version that also binds its number, its notes and the
    /// candidate it answers.
    pub fn hash(&self) -> Digest {
        if let Some(attempt) = &self.attempt {
            let mut hasher = FieldHasher::new("tollgate.candidate.v3");
            hasher
                .text(&self.base_commit)
                .digest(&self.seal)
                .digest(&self.patch)
                .digest(&self.verification)
                .digest(&self.rules)
                .text(&self.agent)
                .text(&self.requested_by)
                .field(self.reviews.as_ref().map_or(&[][..], |reviews| &reviews.0[..]))
                .text(&attempt.number.to_string())
                .digest(&attempt.notes)
                .digest(&attempt.previous);
            return hasher.finish();
        }
        let domain = match self.reviews {
            None => "tollgate.candidate.v1",
            Some(_) => "tollgate.candidate.v2",
        };
        let mut hasher = FieldHasher::new(domain);
        hasher
            .text(&self.base_commit)
            .digest(&self.seal)
            .digest(&self.patch)
            .digest(&self.verification)
            .digest(&self.rules)
            .text(&self.agent)
            .text(&self.requested_by);
        if let Some(reviews) = &self.reviews {
            hasher.digest(reviews);
        }
        hasher.finish()
    }

    /// A short code the approver types to confirm which change they are approving,
    /// such as `3fa9-0c1e`. Typing it rules out approving a stale page by reflex.
    pub fn confirmation_code(&self) -> String {
        let hex = self.hash().to_hex();
        format!("{}-{}", &hex[..4], &hex[4..8])
    }
}

/// Who may approve, beyond the rule that an agent never approves its own change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ApprovalPolicy {
    /// Whether the person who requested the run may approve its result.
    ///
    /// Teams that need strict separation of duties (for example for SOC 2 change
    /// management) turn this off so a second person must approve.
    pub requester_may_approve: bool,
}

impl ApprovalPolicy {
    /// Whether `approver` may approve a change requested by `requested_by` and made by
    /// `agent`, before any code is typed. [`Approval::grant`] applies the same check.
    pub fn permits(&self, approver: &str, requested_by: &str, agent: &str) -> Result<()> {
        let approver = approver.trim();
        if approver.is_empty() || approver == agent.trim() {
            return Err(Error::SelfApproval);
        }
        if approver == requested_by.trim() && !self.requester_may_approve {
            return Err(Error::SelfApproval);
        }
        Ok(())
    }
}

/// A human approval bound to one candidate hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Approval {
    /// The candidate hash that was approved.
    pub candidate: Digest,
    /// Who approved, such as `user:7`.
    pub approver: String,
    /// When, in seconds since the Unix epoch.
    pub approved_at: u64,
}

impl Approval {
    /// Records an approval after checking who is approving and the typed confirmation code.
    pub fn grant(
        candidate: &Candidate,
        approver: &str,
        typed_code: &str,
        approved_at: u64,
        policy: ApprovalPolicy,
    ) -> Result<Approval> {
        policy.permits(approver, &candidate.requested_by, &candidate.agent)?;
        let approver = approver.trim();
        if normalize_code(typed_code) != normalize_code(&candidate.confirmation_code()) {
            return Err(Error::ConfirmationMismatch);
        }
        Ok(Approval {
            candidate: candidate.hash(),
            approver: approver.to_string(),
            approved_at,
        })
    }

    /// Confirms the approval still applies to `current`, rebuilt from stored artifacts.
    pub fn check(&self, current: &Candidate) -> Result<()> {
        let now = current.hash();
        if now == self.candidate {
            Ok(())
        } else {
            Err(Error::ApprovalMismatch {
                approved: self.candidate.to_hex(),
                current: now.to_hex(),
            })
        }
    }
}

fn normalize_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::sha256;

    fn candidate() -> Candidate {
        Candidate {
            base_commit: "4f2a9c1".into(),
            seal: sha256(b"sealed tree"),
            patch: sha256(b"diff --git a/src/lib.rs b/src/lib.rs"),
            verification: sha256(b"all checks passed"),
            rules: sha256(b"rules v3"),
            agent: "agent:claude-code".into(),
            requested_by: "user:42".into(),
            reviews: None,
            attempt: None,
        }
    }

    const OPEN: ApprovalPolicy = ApprovalPolicy {
        requester_may_approve: true,
    };

    #[test]
    fn approval_binds_to_the_exact_candidate() {
        let c = candidate();
        let approval = Approval::grant(&c, "user:7", &c.confirmation_code(), 1, OPEN).unwrap();
        assert!(approval.check(&c).is_ok());

        let mut changed = c.clone();
        changed.patch = sha256(b"diff with one more line");
        assert!(matches!(approval.check(&changed), Err(Error::ApprovalMismatch { .. })));

        let mut new_rules = c.clone();
        new_rules.rules = sha256(b"rules v4");
        assert!(approval.check(&new_rules).is_err());
    }

    // Candidates without reviewers hash exactly as before reviewers existed, so approvals
    // already given still check. With reviewers, the approval binds their verdicts.
    #[test]
    fn an_approval_binds_the_reviewers_verdicts() {
        let c = candidate();
        let mut v1 = FieldHasher::new("tollgate.candidate.v1");
        v1.text(&c.base_commit)
            .digest(&c.seal)
            .digest(&c.patch)
            .digest(&c.verification)
            .digest(&c.rules)
            .text(&c.agent)
            .text(&c.requested_by);
        assert_eq!(c.hash(), v1.finish());

        let reviewed = c.clone().reviewed(Some(sha256(b"no findings")));
        let approval = Approval::grant(&reviewed, "user:7", &reviewed.confirmation_code(), 1, OPEN).unwrap();
        assert!(approval.check(&reviewed).is_ok());
        assert_ne!(reviewed.hash(), c.hash());
        for other in [c.clone(), c.clone().reviewed(Some(sha256(b"one high finding")))] {
            assert!(matches!(approval.check(&other), Err(Error::ApprovalMismatch { .. })));
        }
    }

    #[test]
    fn confirmation_code_must_match() {
        let c = candidate();
        let code = c.confirmation_code();
        assert_eq!(code.len(), 9);
        let loose = code.to_uppercase().replace('-', " ");
        assert!(Approval::grant(&c, "user:7", &loose, 1, OPEN).is_ok());
        assert!(matches!(
            Approval::grant(&c, "user:7", "0000-0000", 1, OPEN),
            Err(Error::ConfirmationMismatch)
        ));
    }

    #[test]
    fn agents_never_approve_and_requesters_only_when_allowed() {
        let c = candidate();
        let code = c.confirmation_code();
        assert!(matches!(
            Approval::grant(&c, "agent:claude-code", &code, 1, OPEN),
            Err(Error::SelfApproval)
        ));
        assert!(matches!(
            Approval::grant(&c, "  ", &code, 1, OPEN),
            Err(Error::SelfApproval)
        ));
        assert!(Approval::grant(&c, "user:42", &code, 1, OPEN).is_ok());
        assert!(matches!(
            Approval::grant(&c, "user:42", &code, 1, ApprovalPolicy::default()),
            Err(Error::SelfApproval)
        ));
    }

    #[test]
    fn permits_answers_before_a_code_is_typed() {
        let c = candidate();
        let strict = ApprovalPolicy::default();
        assert!(strict.permits("user:7", &c.requested_by, &c.agent).is_ok());
        assert!(strict.permits(" user:42 ", &c.requested_by, &c.agent).is_err());
        assert!(OPEN.permits("user:42", &c.requested_by, &c.agent).is_ok());
        assert!(OPEN.permits("agent:claude-code", &c.requested_by, &c.agent).is_err());
        assert!(OPEN.permits("", &c.requested_by, &c.agent).is_err());
    }
}
