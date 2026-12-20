//! A candidate sent back to its agent comes back as a later attempt. The candidate binds
//! the attempt and the notes it answers, so no approval carries over between attempts.

use tollgate_core::Error;
use tollgate_core::candidate::{Approval, ApprovalPolicy, Attempt, Candidate};
use tollgate_core::hash::{FieldHasher, sha256};

fn first_attempt() -> Candidate {
    Candidate {
        base_commit: "4f2a9c1".into(),
        seal: sha256(b"sealed tree"),
        patch: sha256(b"patch"),
        verification: sha256(b"report"),
        rules: sha256(b"rules"),
        agent: "agent:claude-code".into(),
        requested_by: "user:42".into(),
        reviews: None,
        attempt: None,
    }
}

const NOTES: &str = "Round half to even, as the ledger does.";

#[test]
fn a_first_attempt_hashes_as_candidates_always_have() {
    let candidate = first_attempt();
    // The fields, in the order and domain they had before attempts existed, so hashes
    // stored by earlier runs still match.
    let mut v1 = FieldHasher::new("tollgate.candidate.v1");
    v1.text("4f2a9c1")
        .digest(&sha256(b"sealed tree"))
        .digest(&sha256(b"patch"))
        .digest(&sha256(b"report"))
        .digest(&sha256(b"rules"))
        .text("agent:claude-code")
        .text("user:42");
    assert_eq!(candidate.hash(), v1.finish());
    assert_eq!(candidate.clone().attempted(None).hash(), candidate.hash());

    let reviewed = candidate.reviewed(Some(sha256(b"verdicts")));
    let mut v2 = FieldHasher::new("tollgate.candidate.v2");
    v2.text("4f2a9c1")
        .digest(&sha256(b"sealed tree"))
        .digest(&sha256(b"patch"))
        .digest(&sha256(b"report"))
        .digest(&sha256(b"rules"))
        .text("agent:claude-code")
        .text("user:42")
        .digest(&sha256(b"verdicts"));
    assert_eq!(reviewed.hash(), v2.finish());
}

#[test]
fn a_later_attempt_binds_its_number_its_notes_and_the_candidate_they_answer() {
    let first = first_attempt();
    let second = first
        .clone()
        .attempted(Some(Attempt::after(first.hash(), 2, NOTES).unwrap()));

    // The same patch from the next attempt is a different change to approve.
    assert_eq!(second.patch, first.patch);
    assert_ne!(second.hash(), first.hash());
    assert_ne!(second.confirmation_code(), first.confirmation_code());

    let other = |attempt: Attempt| first.clone().attempted(Some(attempt)).hash();
    assert_ne!(other(Attempt::after(first.hash(), 3, NOTES).unwrap()), second.hash());
    assert_ne!(
        other(Attempt::after(first.hash(), 2, "Other notes.").unwrap()),
        second.hash()
    );
    assert_ne!(
        other(Attempt::after(sha256(b"another"), 2, NOTES).unwrap()),
        second.hash()
    );
    assert_eq!(other(Attempt::after(first.hash(), 2, NOTES).unwrap()), second.hash());

    // Reviews and an attempt can't be confused for each other.
    let reviewed = first.clone().reviewed(Some(sha256(b"verdicts")));
    assert_ne!(
        reviewed.clone().attempted(second.attempt.clone()).hash(),
        reviewed.hash()
    );
    assert_ne!(reviewed.attempted(second.attempt.clone()).hash(), second.hash());
}

#[test]
fn an_approval_for_an_earlier_attempt_is_refused_at_approval_and_at_delivery() {
    let first = first_attempt();
    let approval = Approval::grant(
        &first,
        "user:7",
        &first.confirmation_code(),
        1_766_000_000,
        ApprovalPolicy::default(),
    )
    .unwrap();
    let second = first
        .clone()
        .attempted(Some(Attempt::after(first.hash(), 2, NOTES).unwrap()));

    assert!(matches!(
        Approval::grant(
            &second,
            "user:7",
            &first.confirmation_code(),
            1_766_000_100,
            ApprovalPolicy::default()
        ),
        Err(Error::ConfirmationMismatch)
    ));
    assert!(matches!(approval.check(&second), Err(Error::ApprovalMismatch { .. })));
    assert!(approval.check(&first).is_ok());
}

#[test]
fn an_attempt_comes_after_the_first_and_answers_notes() {
    let previous = first_attempt().hash();
    let refused = |result: tollgate_core::Result<Attempt>| matches!(result, Err(Error::InvalidAttempt { .. }));
    assert!(refused(Attempt::after(previous, 0, NOTES)));
    assert!(refused(Attempt::after(previous, 1, NOTES)));
    assert!(refused(Attempt::after(previous, 2, "")));
    assert!(refused(Attempt::after(previous, 2, " \n\t")));

    let attempt = Attempt::after(previous, 2, NOTES).unwrap();
    assert_eq!(attempt.number, 2);
    assert_eq!(attempt.notes, sha256(NOTES.as_bytes()));
    assert_eq!(attempt.previous, previous);
}
