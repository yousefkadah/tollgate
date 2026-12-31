//! Acceptance: only an active member of the company's own organization at GitHub comes in, and is
//! known by numbers that never change hands.

use tollgate_core::github::{Place, Refused, Said, accept, speaks_for};

const COMPANY: u64 = 4_242;
const OTHER: u64 = 4_243;
const ADA: u64 = 1_815;

const SAID: Said = Said {
    person: ADA,
    place: Some(PLACE),
};
const PLACE: Place = Place {
    person: Some(ADA),
    organization: COMPANY,
    member: true,
    active: true,
};

#[test]
fn a_member_is_known_by_numbers() {
    assert_eq!(accept(SAID, COMPANY), Ok("github.com/4242/1815".to_string()));
    let unnamed = Place { person: None, ..PLACE };
    assert!(
        accept(
            Said {
                place: Some(unnamed),
                ..SAID
            },
            COMPANY
        )
        .is_ok()
    );
}

#[test]
fn nobody_else_comes_in() {
    let refused = |said: Said, why: Refused| assert_eq!(accept(said, COMPANY), Err(why), "{said:?}");
    // Anyone can have an account at GitHub.
    refused(Said { place: None, ..SAID }, Refused::NoMember);
    let place = |place: Place| Said {
        place: Some(place),
        ..SAID
    };
    refused(place(Place { active: false, ..PLACE }), Refused::OnlyInvited);
    // Somebody outside who only pays the bills isn't one of the company's people.
    refused(place(Place { member: false, ..PLACE }), Refused::NoMember);
    // The organization's name went to someone else, who made their own one with it.
    refused(
        place(Place {
            organization: OTHER,
            ..PLACE
        }),
        Refused::NoMember,
    );
    refused(
        place(Place {
            person: Some(7),
            ..PLACE
        }),
        Refused::NoMember,
    );
    refused(Said { person: 0, ..SAID }, Refused::NoPerson);
    let nowhere = place(Place {
        organization: 0,
        ..PLACE
    });
    assert_eq!(accept(nowhere, 0), Err(Refused::NoMember));
}

#[test]
fn an_organization_speaks_only_for_its_own_members() {
    let ada = accept(SAID, COMPANY).unwrap();
    assert!(speaks_for(COMPANY, &ada));
    for (organization, identity) in [
        (OTHER, ada.as_str()),
        (424, ada.as_str()),
        (COMPANY, "github.com/4242/"),
        (COMPANY, "github.com/4242"),
        (COMPANY, "github.com/4242/1815/7"),
        (COMPANY, "github.example.com/4242/1815"),
        (COMPANY, ""),
        (0, "github.com/0/1815"),
    ] {
        assert!(!speaks_for(organization, identity), "{organization} {identity}");
    }
}
