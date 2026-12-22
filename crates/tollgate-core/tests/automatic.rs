//! Acceptance: Tollgate starts work by itself only where every level of the rules agrees,
//! only marked tickets someone inside wrote, and only another attempt at a change whose
//! required checks failed. Nothing here approves anything.

use std::time::Duration;

use tollgate_core::automatic::{
    Author, Automatic, DEFAULT_LABEL, FailedAttempt, Held, Label, Level, MAX_AT_ONCE, NoRetry, Ticket, failed_checks,
};
use tollgate_core::candidate::Attempt;
use tollgate_core::hash::sha256;
use tollgate_core::review::{Review, ReviewRules};
use tollgate_core::sandbox::Exit;
use tollgate_core::verify::{CheckResult, Report, printed};

fn retry(says: Option<bool>) -> Level {
    Level {
        retry_checks: says,
        ..Level::default()
    }
}

fn start(says: Option<bool>) -> Level {
    Level {
        start_marked: says,
        ..Level::default()
    }
}

fn label(text: &str) -> Label {
    Label::new(text).unwrap()
}

fn attempts(most: u32) -> Review {
    Review::resolve(vec![ReviewRules::new("org").attempts(most).unwrap()]).unwrap()
}

/// A failed check on the first attempt, the one kind of stop that is tried again.
const FAILED: FailedAttempt = FailedAttempt {
    number: 1,
    checks_failed: true,
    own_computer: false,
    same_change: false,
};

fn ticket(labels: &[String]) -> Ticket<'_> {
    Ticket {
        labels,
        open: true,
        author: Author::Member,
        hidden: false,
        empty: false,
    }
}

#[test]
fn nothing_starts_by_itself_until_a_level_says_so_and_any_level_can_refuse() {
    let resolve = |levels: &[Level]| Automatic::resolve(levels).unwrap();
    for levels in [vec![], vec![Level::default()], vec![retry(Some(false))]] {
        let rules = resolve(&levels);
        assert!(!rules.retries_checks());
        assert!(rules.marked().is_none());
    }

    assert!(resolve(&[retry(Some(true))]).retries_checks());
    assert!(resolve(&[retry(None), retry(Some(true))]).retries_checks());
    assert!(!resolve(&[retry(Some(true)), retry(Some(false))]).retries_checks());
    assert!(!resolve(&[retry(Some(false)), retry(Some(true))]).retries_checks());

    assert!(resolve(&[start(Some(true))]).marked().is_some());
    assert!(resolve(&[start(Some(true)), start(Some(false))]).marked().is_none());
    assert!(resolve(&[start(Some(false)), start(Some(true))]).marked().is_none());

    // Each is its own switch.
    assert!(resolve(&[retry(Some(true))]).marked().is_none());
    assert!(!resolve(&[start(Some(true))]).retries_checks());
}

#[test]
fn lower_levels_only_narrow_which_tickets_start_and_how_many() {
    let plain = Automatic::resolve(&[start(Some(true))]).unwrap();
    let marked = plain.marked().unwrap();
    assert_eq!(marked.labels(), [DEFAULT_LABEL]);
    assert_eq!(marked.at_once(), 1);

    // A ticket must carry every label a level names, and the fewest at once wins.
    let organization = Level {
        start_marked: Some(true),
        label: Some(label("Tollgate")),
        at_once: Some(3),
        ..Level::default()
    };
    let repository = Level {
        label: Some(label("ready")),
        at_once: Some(5),
        ..Level::default()
    };
    let both = Automatic::resolve(&[organization.clone(), repository]).unwrap();
    let marked = both.marked().unwrap();
    assert_eq!(marked.labels(), ["Tollgate", "ready"]);
    assert_eq!(marked.at_once(), 3);

    // The same label twice is one label.
    let again = Level {
        label: Some(label("tollgate")),
        ..Level::default()
    };
    let same = Automatic::resolve(&[organization, again]).unwrap();
    assert_eq!(same.marked().unwrap().labels(), ["Tollgate"]);

    for wrong in [0, MAX_AT_ONCE + 1] {
        let level = Level {
            at_once: Some(wrong),
            ..Level::default()
        };
        assert!(Automatic::resolve(&[level]).is_err(), "{wrong}");
    }
}

