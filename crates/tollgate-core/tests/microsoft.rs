//! Acceptance: only an answer the company's own Microsoft gave to this very attempt signs
//! someone in.

use tollgate_core::microsoft::{
    Answer, AnswerRefused, Attempt, NoCompany, PERSONAL, accept, company_of, id, issuer, speaks_for,
};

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
}
