//! Any pattern compiles or fails cleanly, and a literal path covers itself and what is
//! beneath it, never a sibling that merely shares its first letters or its parent.
#![no_main]

use libfuzzer_sys::fuzz_target;
use tollgate_core::glob::{Pattern, normalize_path};

fuzz_target!(|input: (&str, &str)| {
    let (pattern, path) = input;
    let Ok(path) = normalize_path(path) else {
        let _ = Pattern::new(pattern);
        return;
    };
    if let Ok(pattern) = Pattern::new(pattern) {
        pattern.matches(&path);
    }
    assert!(Pattern::new("**").unwrap().matches(&path));
    if !path.contains(['*', '?']) {
        let literal = Pattern::new(&path).unwrap();
        assert!(literal.matches(&path));
        assert!(literal.matches(&format!("{path}/child")));
        assert!(!literal.matches(&format!("{path}x")));
        if let Some((parent, _)) = path.rsplit_once('/') {
            assert!(!literal.matches(parent));
        }
    }
});
