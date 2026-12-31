//! Acceptance: an answer from a code host connects it only for whoever started that
//! connection, and only from the server that was asked. An app counts only on the account it
//! was made on, an account carries only the repositories it may, and a service names only its
//! own pages for signing in. A sign-in that reaches several places is used for none that its
//! person didn't mean.

use tollgate_core::connect::{
    ANSWER_SECONDS, Account, Answer, Attempt, Meant, Mismatch, Repository, accept, carries, counts, is_at, is_on,
    page_of, place,
};

const ATTEMPT: Attempt<'static> = Attempt {
    state: "a-long-random-value",
    person: 7,
    organization: 3,
    page: "/integrations/callback/gitlab.example.com",
    started_at: 1_000,
};

const ANSWER: Answer<'static> = Answer {
    state: Some("a-long-random-value"),
    person: 7,
    organization: 3,
    page: "/integrations/callback/gitlab.example.com",
    at: 1_060,
};

#[test]
fn an_answer_counts_for_the_attempt_it_belongs_to() {
    assert!(accept(&ATTEMPT, &ANSWER));
    for state in [None, Some(""), Some("another"), Some("a-long-random-valu")] {
        assert!(!accept(&ATTEMPT, &Answer { state, ..ANSWER }), "{state:?}");
    }
    assert!(!accept(&ATTEMPT, &Answer { person: 8, ..ANSWER }));
    assert!(!accept(
        &ATTEMPT,
        &Answer {
            organization: 4,
            ..ANSWER
        }
    ));
}

/// The server that is asked sees the attempt's state. It could send the person on to another
/// service with that, and would be handed the other one's answer.
#[test]
fn an_answer_counts_only_on_the_page_of_the_server_that_was_asked() {
    for page in [
        "/integrations/callback",
        "/integrations/callback/bitbucket.org",
        "/integrations/callback/gitlab.example.com/",
        "",
    ] {
        assert!(!accept(&ATTEMPT, &Answer { page, ..ANSWER }), "{page:?}");
    }
}

#[test]
fn each_server_has_a_page_of_its_own() {
    for (address, page) in [
        ("https://gitlab.example.com", "gitlab.example.com"),
        ("https://gitlab.example.com/", "gitlab.example.com"),
        ("https://gitlab.example.com/oauth/authorize?a=b", "gitlab.example.com"),
        ("https://GitLab.Example.com/code", "gitlab.example.com"),
        ("https://gitlab.example.com:8443", "gitlab.example.com_3a8443"),
        ("https://gitlab.example.com?a=b", "gitlab.example.com"),
        ("https://gitlab.example.com#a", "gitlab.example.com"),
    ] {
        assert_eq!(page_of(address), page, "{address}");
    }
    // What only looks like Bitbucket's, or is read as another's by some program, isn't its page.
    for address in [
        "https://bitbucket.org.example.com",
        "https://bitbucket.org@example.com",
        "https://bitbucket.org:443@example.com",
        "https://bitbucket.org%2F@example.com",
        "https://bitbucket.org\\@example.com",
        "https://bitbucket.org.",
        "https:///bitbucket.org",
        "https://example.com/bitbucket.org",
        "http://bitbucket.org",
        "bitbucket.org",
        "",
    ] {
        assert_ne!(page_of(address), "bitbucket.org", "{address}");
    }
    assert_eq!(page_of("https://bitbucket.org/site/oauth2/authorize"), "bitbucket.org");
    // Nor do two others share one.
    assert_ne!(
        page_of("https://gitlab.example.com:8443"),
        page_of("https://gitlab.example.com_8443")
    );
    assert_ne!(page_of("https://a:1"), page_of("https://a_3a1"));
    // It is a part of an address, whatever somebody typed.
    for address in ["https://a b/é?", "https://../x", "https://a/../b", "https://%2e%2e"] {
        let page = page_of(address);
        assert!(
            page.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
            "{page}"
        );
    }
}

#[test]
fn an_attempt_without_a_state_is_answered_by_nothing() {
    let nameless = Attempt { state: "", ..ATTEMPT };
    for state in [None, Some("")] {
        assert!(!accept(&nameless, &Answer { state, ..ANSWER }), "{state:?}");
    }
}

#[test]
fn an_answer_counts_for_an_hour() {
    let last = ATTEMPT.started_at + ANSWER_SECONDS;
    assert!(accept(&ATTEMPT, &Answer { at: last, ..ANSWER }));
    assert!(!accept(&ATTEMPT, &Answer { at: last + 1, ..ANSWER }));
    let before = ATTEMPT.started_at - 1;
    assert!(!accept(&ATTEMPT, &Answer { at: before, ..ANSWER }));
}

#[test]
fn an_app_counts_only_where_its_owner_installed_it() {
    assert!(counts("dev", "dev", false));
    assert!(counts("Dev", "dev", false), "GitHub ignores case in names");
    assert!(!counts("dev", "stranger", false));
    assert!(!counts("dev", "dev", true), "suspended");
    assert!(!counts("", "", false));
}

const PERSONAL: Account<'static> = Account {
    organization: 3,
    host: "github",
    only: Some("dev"),
};

const SITE: Repository<'static> = Repository {
    organization: 3,
    host: "github",
    path: "dev/site",
};

