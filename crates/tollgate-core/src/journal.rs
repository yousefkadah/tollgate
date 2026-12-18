//! A hash-chained, tamper-evident journal of run events.
//!
//! Each event's hash covers its sequence number, kind, payload and the previous event's
//! hash, so editing, removing or reordering any stored event breaks every hash after
//! it. The control plane stores events in its database and calls [`verify`] when it
//! loads them; the payload is opaque to this crate (the app stores JSON).

use crate::hash::{Digest, FieldHasher};
use crate::{Error, Result};

/// One journal entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Position in the journal, starting at 0.
    pub seq: u64,
    /// What happened, such as `sealed`, `verified` or `approved`.
    pub kind: String,
    /// Event details, stored verbatim.
    pub payload: String,
    /// Hash of the previous event, or [`Digest::ZERO`] for the first.
    pub prev: Digest,
    /// Hash of this event.
    pub hash: Digest,
}

/// The hash of an event with the given fields.
pub fn event_hash(seq: u64, kind: &str, payload: &str, prev: &Digest) -> Digest {
    let mut hasher = FieldHasher::new("tollgate.journal.v1");
    hasher.text(&seq.to_string()).text(kind).text(payload).digest(prev);
    hasher.finish()
}

/// Checks a whole journal from its first event and returns the hash of the last one
/// ([`Digest::ZERO`] if empty).
pub fn verify(events: &[Event]) -> Result<Digest> {
    let mut prev = Digest::ZERO;
    for (index, event) in events.iter().enumerate() {
        let broken = |reason| Error::JournalBroken { seq: event.seq, reason };
        if event.seq != index as u64 {
            return Err(broken("sequence numbers are not contiguous from 0"));
        }
        if event.kind.is_empty() {
            return Err(broken("event kind is empty"));
        }
        if event.prev != prev {
            return Err(broken("previous-hash link does not match"));
        }
        if event.hash != event_hash(event.seq, &event.kind, &event.payload, &event.prev) {
            return Err(broken("event hash does not match its contents"));
        }
        prev = event.hash;
    }
    Ok(prev)
}

/// An in-memory journal that appends correctly chained events.
#[derive(Clone, Debug, Default)]
pub struct Journal {
    events: Vec<Event>,
}

impl Journal {
    /// An empty journal.
    pub fn new() -> Journal {
        Journal::default()
    }

    /// Continues a stored journal after checking it.
    pub fn resume(events: Vec<Event>) -> Result<Journal> {
        verify(&events)?;
        Ok(Journal { events })
    }

    /// Appends an event and returns it.
    pub fn append(&mut self, kind: &str, payload: &str) -> &Event {
        let seq = self.events.len() as u64;
        let prev = self.head();
        let hash = event_hash(seq, kind, payload, &prev);
        self.events.push(Event {
            seq,
            kind: kind.to_string(),
            payload: payload.to_string(),
            prev,
            hash,
        });
        self.events.last().expect("just pushed")
    }

    /// Hash of the latest event, or [`Digest::ZERO`] if empty.
    pub fn head(&self) -> Digest {
        self.events.last().map_or(Digest::ZERO, |e| e.hash)
    }

    /// All events in order.
    pub fn events(&self) -> &[Event] {
        &self.events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Journal {
        let mut journal = Journal::new();
        journal.append("admitted", r#"{"ticket":"PAY-12"}"#);
        journal.append("sealed", r#"{"commit":"4f2a9c1"}"#);
        journal.append("verified", r#"{"passed":true}"#);
        journal
    }

    #[test]
    fn appended_journal_verifies_and_resumes() {
        let journal = sample();
        assert_eq!(verify(journal.events()).unwrap(), journal.head());
        let mut resumed = Journal::resume(journal.events().to_vec()).unwrap();
        resumed.append("approved", r#"{"by":"user:7"}"#);
        assert_eq!(resumed.events().len(), 4);
        assert!(verify(resumed.events()).is_ok());
        assert_eq!(verify(&[]).unwrap(), Digest::ZERO);
    }

    #[test]
    fn any_edit_breaks_the_chain() {
        let original = sample().events().to_vec();

        let mut edited = original.clone();
        edited[1].payload = r#"{"commit":"0000000"}"#.into();
        assert!(matches!(verify(&edited), Err(Error::JournalBroken { seq: 1, .. })));

        let mut removed = original.clone();
        removed.remove(1);
        assert!(verify(&removed).is_err());

        let mut rehashed = original.clone();
        rehashed[1].payload = "forged".into();
        rehashed[1].hash = event_hash(1, "sealed", "forged", &rehashed[1].prev);
        assert!(matches!(verify(&rehashed), Err(Error::JournalBroken { seq: 2, .. })));
    }
}
