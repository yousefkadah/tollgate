//! Acceptance: only an answer the company's own Microsoft gave to this very attempt signs
//! someone in, one person at Microsoft opens one account, nobody among several chooses alone
//! which app lets people in, and somebody in charge always has a way in without it.

use tollgate_core::microsoft::{
    Account, Answer, AnswerRefused, Attempt, ConnectRefused, NoCompany, PERSONAL, accept, company_of, gives_passwords,
    id, issuer, may_come_in, may_connect, may_turn_off, need_for_app, password_returns, speaks_for,
};
use tollgate_core::people::Need;
use tollgate_core::solo::People;

const COMPANY: &str = "8eaef023-2b34-4da1-9baa-8bc8c9d6a490";
const OTHER: &str = "11111111-2222-4333-8444-555555555555";
const APP: &str = "6731de76-14a6-49ae-97bc-6eba6914391e";
const ADA: &str = "690222be-ff1a-4d56-abd1-7e4f7d38e474";
const NOW: u64 = 1_800_000_000;

fn answer() -> Answer {
    Answer {
        issuer: issuer(COMPANY),
        company: COMPANY.into(),
        apps: vec![APP.into()],
        person: ADA.into(),
        nonce: Some("this attempt".into()),
        expires_at: NOW + 3600,
    }
}

const ATTEMPT: Attempt<'static> = Attempt {
    company: COMPANY,
    app: APP,
    nonce: "this attempt",
    now: NOW,
};

#[test]
fn an_answer_to_this_attempt_says_who_it_is() {
    assert_eq!(accept(&answer(), &ATTEMPT), Ok(format!("{COMPANY}/{ADA}")));
}

#[test]
fn nothing_else_counts() {
    let refused = |change: fn(&mut Answer), why: AnswerRefused| {
        let mut answer = answer();
        change(&mut answer);
        assert_eq!(accept(&answer, &ATTEMPT), Err(why), "{answer:?}");
    };
    refused(|a| a.issuer = issuer(OTHER), AnswerRefused::OtherCompany);
    refused(
        |a| a.issuer = format!("https://login.example.com/{COMPANY}/v2.0"),
        AnswerRefused::OtherCompany,
    );
    // Both have to name the company: the issuer alone isn't enough, and neither is the claim.
    refused(|a| a.company = OTHER.into(), AnswerRefused::OtherCompany);
    refused(|a| a.company.clear(), AnswerRefused::OtherCompany);
    refused(|a| a.apps = vec![OTHER.into()], AnswerRefused::OtherApp);
    refused(|a| a.apps.push(OTHER.into()), AnswerRefused::OtherApp);
    refused(|a| a.apps.clear(), AnswerRefused::OtherApp);
    refused(|a| a.nonce = Some("another".into()), AnswerRefused::OtherAttempt);
    refused(|a| a.nonce = None, AnswerRefused::OtherAttempt);
    refused(|a| a.expires_at = NOW, AnswerRefused::Expired);
    refused(|a| a.person.clear(), AnswerRefused::NoPerson);
    refused(|a| a.person = "ada@example.com".into(), AnswerRefused::NoPerson);
}

#[test]
fn an_attempt_that_names_nothing_accepts_nothing() {
    let mut empty = answer();
    empty.nonce = Some(String::new());
    assert!(accept(&empty, &Attempt { nonce: "", ..ATTEMPT }).is_err());
    let mut empty = answer();
    empty.apps = vec![String::new()];
    assert!(accept(&empty, &Attempt { app: "", ..ATTEMPT }).is_err());
    let mut empty = answer();
    empty.issuer = issuer("");
    empty.company.clear();
    assert!(accept(&empty, &Attempt { company: "", ..ATTEMPT }).is_err());
}

#[test]
fn ids_are_the_same_in_either_case() {
    let loud = Answer {
        person: ADA.to_uppercase(),
        ..answer()
    };
    assert_eq!(accept(&loud, &ATTEMPT), Ok(format!("{COMPANY}/{ADA}")));
    assert_eq!(id(&format!("  {} ", APP.to_uppercase())), Some(APP.to_string()));
    for not_one in [
        "",
        "tollgate",
        "6731de76-14a6-49ae-97bc-6eba6914391",
        "6731de7614a649ae97bc6eba6914391e",
        "6731de76-14a6-49ae-97bc-6eba6914391g",
        "6731de76-14a6-49ae-97bc-6eba6914391e/..",
        "6731de76-14a649-ae-97bc-6eba6914391e",
    ] {
        assert_eq!(id(not_one), None, "{not_one}");
    }
}

#[test]
fn a_company_is_read_from_who_issues_its_answers() {
    assert_eq!(company_of(&issuer(COMPANY)), Ok(COMPANY.to_string()));
    // Anyone can make one of these for themselves, so it is no company's.
    assert_eq!(company_of(&issuer(PERSONAL)), Err(NoCompany::Personal));
    for unknown in [
        "https://login.microsoftonline.com/{tenantid}/v2.0",
        "https://login.microsoftonline.com/common/v2.0",
        "https://sts.windows.net/8eaef023-2b34-4da1-9baa-8bc8c9d6a490/",
        "",
    ] {
        assert_eq!(company_of(unknown), Err(NoCompany::Unknown), "{unknown}");
    }
}

#[test]
fn a_person_at_microsoft_opens_one_account_in_one_organization() {
    let own = Account {
        belongs: true,
        elsewhere: false,
        vouched_for: false,
        taken: false,
    };
    assert_eq!(may_connect(own), Ok(()));
    // Whoever looks after the company's Microsoft can sign in as anyone in it. That must not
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

#[test]
fn a_company_speaks_only_for_its_own_people() {
    assert!(speaks_for(COMPANY, &format!("{COMPANY}/{ADA}")));
    for other in [
        format!("{OTHER}/{ADA}"),
        format!("{COMPANY}{ADA}"),
        COMPANY.to_string(),
        String::new(),
    ] {
        assert!(!speaks_for(COMPANY, &other), "{other}");
    }
    assert!(!speaks_for("", &format!("/{ADA}")));
    // An account it opened once may belong to another organization by now.
    assert!(may_come_in(false).is_ok());
    assert!(may_come_in(true).is_err());
}

/// Whoever made an app at Microsoft can get its answers about anyone. One person who chose it
/// alone could be the second person everywhere.
#[test]
fn which_app_lets_people_in_takes_two_once_several_work_here() {
    let alone = People {
        members: 1,
        single_sign_on: false,
        shared: false,
    };
    assert_eq!(need_for_app(None, APP, alone), Need::OnePerson);
    assert_eq!(need_for_app(Some(APP), OTHER, alone), Need::OnePerson);
    for several in [
        People { members: 2, ..alone },
        // One left of several isn't alone.
        People { shared: true, ..alone },
    ] {
        assert_eq!(need_for_app(None, APP, several), Need::SecondPerson);
        assert_eq!(need_for_app(Some(APP), OTHER, several), Need::SecondPerson);
        assert_eq!(need_for_app(Some(APP), APP, several), Need::OnePerson);
    }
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
