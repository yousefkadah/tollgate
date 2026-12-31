//! Acceptance: one person at another service opens one account here, nobody among several chooses
//! alone which app lets people in, and somebody in charge always has another way in.

use tollgate_core::people::{Need, Refusal};
use tollgate_core::solo::{ApprovedBy, People};
use tollgate_core::vouching::{
    Account, ConnectRefused, agree, gives_passwords, keeps_door, may_come_in, may_connect, may_turn_off, need_for_app,
    password_returns,
};

const ALONE: People = People {
    members: 1,
    single_sign_on: false,
    shared: false,
};
const TEAM: People = People { members: 3, ..ALONE };

#[test]
fn a_person_there_opens_one_account_in_one_organization() {
    let own = Account {
        belongs: true,
        elsewhere: false,
        vouched_for: false,
        taken: false,
    };
    assert_eq!(may_connect(own), Ok(()));
    // Whoever looks after the company's app there can sign in as anyone in it. That must not
    // open what belongs to another organization.
    assert_eq!(
        may_connect(Account { elsewhere: true, ..own }),
        Err(ConnectRefused::Elsewhere)
    );
    assert_eq!(
        may_connect(Account { belongs: false, ..own }),
        Err(ConnectRefused::NotHere)
    );
    assert_eq!(
        may_connect(Account {
            vouched_for: true,
            ..own
        }),
        Err(ConnectRefused::Connected)
    );
    assert_eq!(may_connect(Account { taken: true, ..own }), Err(ConnectRefused::Taken));
}

/// Whoever looks after an app there can get its answers about anyone. One person who chose it
/// alone could be the second person everywhere.
#[test]
fn which_app_lets_people_in_takes_two_once_several_work_here() {
    let alone = People {
        members: 1,
        single_sign_on: false,
        shared: false,
    };
    assert_eq!(need_for_app(None, "this app", alone), Need::OnePerson);
    assert_eq!(need_for_app(Some("this app"), "another", alone), Need::OnePerson);
    for several in [
        People { members: 2, ..alone },
        // One left of several isn't alone.
        People { shared: true, ..alone },
    ] {
        assert_eq!(need_for_app(None, "this app", several), Need::SecondPerson);
        assert_eq!(need_for_app(Some("this app"), "another", several), Need::SecondPerson);
        assert_eq!(need_for_app(Some("this app"), "this app", several), Need::OnePerson);
    }
}

#[test]
fn an_app_goes_with_whoever_asked_for_it() {
    assert_eq!(agree("user:1", true, "user:2", TEAM), Ok(ApprovedBy::SecondPerson));
    assert_eq!(agree("user:1", true, "user:1", TEAM), Err(Refusal::SecondPersonNeeded));
    assert_eq!(agree("", true, "user:2", TEAM), Err(Refusal::Nameless));
    // They were removed since, or got a role without this say.
    for people in [TEAM, ALONE] {
        assert_eq!(agree("user:1", false, "user:2", people), Err(Refusal::NotInCharge));
    }
}

/// Only one organization of a Tollgate can have a service. Asking alone doesn't keep it from the
/// others for good.
#[test]
fn an_app_nobody_finishes_makes_room() {
    const HOUR: u64 = 60 * 60;
    let now = 100 * HOUR;
    assert!(keeps_door(false, now, now));
    assert!(keeps_door(false, now - 23 * HOUR, now));
    assert!(!keeps_door(false, now - 24 * HOUR, now));
    assert!(!keeps_door(false, now + 1, now), "it was asked for in the future");
    assert!(keeps_door(true, 0, now), "people come in through it");
}

#[test]
fn an_account_somebody_had_may_be_in_another_organization_by_now() {
    assert!(may_come_in(false).is_ok());
    assert!(may_come_in(true).is_err());
}

#[test]
fn passwords_end_for_new_people_once_someone_in_charge_comes_in_without_one() {
    assert!(gives_passwords(true, false));
    assert!(gives_passwords(true, true));
    assert!(gives_passwords(false, false));
    assert!(!gives_passwords(false, true));
}

#[test]
fn it_is_not_turned_off_under_the_last_person_in_charge() {
    assert!(may_turn_off(1).is_ok());
    assert!(may_turn_off(0).is_err());
}

#[test]
fn a_closed_account_gets_no_password_back() {
    let now = 1_000_000;
    let hour = 60 * 60;
    assert!(password_returns(true, Some(now - 11 * hour), now, 12));
    assert!(!password_returns(true, Some(now - 12 * hour), now, 12));
    assert!(!password_returns(true, None, now, 12));
    assert!(!password_returns(false, Some(now), now, 12));
}
