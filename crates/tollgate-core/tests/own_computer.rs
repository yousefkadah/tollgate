//! Acceptance: Claude Code may run on a person's own computer only where the rules say so,
//! and it stops at the share of their plan the person set.

use tollgate_core::own_computer::{Level, PlanUse, Refusal, Window, allowed, may_run, may_start, share_reached};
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

// A button on a page starts the Claude Code of whoever is signed in to this computer.
#[test]
fn a_page_starts_it_only_for_the_one_person_whose_it_is() {
    assert_eq!(may_start(true, 1), Ok(()));
    assert_eq!(may_start(false, 1), Err(Refusal::NotTheirRun));
    assert_eq!(may_start(false, 2), Err(Refusal::NotTheirRun));
    for accounts in [0, 2, 40] {
        assert_eq!(may_start(true, accounts), Err(Refusal::SharedComputer), "{accounts}");
    }
}

#[test]
fn a_limit_is_read_only_when_it_makes_sense() {
    for window in Window::ALL {
        let read = |percent: f64, resets_at: u64| PlanUse::reported(window, percent, resets_at, NOW);
        let used = read(41.2, NOW + 60).unwrap();
        // Rounded up, so a limit is never passed unnoticed.
        assert_eq!(
            (used.window(), used.percent(), used.resets_at()),
            (window, 42, NOW + 60)
        );
        assert_eq!(read(0.0, NOW + 60).unwrap().percent(), 0);
        assert_eq!(read(100.0, NOW + window.seconds()).unwrap().percent(), 100);
        assert_eq!(read(180.0, NOW + 60).unwrap().percent(), 100);
        // All of it is used only when all of it is.
        assert_eq!(read(99.4, NOW + 60).unwrap().percent(), 99);
        for nonsense in [f64::NAN, f64::INFINITY, -1.0] {
            assert_eq!(read(nonsense, NOW + 60), None, "{nonsense}");
        }
        assert_eq!(read(41.2, NOW), None, "a window that is over");
        let too_far = NOW + window.seconds() + 3601;
        assert_eq!(read(41.2, too_far), None, "longer than the window away");
    }
    assert!(Window::FiveHours.seconds() < Window::Week.seconds());
}

#[test]
fn the_share_a_person_set_holds_until_the_window_resets() {
    for window in Window::ALL {
        let used = PlanUse::reported(window, 80.0, NOW + 60, NOW);
        assert!(share_reached(Some(80), used, NOW));
        assert!(share_reached(Some(50), used, NOW));
        assert!(!share_reached(Some(81), used, NOW));
        assert!(!share_reached(None, used, NOW), "no share set");
        assert!(!share_reached(Some(80), None, NOW), "nothing reported yet");
        assert!(!share_reached(Some(80), used, NOW + 60), "a new window began");
        // Zero is a share: use none of the plan here.
        assert!(share_reached(Some(0), None, NOW));
        assert!(share_reached(Some(0), used, NOW + 60));
    }
}

// Acceptance (V20): without a share of their own, a person whose plan is used up is told and
// never stopped, since some plans go on past it for money.
#[test]
fn a_plan_that_is_used_up_is_not_a_share_that_was_set() {
    let used = PlanUse::reported(Window::FiveHours, 100.0, NOW + 60, NOW);
    assert!(!share_reached(None, used, NOW));
    assert!(used.unwrap().used_up(NOW));
    assert!(!used.unwrap().used_up(NOW + 60), "a new window began");
    let nearly = PlanUse::reported(Window::FiveHours, 99.9, NOW + 60, NOW);
    assert!(!nearly.unwrap().used_up(NOW));
}
