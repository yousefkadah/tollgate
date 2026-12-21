//! Acceptance: an answer from a code host connects it only for whoever started that
//! connection, and an app counts only on the account it was made on.

use tollgate_core::connect::{ANSWER_SECONDS, Answer, Attempt, accept, counts};

const ATTEMPT: Attempt<'static> = Attempt {
    state: "a-long-random-value",
    person: 7,
    organization: 3,
    started_at: 1_000,
};

const ANSWER: Answer<'static> = Answer {
    state: Some("a-long-random-value"),
    person: 7,
    organization: 3,
    at: 1_060,
};

#[test]
fn an_answer_counts_for_the_attempt_it_belongs_to() {
    assert!(accept(&ATTEMPT, &ANSWER));
    for state in [None, Some(""), Some("another"), Some("a-long-random-valu")] {
        assert!(!accept(&ATTEMPT, &Answer { state, ..ANSWER }), "{state:?}");
    }
    assert!(!accept(&ATTEMPT, &Answer { person: 8, ..ANSWER }));
    assert!(!accept(
        &ATTEMPT,
        &Answer {
            organization: 4,
            ..ANSWER
        }
    ));
}

#[test]
fn an_attempt_without_a_state_is_answered_by_nothing() {
    let nameless = Attempt { state: "", ..ATTEMPT };
    for state in [None, Some("")] {
        assert!(!accept(&nameless, &Answer { state, ..ANSWER }), "{state:?}");
    }
}

#[test]
fn an_answer_counts_for_an_hour() {
    let last = ATTEMPT.started_at + ANSWER_SECONDS;
    assert!(accept(&ATTEMPT, &Answer { at: last, ..ANSWER }));
    assert!(!accept(&ATTEMPT, &Answer { at: last + 1, ..ANSWER }));
    let before = ATTEMPT.started_at - 1;
    assert!(!accept(&ATTEMPT, &Answer { at: before, ..ANSWER }));
}

#[test]
fn an_app_counts_only_where_its_owner_installed_it() {
    assert!(counts("dev", "dev", false));
    assert!(counts("Dev", "dev", false), "GitHub ignores case in names");
    assert!(!counts("dev", "stranger", false));
    assert!(!counts("dev", "dev", true), "suspended");
    assert!(!counts("", "", false));
}
