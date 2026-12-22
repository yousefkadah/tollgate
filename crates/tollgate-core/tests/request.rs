//! Checks other services run on a delivered change's request, and how the request opens.

use tollgate_core::request::{CheckName, Level, MAX_NAMED, OpensAs, Reported, RequestRules, Standing, State};

fn level(opens_as: Option<OpensAs>, checks: &[&str]) -> Level {
    Level {
        opens_as,
        checks: checks.iter().map(|name| CheckName::new(name).unwrap()).collect(),
    }
}

fn reported<'a>(all: &[(&'a str, State)]) -> Vec<Reported<'a>> {
    all.iter().map(|&(name, state)| Reported { name, state }).collect()
}

#[test]
fn a_request_opens_ready_for_one_person_and_as_a_draft_in_a_team_unless_a_level_says() {
    let says = |levels: &[Option<OpensAs>], alone| {
        let levels: Vec<Level> = levels.iter().map(|&says| level(says, &[])).collect();
        RequestRules::resolve(&levels).unwrap().opens_as(alone)
    };
    let (ready, draft) = (Some(OpensAs::Ready), Some(OpensAs::Draft));
    assert_eq!(says(&[], true), OpensAs::Ready);
    assert_eq!(says(&[None], false), OpensAs::Draft);
    assert_eq!(says(&[ready, None], false), OpensAs::Ready);
    assert_eq!(says(&[draft, ready], true), OpensAs::Draft);
    assert_eq!(says(&[ready, draft], true), OpensAs::Draft);
    assert!(OpensAs::parse("open").is_err());
}

#[test]
fn every_check_a_level_names_must_pass() {
    use State::*;
    let rules = RequestRules::resolve(&[level(None, &["Snyk", "sonar*"]), level(None, &["snyk"])]).unwrap();
    assert_eq!(rules.checks().len(), 2);
    let standing = |all: &[(&str, State)]| rules.standing(&reported(all), true).unwrap();

    assert_eq!(
        standing(&[("snyk", Passed), ("SonarCloud", Passed), ("lint", Failed)]),
        Standing::Passed
    );
    assert_eq!(standing(&[("snyk", Passed), ("SonarCloud", Failed)]), Standing::Failed);
    // One name reported twice passes only when both did.
    assert_eq!(
        standing(&[("snyk", Passed), ("snyk", Failed), ("sonar", Passed)]),
        Standing::Failed
    );
    for unfinished in [Running, NoResult] {
        assert_eq!(standing(&[("snyk", Passed), ("sonar", unfinished)]), Standing::Waiting);
    }
    // Neither silence nor a list that may be cut short is a pass.
    assert_eq!(standing(&[("snyk", Passed)]), Standing::Waiting);
    assert_eq!(rules.missing(&reported(&[("snyk", Passed)])).len(), 1);
    let both = reported(&[("snyk", Passed), ("sonar", Passed)]);
    assert_eq!(rules.standing(&both, false), Some(Standing::Waiting));
    assert_eq!(RequestRules::default().standing(&both, true), None);
}

#[test]
fn names_that_cannot_be_checks_are_refused() {
    for name in [
        "",
        " ",
        "*",
        "a*b",
        "tollgate",
        "Tollgate",
        "toll*",
        "a\nb",
        "a\u{200b}b",
        &"a".repeat(201),
    ] {
        assert!(CheckName::new(name).is_err(), "{name:?}");
    }
    let names: Vec<String> = (0..=MAX_NAMED).map(|n| format!("check {n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    assert!(RequestRules::resolve(&[level(None, &names)]).is_err());
}

#[test]
fn a_change_that_follows_another_passes_only_once_that_one_merged() {
    use tollgate_core::request::{Attempt, Followed, together};

    assert_eq!(Followed::by(&[Attempt::Stopped, Attempt::Open]), Followed::Open);
    assert_eq!(Followed::by(&[Attempt::Merged, Attempt::Stopped]), Followed::Merged);
    assert_eq!(Followed::by(&[Attempt::Stopped]), Followed::Stopped);
    assert_eq!(Followed::by(&[]), Followed::Stopped);

    let (passed, waiting, failed) = (Some(Standing::Passed), Some(Standing::Waiting), Some(Standing::Failed));
    assert_eq!(together(None, None), None);
    assert_eq!(together(passed, None), passed);
    for (checks, followed, stands) in [
        (None, Followed::Merged, passed),
        (None, Followed::Open, waiting),
        (None, Followed::Stopped, failed),
        (passed, Followed::Merged, passed),
        (passed, Followed::Open, waiting),
        (waiting, Followed::Merged, waiting),
        (failed, Followed::Merged, failed),
        (failed, Followed::Open, failed),
        (waiting, Followed::Stopped, failed),
    ] {
        assert_eq!(together(checks, Some(followed)), stands, "{checks:?} {followed:?}");
    }
}
