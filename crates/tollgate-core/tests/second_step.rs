//! Acceptance: the second step of a sign-in shows the codes every authenticator app shows,
//! takes each of them once, and makes whoever guesses wait.

use tollgate_core::second_step::{code, opens, steps, waits};

#[test]
fn a_hash_reads_as_the_code_every_app_shows() {
    // The example of RFC 4226, 5.4.
    let mac = [
        0x1f, 0x86, 0x98, 0x69, 0x0e, 0x02, 0xca, 0x16, 0x61, 0x85, 0x50, 0xef, 0x7f, 0x19, 0xda, 0x8e, 0x94, 0x5b,
        0x55, 0x5a,
    ];
    assert_eq!(code(&mac).as_deref(), Some("872921"));
    assert_eq!(
        code(&[0; 20]).as_deref(),
        Some("000000"),
        "short numbers keep their zeros"
    );
    assert_eq!(code(&mac[..19]), None);
}

#[test]
fn only_codes_of_about_now_count() {
    assert_eq!(steps(59), [0, 1, 2]);
    assert_eq!(steps(60), [1, 2, 3]);
    assert_eq!(steps(0), [0, 0, 1]);
}

#[test]
fn a_code_opens_once() {
    let expected = [(9, "111111".to_string()), (10, "222222".into()), (11, "333333".into())];
    assert_eq!(opens("222222", &expected, None), Some(10));
    assert_eq!(opens("222 222", &expected, None), Some(10), "as apps show it");
    assert_eq!(opens("222222", &expected, Some(9)), Some(10));
    assert_eq!(opens("222222", &expected, Some(10)), None, "used before");
    assert_eq!(
        opens("111111", &expected, Some(10)),
        None,
        "from before the last one used"
    );
    assert_eq!(opens("333333", &expected, Some(10)), Some(11));
}

#[test]
fn anything_else_opens_nothing() {
    let expected = [(10, "222222".to_string())];
    for given in ["", "22222", "2222222", "22222a", "٢٢٢٢٢٢", "000000"] {
        assert_eq!(opens(given, &expected, None), None, "{given}");
    }
    assert_eq!(opens("222222", &[], None), None);
}

#[test]
fn the_password_is_asked_for_again_after_a_while() {
    assert!(waits(1000, 1000));
    assert!(waits(1000, 1000 + 599));
    assert!(!waits(1000, 1000 + 600));
    assert!(!waits(2000, 1000), "from the future");
}
