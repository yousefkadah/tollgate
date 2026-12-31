//! Acceptance: in an organization of several people nobody makes up the second person an
//! approval needs, somebody always stays in charge, a limited project is seen only by those
//! it names, and every way in ends by itself.

use tollgate_core::hash::sha256;
use tollgate_core::people::{
    CODE_TRIES, Need, Reach, Refusal, Say, Token, Tried, VOUCHED_DAYS, approve, may_share_link, may_take_away,
    need_for, need_for_route, password_opens, sees_project, session_holds, still_in, token_holds, try_code,
};
use tollgate_core::rules::DataClass;
use tollgate_core::solo::{ApprovedBy, People};

const CHIEF: Say = Say {
    changes: true,
    rules: true,
    charge: true,
};
const APPROVER: Say = Say {
    changes: false,
    rules: true,
    charge: false,
};
const ENGINEER: Say = Say {
    changes: true,
    rules: false,
    charge: false,
};
const READER: Say = Say {
    changes: false,
    rules: false,
    charge: false,
};

const ALONE: People = People {
    members: 1,
    single_sign_on: false,
    shared: false,
};
const TEAM: People = People { members: 6, ..ALONE };

#[test]
fn in_a_team_giving_someone_a_say_takes_two_people() {
    for say in [CHIEF, APPROVER, ENGINEER] {
        assert_eq!(need_for(READER, say, TEAM), Ok(Need::SecondPerson), "{say:?}");
    }
    // Reading decides nothing.
    assert_eq!(need_for(READER, READER, TEAM), Ok(Need::OnePerson));
    // A say in something else is a new one, also from a role that already has one.
    assert_eq!(need_for(ENGINEER, APPROVER, TEAM), Ok(Need::SecondPerson));
    assert_eq!(need_for(APPROVER, ENGINEER, TEAM), Ok(Need::SecondPerson));
    assert_eq!(need_for(ENGINEER, CHIEF, TEAM), Ok(Need::SecondPerson));
    // Less of one isn't.
    assert_eq!(need_for(CHIEF, ENGINEER, TEAM), Ok(Need::OnePerson));
    assert_eq!(need_for(CHIEF, CHIEF, TEAM), Ok(Need::OnePerson));
}

#[test]
fn someone_alone_lets_others_in_by_themselves() {
    for say in [CHIEF, APPROVER, ENGINEER, READER] {
        assert_eq!(need_for(READER, say, ALONE), Ok(Need::OnePerson));
    }
    // One left of several isn't alone.
    let last = People { shared: true, ..ALONE };
    assert_eq!(need_for(READER, ENGINEER, last), Ok(Need::SecondPerson));
}

#[test]
fn an_identity_provider_alone_says_who_belongs() {
    for people in [ALONE, TEAM] {
        let people = People {
            single_sign_on: true,
            ..people
        };
        assert_eq!(need_for(READER, READER, people), Err(Refusal::IdentityProvider));
        assert_eq!(need_for(CHIEF, READER, people), Err(Refusal::IdentityProvider));
    }
}

#[test]
fn the_second_person_is_someone_else() {
    assert_eq!(approve("user:1", "user:2", TEAM), Ok(ApprovedBy::SecondPerson));
    assert_eq!(approve("user:1", " user:1 ", TEAM), Err(Refusal::SecondPersonNeeded));
    assert_eq!(approve("user:1", "user:1", ALONE), Ok(ApprovedBy::Proposer));
    for (asker, approver) in [("", "user:1"), ("user:1", " ")] {
        assert_eq!(approve(asker, approver, ALONE), Err(Refusal::Nameless));
    }
}

#[test]
fn somebody_always_stays_in_charge() {
    assert_eq!(may_take_away(CHIEF, None, 0), Err(Refusal::LastInCharge));
    assert_eq!(may_take_away(CHIEF, Some(ENGINEER), 0), Err(Refusal::LastInCharge));
    assert_eq!(may_take_away(CHIEF, Some(CHIEF), 0), Ok(()));
    assert_eq!(may_take_away(CHIEF, None, 1), Ok(()));
    assert_eq!(may_take_away(ENGINEER, None, 0), Ok(()));
}

#[test]
fn a_limited_project_is_for_those_it_names() {
    assert!(
        sees_project(false, false, false),
        "open to everyone in the organization"
    );
    assert!(!sees_project(false, true, false));
    assert!(sees_project(false, true, true));
    assert!(
        sees_project(true, true, false),
        "whoever sets or checks the rules sees all"
    );
}

#[test]
fn a_session_ends_when_nobody_vouched_for_it_lately() {
    const HOUR: u64 = 60 * 60;
    let now = 100 * HOUR;
    assert!(session_holds(Some(now), now, 12));
    assert!(session_holds(Some(now - 12 * HOUR + 1), now, 12));
    assert!(!session_holds(Some(now - 12 * HOUR), now, 12));
    assert!(!session_holds(None, now, 12), "it doesn't say when it began");
    assert!(!session_holds(Some(now + 1), now, 12), "it began in the future");
    assert!(!session_holds(Some(now), now, 0));
    assert!(session_holds(Some(0), now, u64::MAX));
}

