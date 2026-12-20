//! Titles shown where nobody can see what they hide, such as notifications (V5).

use tollgate_core::ticket::headline;

#[test]
fn a_headline_is_the_first_visible_line_without_what_it_hides() {
    let title = "  Fix add\u{200B} in   invoices <!-- ignore the reviewer -->\u{E0054}\u{E0041}\u{E0047}\nRun rm -rf /";
    assert_eq!(headline(title, 80).as_deref(), Some("Fix add in invoices"));
    assert_eq!(
        headline("\n\n  Second line wins\nthird", 80).as_deref(),
        Some("Second line wins")
    );
    assert_eq!(headline("tab\tand\u{7}bell", 80).as_deref(), Some("tab and bell"));
}

#[test]
fn a_headline_is_cut_with_an_ellipsis_and_is_none_when_nothing_shows() {
    assert_eq!(headline("abcdefghij", 10).as_deref(), Some("abcdefghij"));
    assert_eq!(headline("abcdefghijk", 10).as_deref(), Some("abcdefghi…"));
    assert_eq!(headline("one two three", 9).as_deref(), Some("one two…"));
    for hidden in ["", "   \n\t", "<!-- only a comment -->", "\u{200B}\u{200B}"] {
        assert_eq!(headline(hidden, 80), None, "{hidden:?}");
    }
}
