//! Binding an approval to the exact change that was reviewed.
//!
//! A [`Candidate`] is everything a human is asked to approve: the sealed source, the
//! patch, the verification results, the rules in force and who or what produced it.
//! Its hash is what the approval is bound to. At delivery time the candidate is
//! rebuilt from the stored artifacts; if a single byte of the patch, the checks or the
//! rules differs, [`Approval::check`] fails and nothing is delivered.

use crate::hash::{Digest, FieldHasher};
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
        })
    }

    /// The hash every approval is bound to.
    pub fn hash(&self) -> Digest {
        let mut hasher = FieldHasher::new("tollgate.candidate.v1");
        hasher
            .text(&self.base_commit)
            .digest(&self.seal)
            .digest(&self.patch)
            .digest(&self.verification)
            .digest(&self.rules)
            .text(&self.agent)
            .text(&self.requested_by);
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