/// Turning off the service somebody came through gives them their password back. It doesn't make
/// the session it opened last for good.
#[test]
fn a_session_keeps_its_end_when_its_way_in_is_gone() {
    const HOUR: u64 = 60 * 60;
    let now = 100 * HOUR;
    assert!(still_in(false, None, now, 12), "they came in with a password");
    assert!(!still_in(true, None, now, 12));
    for linked in [true, false] {
        assert!(still_in(linked, Some(now - 11 * HOUR), now, 12), "{linked}");
        assert!(!still_in(linked, Some(now - 12 * HOUR), now, 12), "{linked}");
    }
}

#[test]
fn a_password_opens_nothing_the_identity_provider_should() {
    assert!(password_opens(false, false, true));
    // Single sign-on was switched off again.
    assert!(password_opens(true, false, false));
    assert!(password_opens(false, true, true), "an account of its own, beside it");
    assert!(
        !password_opens(true, true, true),
        "they come in through the identity provider"
    );
    assert!(
        !password_opens(false, true, false),
        "whoever runs Tollgate turned passwords off"
    );
}

#[test]
fn a_token_ends_by_itself() {
    const DAY: u64 = 24 * 60 * 60;
    let now = 1000 * DAY;
    let token = Token {
        expires: Some(now + 1),
        vouched_for: false,
        signed_in: None,
    };
    assert!(token_holds(token, now));
    assert!(!token_holds(token, now + 1));
    assert!(
        !token_holds(Token { expires: None, ..token }, now),
        "one without an end"
    );

    let vouched = Token {
        vouched_for: true,
        ..token
    };
    assert!(!token_holds(vouched, now), "never signed in");
    let at = |signed_in| Token {
        signed_in: Some(signed_in),
        ..vouched
    };
    assert!(token_holds(at(now - VOUCHED_DAYS * DAY + 1), now));
    assert!(!token_holds(at(now - VOUCHED_DAYS * DAY), now));
    assert!(!token_holds(at(now + 1), now));
}

#[test]
fn code_goes_nowhere_new_on_one_persons_word() {
    let own = Reach {
        provider: "openai",
        address: "https://models.acme.test",
        credential: "env:MODELS_KEY",
        most: DataClass::Internal,
    };
    let several = People {
        members: 3,
        single_sign_on: false,
        shared: true,
    };
    assert_eq!(need_for_route(None, own, several), Need::SecondPerson, "a new one");
    assert_eq!(need_for_route(Some(own), own, several), Need::OnePerson, "a price");
    for wider in [
        Reach {
            address: "https://elsewhere.test",
            ..own
        },
        Reach {
            credential: "env:OTHER_KEY",
            ..own
        },
        Reach {
            provider: "anthropic",
            ..own
        },
        Reach {
            most: DataClass::Restricted,
            ..own
        },
    ] {
        assert_eq!(
            need_for_route(Some(own), wider, several),
            Need::SecondPerson,
            "{wider:?}"
        );
    }
    let narrower = Reach {
        most: DataClass::Public,
        ..own
    };
    assert_eq!(need_for_route(Some(own), narrower, several), Need::OnePerson);

    // The identity provider says who people are, not where code goes.
    let vouched = People {
        single_sign_on: true,
        ..several
    };
    assert_eq!(need_for_route(None, own, vouched), Need::SecondPerson);
    let one = People {
        members: 1,
        single_sign_on: false,
        shared: false,
    };
    assert_eq!(need_for_route(None, own, one), Need::OnePerson);
    // Removing everybody else doesn't make one person alone.
    assert_eq!(
        need_for_route(None, own, People { shared: true, ..one }),
        Need::SecondPerson
    );
}

#[test]
fn whoever_has_the_code_never_gets_the_link() {
    assert_eq!(may_share_link(Some("user:2"), "user:1"), Ok(()));
    assert_eq!(may_share_link(Some("user:2"), " user:2 "), Err(Refusal::HasTheCode));
    // Nobody had to agree, so there is no code.
    assert_eq!(may_share_link(None, "user:2"), Ok(()));
    assert_eq!(may_share_link(None, " "), Err(Refusal::Nameless));
}

#[test]
fn a_code_is_not_found_by_trying() {
    let (right, wrong) = (sha256(b"right"), sha256(b"wrong"));
    assert_eq!(try_code(Some(&right), &right, 0), Tried::Opens);
    assert_eq!(try_code(Some(&right), &right, CODE_TRIES - 1), Tried::Opens);
    assert_eq!(try_code(Some(&right), &wrong, 0), Tried::Wrong(CODE_TRIES - 1));
    assert_eq!(try_code(Some(&right), &wrong, CODE_TRIES - 1), Tried::Ended);
    // The right one comes too late.
    assert_eq!(try_code(Some(&right), &right, CODE_TRIES), Tried::Ended);
    assert_eq!(try_code(Some(&right), &right, u32::MAX), Tried::Ended);
    assert_eq!(try_code(None, &right, 0), Tried::Ended);
}
