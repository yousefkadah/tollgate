//! Evidence of an approved change: an [in-toto] statement in a [DSSE] envelope.
//!
//! Tollgate signs one statement per delivered change. Its subject is the approved
//! patch, by the SHA-256 of its bytes; its predicate records the task, the agent and
//! model, the rules, the seal, the verification, the approval and the delivery. The core
//! defines exactly which bytes a signature covers; the application signs them.
//!
//! [in-toto]: https://github.com/in-toto/attestation/blob/main/spec/v1/statement.md
//! [DSSE]: https://github.com/secure-systems-lab/dsse/blob/master/protocol.md

/// The statement type every in-toto v1 statement carries.
pub const STATEMENT_TYPE: &str = "https://in-toto.io/Statement/v1";

/// The DSSE payload type of an in-toto statement.
pub const PAYLOAD_TYPE: &str = "application/vnd.in-toto+json";

/// What Tollgate's predicate describes, and where its fields are documented.
pub const PREDICATE_TYPE: &str = "https://github.com/yousefkadah/tollgate/blob/main/docs/EVIDENCE.md#v1";

/// The bytes a DSSE signature covers: the pre-authentication encoding of the payload
/// type and the payload, so a signature can't be moved to another type of document.
pub fn pae(payload_type: &str, payload: &[u8]) -> Vec<u8> {
    let mut encoded = Vec::with_capacity(payload_type.len() + payload.len() + 32);
    encoded.extend_from_slice(b"DSSEv1 ");
    encoded.extend_from_slice(payload_type.len().to_string().as_bytes());
    encoded.push(b' ');
    encoded.extend_from_slice(payload_type.as_bytes());
    encoded.push(b' ');
    encoded.extend_from_slice(payload.len().to_string().as_bytes());
    encoded.push(b' ');
    encoded.extend_from_slice(payload);
    encoded
}

/// What a statement says about the run it came from, each as a hex digest, compared
/// field by field with what Tollgate recorded for that run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Claims {
    /// SHA-256 of the approved patch's bytes: the statement's subject.
    pub patch: String,
    /// The sealed source's tree hash.
    pub seal: String,
    /// The fingerprint of the rules in force.
    pub rules: String,
    /// The verification report's hash.
    pub report: String,
    /// The candidate the human approved.
    pub candidate: String,
    /// The journal event the statement was issued after.
    pub journal: String,
}

impl Claims {
    /// The fields where a statement disagrees with the record, by name. Empty only if
    /// every field matches and none is missing.
    pub fn mismatches(&self, recorded: &Claims) -> Vec<&'static str> {
        [
            ("patch", &self.patch, &recorded.patch),
            ("seal", &self.seal, &recorded.seal),
            ("rules", &self.rules, &recorded.rules),
            ("report", &self.report, &recorded.report),
            ("candidate", &self.candidate, &recorded.candidate),
            ("journal", &self.journal, &recorded.journal),
        ]
        .into_iter()
        .filter(|(_, claimed, recorded)| claimed.is_empty() || claimed != recorded)
        .map(|(name, _, _)| name)
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claims_must_match_the_record_and_none_may_be_empty() {
        let recorded = Claims {
            patch: "aa".into(),
            seal: "bb".into(),
            rules: "cc".into(),
            report: "dd".into(),
            candidate: "ee".into(),
            journal: "ff".into(),
        };
        assert!(recorded.mismatches(&recorded).is_empty());

        let forged = Claims {
            patch: "00".into(),
            ..recorded.clone()
        };
        assert_eq!(forged.mismatches(&recorded), ["patch"]);
        assert_eq!(Claims::default().mismatches(&Claims::default()).len(), 6);
    }

    #[test]
    fn the_signed_bytes_follow_the_dsse_specification() {
        // The example from the DSSE protocol document.
        assert_eq!(
            pae("http://example.com/HelloWorld", b"hello world"),
            b"DSSEv1 29 http://example.com/HelloWorld 11 hello world"
        );
        assert_eq!(pae("", b""), b"DSSEv1 0  0 ");
    }

    #[test]
    fn lengths_are_counted_in_bytes() {
        assert_eq!(pae("t", "é".as_bytes()), "DSSEv1 1 t 2 é".as_bytes());
    }
}
