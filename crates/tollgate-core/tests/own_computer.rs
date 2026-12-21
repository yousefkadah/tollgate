//! Acceptance: Claude Code may run on a person's own computer only where the rules say so,
//! and it stops at the share of their week the person set.

use tollgate_core::own_computer::{Level, Refusal, WEEK, WeekUse, allowed, may_run, week_reached};
use tollgate_core::rules::Mode;

const NOW: u64 = 1_800_000_000;

fn level(says: Option<bool>, restricts: bool) -> Level {
    Level { says, restricts }
}

#[test]
fn only_rules_that_say_so_allow_it() {
    assert!(!allowed(&[]));
    assert!(!allowed(&[level(None, false)]));
    assert!(allowed(&[level(Some(true), false)]));
    assert!(allowed(&[level(None, false), level(Some(true), false)]));
    assert!(!allowed(&[level(Some(true), false), level(Some(false), false)]));
    assert!(!allowed(&[level(Some(false), false), level(Some(true), false)]));
}

#[test]
fn a_level_that_names_sandboxes_or_models_is_not_loosened_by_another() {
    // The organization accepts only gVisor. A repository can't move its code out of it.
    assert!(!allowed(&[level(None, true), level(Some(true), false)]));
    assert!(!allowed(&[level(Some(true), false), level(None, true)]));
    assert!(allowed(&[level(Some(true), true), level(Some(true), false)]));
}

#[test]
fn a_run_must_be_allowed_and_have_a_change_to_hand_back() {
    assert_eq!(may_run(true, Mode::Build), Ok(()));
    assert_eq!(may_run(true, Mode::Assist), Ok(()));
    assert_eq!(may_run(true, Mode::Analyze), Err(Refusal::NothingToHandBack));
    assert_eq!(may_run(false, Mode::Build), Err(Refusal::NotAllowed));
    assert_eq!(may_run(false, Mode::Analyze), Err(Refusal::NotAllowed));
}

#[test]
fn a_week_is_read_only_when_it_makes_sense() {
    let read = |percent: f64, resets_at: u64| WeekUse::reported(percent, resets_at, NOW);
    let used = read(41.2, NOW + 60).unwrap();
    // Rounded up, so a limit is never passed unnoticed.
    assert_eq!((used.percent(), used.resets_at()), (42, NOW + 60));
    assert_eq!(read(0.0, NOW + 60).unwrap().percent(), 0);
    assert_eq!(read(100.0, NOW + WEEK).unwrap().percent(), 100);
    assert_eq!(read(180.0, NOW + 60).unwrap().percent(), 100);
    for nonsense in [f64::NAN, f64::INFINITY, -1.0] {
        assert_eq!(read(nonsense, NOW + 60), None, "{nonsense}");
    }
    assert_eq!(read(41.2, NOW), None, "a week that is over");
    assert_eq!(read(41.2, NOW + WEEK + 3601), None, "longer than a week away");
}

#[test]
fn the_limit_holds_until_the_week_resets() {
    let used = WeekUse::reported(80.0, NOW + 60, NOW);
    assert!(week_reached(Some(80), used, NOW));
    assert!(week_reached(Some(50), used, NOW));
    assert!(!week_reached(Some(81), used, NOW));
    assert!(!week_reached(None, used, NOW), "no limit set");
    assert!(!week_reached(Some(80), None, NOW), "nothing reported yet");
    assert!(!week_reached(Some(80), used, NOW + 60), "a new week began");
    // Zero is a limit: use none of the plan here.
    assert!(week_reached(Some(0), None, NOW));
    assert!(week_reached(Some(0), used, NOW + 60));
}