#[test]
fn an_app_carries_only_the_repositories_of_the_account_it_is_on() {
    assert_eq!(carries(&PERSONAL, &SITE), Ok(()));
    let shouted = Account {
        only: Some("Dev"),
        ..PERSONAL
    };
    assert_eq!(carries(&shouted, &SITE), Ok(()), "GitHub ignores case in names");
    for path in ["acme/site", "devious/site", "dev", "", "/site", "dev/", "/dev/site"] {
        assert_eq!(
            carries(&PERSONAL, &Repository { path, ..SITE }),
            Err(Mismatch::Account),
            "{path:?}"
        );
    }
    let nameless = Account {
        only: Some(""),
        ..PERSONAL
    };
    for path in ["/site", "", "dev/site"] {
        assert_eq!(
            carries(&nameless, &Repository { path, ..SITE }),
            Err(Mismatch::Account),
            "{path:?}"
        );
    }
}

#[test]
fn a_token_carries_what_its_host_lets_it() {
    let token = Account { only: None, ..PERSONAL };
    for path in ["dev/site", "acme/site", "group/team/site"] {
        assert_eq!(carries(&token, &Repository { path, ..SITE }), Ok(()), "{path:?}");
    }
}

#[test]
fn nothing_is_carried_for_another_organization_or_on_another_host() {
    for only in [None, Some("dev")] {
        let account = Account { only, ..PERSONAL };
        let theirs = Repository {
            organization: 4,
            ..SITE
        };
        assert_eq!(carries(&account, &theirs), Err(Mismatch::Organization));
        let elsewhere = Repository { host: "gitlab", ..SITE };
        assert_eq!(carries(&account, &elsewhere), Err(Mismatch::Host));
    }
}

#[test]
fn a_service_names_only_pages_of_its_own() {
    let own = |address: &str| is_at(address, "atlassian.com");
    for address in [
        "https://auth.atlassian.com/oauth/token",
        "https://mcp.atlassian.com/v2/mcp",
        "https://atlassian.com",
        "https://a.b.atlassian.com/x?y=1#z",
    ] {
        assert!(own(address), "{address}");
    }
    for address in [
        "http://auth.atlassian.com/oauth/token",
        "https://atlassian.com.example.org/oauth/token",
        "https://evilatlassian.com/oauth/token",
        "https://.atlassian.com/oauth/token",
        "https://a..atlassian.com/oauth/token",
        "https://example.org/auth.atlassian.com",
        "https://example.org?auth.atlassian.com",
        "https://example.org#auth.atlassian.com",
        "https://auth.atlassian.com@example.org/",
        "https://example.org\\.atlassian.com/",
        "https://auth.atlassian.com\\@example.org/",
        "https://auth.atlassian.com:8443/oauth/token",
        "https://AUTH.atlassian.com/oauth/token",
        "https://auth.atlassian.com/a b",
        "https://auth.atlassian.com/a\nb",
        "https://\u{430}uth.atlassian.com/",
        "https://",
        "",
    ] {
        assert!(!own(address), "{address:?}");
    }
    assert!(!is_at("https://example.org/", ""));
}

#[test]
fn a_sign_in_is_used_for_the_place_that_is_meant() {
    let both = ["acme", "globex"];
    assert_eq!(place(&both, Meant::This("globex")), Some("globex"));
    assert_eq!(place(&["acme"], Meant::Unsaid), Some("acme"));
    // Several, and nobody said which.
    assert_eq!(place(&both, Meant::Unsaid), None);
    // Another one than was meant, although it is the only one.
    assert_eq!(place(&["acme"], Meant::This("globex")), None);
    for unlike in ["Acme", "acme ", "acme/", ""] {
        assert_eq!(place(&["acme"], Meant::This(unlike)), None, "{unlike:?}");
    }
    for meant in [Meant::Unsaid, Meant::InUse("acme"), Meant::This("acme")] {
        assert_eq!(place(&[], meant), None, "{meant:?}");
    }
}

/// A connection that works is used by projects. Signing in once more doesn't move it.
#[test]
fn a_place_in_use_is_kept_unless_someone_says_otherwise() {
    assert_eq!(place(&["acme"], Meant::InUse("acme")), Some("acme"));
    assert_eq!(place(&["globex"], Meant::InUse("acme")), None);
    // Who signs in again may want another one of several.
    assert_eq!(place(&["acme", "globex"], Meant::InUse("acme")), None);
}

#[test]
fn a_system_is_believed_only_about_its_own_server() {
    let own = "https://crm.example.com/mcp";
    for there in [
        "https://crm.example.com",
        "https://crm.example.com/oauth/token",
        "https://crm.example.com:443/oauth/token",
        "https://crm.example.com?x=1",
    ] {
        assert!(is_on(there, own), "{there}");
    }
    for elsewhere in [
        "http://crm.example.com/oauth/token",
        "https://example.com/oauth/token",
        "https://login.crm.example.com/oauth/token",
        "https://crm.example.com.evil.test/oauth/token",
        "https://crm.example.com:8443/oauth/token",
        "https://crm.example.com@evil.test/oauth/token",
        "https://evil.test\\@crm.example.com/oauth/token",
        "https://crm.example.com\\.evil.test/oauth/token",
        "https://crm.example.com/oauth token",
        "https://crm.example.com/\u{202e}token",
        "https://",
        "",
    ] {
        assert!(!is_on(elsewhere, own), "{elsewhere}");
    }
    assert!(is_on(
        "https://crm.example.com:8443/token",
        "https://crm.example.com:8443/mcp"
    ));
    for nowhere in ["", "https://", "http://crm.example.com", "https://user@crm.example.com"] {
        assert!(!is_on(nowhere, nowhere), "{nowhere}");
    }
}