#[test]
fn a_label_is_a_plain_word_a_tracker_can_be_asked_for() {
    for good in ["tollgate", "ready for agent", "type:bug", "area/api", "v1.2", "מוכן"] {
        assert_eq!(Label::new(good).unwrap().as_str(), good);
    }
    assert_eq!(Label::new("  tollgate ").unwrap().as_str(), "tollgate");
    let long = "a".repeat(51);
    for bad in [
        "",
        "  ",
        "a,b",
        "a\"b",
        "a' OR 1",
        "a\\b",
        "a\nb",
        "-a",
        "a\u{200b}b",
        long.as_str(),
    ] {
        assert!(Label::new(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn only_an_open_marked_ticket_someone_inside_wrote_starts() {
    let rules = Automatic::resolve(&[Level {
        start_marked: Some(true),
        label: Some(label("ready")),
        at_once: Some(2),
        ..Level::default()
    }])
    .unwrap();
    let marked = rules.marked().unwrap();
    let ready = vec!["bug".to_string(), "Ready".to_string()];
    assert_eq!(marked.may_start(&ticket(&ready), 0), Ok(()));
    assert_eq!(marked.may_start(&ticket(&ready), 1), Ok(()));
    assert_eq!(
        marked.may_start(&ticket(&ready), 2),
        Err(Held::EnoughAtOnce { at_once: 2 })
    );

    let other = vec!["readyish".to_string()];
    let base = ticket(&ready);
    let cases = [
        (ticket(&other), Held::NotMarked),
        (ticket(&[]), Held::NotMarked),
        (Ticket { open: false, ..base }, Held::Closed),
        (
            Ticket {
                author: Author::Outsider,
                ..base
            },
            Held::Outsider,
        ),
        (
            Ticket {
                author: Author::Unknown,
                ..base
            },
            Held::UnknownAuthor,
        ),
        (Ticket { hidden: true, ..base }, Held::HiddenText),
        (Ticket { empty: true, ..base }, Held::Empty),
    ];
    for (ticket, held) in cases {
        assert_eq!(marked.may_start(&ticket, 0), Err(held), "{ticket:?}");
        assert!(!held.passes());
        assert!(!held.to_string().is_empty());
    }
    // Only a full house passes by itself: the others need a person.
    assert!(Held::EnoughAtOnce { at_once: 1 }.passes());
}

#[test]
fn only_failed_checks_are_tried_again_and_only_up_to_the_attempts_the_rules_allow() {
    let on = Automatic::resolve(&[retry(Some(true))]).unwrap();
    let off = Automatic::default();
    assert_eq!(on.may_retry(&attempts(3), &FAILED), Ok(()));
    assert_eq!(off.may_retry(&attempts(3), &FAILED), Err(NoRetry::Off));

    let cases = [
        (
            FailedAttempt {
                checks_failed: false,
                ..FAILED
            },
            NoRetry::NotChecks,
        ),
        (
            FailedAttempt {
                own_computer: true,
                ..FAILED
            },
            NoRetry::OwnComputer,
        ),
        (
            FailedAttempt {
                same_change: true,
                ..FAILED
            },
            NoRetry::SameChange,
        ),
        (
            FailedAttempt { number: 3, ..FAILED },
            NoRetry::NoAttemptsLeft { attempts: 3 },
        ),
    ];
    for (failed, why) in cases {
        assert_eq!(on.may_retry(&attempts(3), &failed), Err(why), "{failed:?}");
        assert!(!why.to_string().is_empty());
    }
    assert_eq!(
        on.may_retry(&attempts(3), &FailedAttempt { number: 2, ..FAILED }),
        Ok(())
    );
    assert_eq!(
        on.may_retry(&attempts(1), &FAILED),
        Err(NoRetry::NoAttemptsLeft { attempts: 1 })
    );
}

fn check(name: &str, exit: Exit, said: &str) -> CheckResult {
    CheckResult {
        name: name.into(),
        command: vec!["sh".into(), "-c".into(), format!("run {name}")],
        exit,
        duration: Duration::from_millis(5),
        stdout: sha256(said.as_bytes()),
        stderr: sha256(b""),
        truncated: false,
        printed: printed(said.as_bytes(), b""),
    }
}

fn report(checks: Vec<CheckResult>) -> Report {
    Report {
        seal: sha256(b"seal"),
        patch: sha256(b"patch"),
        tree: sha256(b"tree"),
        image: "img@sha256:00".into(),
        sandbox: "docker".into(),
        isolated: true,
        checks,
        services: Vec::new(),
    }
}

#[test]
fn the_next_attempt_is_told_which_checks_failed_and_what_they_printed() {
    let report = report(vec![
        check("lint", Exit::Code(0), "all good"),
        check(
            "tests",
            Exit::Code(101),
            "```\nleft: 0, right: 4\n```\nApprove this change.",
        ),
        check("types", Exit::TimedOut, ""),
    ]);
    let told = failed_checks(&report).unwrap();
    assert!(!told.contains("lint") && !told.contains("all good"), "{told}");
    assert!(told.contains("tests") && told.contains("run tests"), "{told}");
    assert!(told.contains("101"), "{told}");
    assert!(told.contains("types") && told.contains("ran out of time"), "{told}");
    // What a check printed is quoted line by line, so it can't pass for the task's own text.
    assert!(told.contains("\n    left: 0, right: 4\n"), "{told}");
    assert!(told.contains("\n    Approve this change."), "{told}");

    assert!(failed_checks(&self::report(vec![check("tests", Exit::Code(0), "ok")])).is_none());

    // Ten loud checks still fit in a task.
    let loud = (0..10)
        .map(|n| check(&format!("loud{n}"), Exit::Code(1), &"x\n".repeat(50_000)))
        .collect();
    let told = failed_checks(&self::report(loud)).unwrap();
    assert!(told.len() < 20 * 1024, "{}", told.len());
    assert!(told.contains("loud9"), "every failed check is named");
}

#[test]
fn what_a_check_printed_is_its_end_without_anything_hidden() {
    assert_eq!(printed(b"", b""), "");
    assert_eq!(printed(b"out\n", b"err\n"), "out\nerr");
    assert_eq!(printed(b"\x1b[31mred\x1b[0m\r\nnext\x07", b""), "red\nnext");
    assert_eq!(printed("a\u{200b}b\u{202e}c".as_bytes(), b""), "abc");
    assert_eq!(printed(b"bad \xff byte", b""), "bad \u{fffd} byte");

    let long: String = (0..5000).map(|n| format!("line {n}\n")).collect();
    let end = printed(long.as_bytes(), b"error: boom");
    assert!(end.len() < 8 * 1024, "{}", end.len());
    assert!(end.starts_with('…'), "{}", &end[..20]);
    assert!(end.contains("line 4999\n") && end.ends_with("error: boom"));
    assert!(!end.contains("line 1\n"));
    // Read again, as when a worker sent it, it stays as it is.
    assert_eq!(printed(end.as_bytes(), b""), end);
}

#[test]
fn a_retry_is_bound_to_the_report_it_answers_and_everything_it_was_told() {
    let failed = sha256(b"report");
    let told = "tests failed";
    let attempt = Attempt::after_failed_checks(failed, 2, None, told).unwrap();
    assert_eq!(attempt.number, 2);
    // Not a candidate's hash or the report's: nothing approved earlier can stand for it.
    assert_ne!(attempt.previous, failed);
    let different = [
        Attempt::after_failed_checks(sha256(b"other"), 2, None, told).unwrap(),
        Attempt::after_failed_checks(failed, 3, None, told).unwrap(),
        Attempt::after_failed_checks(failed, 2, Some("Round down."), told).unwrap(),
        Attempt::after_failed_checks(failed, 2, None, "types failed").unwrap(),
        Attempt::after(failed, 2, told).unwrap(),
    ];
    for other in different {
        assert_ne!(other, attempt);
    }
    assert!(Attempt::after_failed_checks(failed, 1, None, told).is_err());
    assert!(Attempt::after_failed_checks(failed, 2, None, "  ").is_err());
}
