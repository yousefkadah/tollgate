//! Acceptance: whoever proposed a rule change may approve it themselves only while no one
//! else could. Anyone else in the organization, or single sign-on, brings back the need
//! for a second person.

use tollgate_core::solo::{ApprovedBy, People, Refusal, Source, approve_rules, may_add_project};

const ALONE: People = People {
    members: 1,
    single_sign_on: false,
    shared: false,
};

fn people(members: u64) -> People {
    People { members, ..ALONE }
}

#[test]
fn a_second_person_may_always_approve() {
    for people in [
        people(2),
        people(40),
        People {
            members: 2,
            single_sign_on: true,
            shared: false,
        },
    ] {
        assert_eq!(approve_rules("user:1", "user:2", people), Ok(ApprovedBy::SecondPerson));
    }
}

#[test]
fn only_someone_alone_approves_what_they_proposed() {
    assert_eq!(approve_rules("user:1", "user:1", ALONE), Ok(ApprovedBy::Proposer));
    assert_eq!(
        approve_rules("user:1", " user:1 ", people(2)),
        Err(Refusal::SecondPersonNeeded)
    );
    // Nobody counted is a mistake, never a person alone.
    assert_eq!(
        approve_rules("user:1", "user:1", people(0)),
        Err(Refusal::SecondPersonNeeded)
    );
    // Single sign-on drops a membership when someone leaves a group, and adds one when
    // they join, so one member left there doesn't mean one person.
    let left = People {
        single_sign_on: true,
        ..ALONE
    };
    assert_eq!(
        approve_rules("user:1", "user:1", left),
        Err(Refusal::SecondPersonNeeded)
    );
    // Nor does removing everybody else.
    let last = People { shared: true, ..ALONE };
    assert_eq!(
        approve_rules("user:1", "user:1", last),
        Err(Refusal::SecondPersonNeeded)
    );
    assert_eq!(
        may_add_project(last, Source::CodeHost, 1),
        Err(Refusal::ProjectsNeedTheCommand)
    );
}

#[test]
fn an_approval_names_who_gave_it() {
    for (proposer, approver) in [("", ""), ("user:1", " "), (" ", "user:1")] {
        assert_eq!(approve_rules(proposer, approver, ALONE), Err(Refusal::Nameless));
    }
}

#[test]
fn only_someone_alone_adds_a_project_from_the_console() {
    assert_eq!(may_add_project(ALONE, Source::CodeHost, 1), Ok(()));
    assert_eq!(may_add_project(ALONE, Source::CodeHost, 9), Ok(()));
    assert_eq!(
        may_add_project(people(2), Source::CodeHost, 2),
        Err(Refusal::ProjectsNeedTheCommand)
    );
    assert_eq!(
        may_add_project(people(2), Source::Folder, 2),
        Err(Refusal::ProjectsNeedTheCommand)
    );
}

#[test]
fn folders_on_this_computer_are_only_for_its_one_account() {
    assert_eq!(may_add_project(ALONE, Source::Folder, 1), Ok(()));
    // Someone else has an account here, so the folder may be theirs.
    assert_eq!(
        may_add_project(ALONE, Source::Folder, 2),
        Err(Refusal::FolderOnSharedComputer)
    );
    assert_eq!(
        may_add_project(ALONE, Source::Folder, 0),
        Err(Refusal::FolderOnSharedComputer)
    );
}
