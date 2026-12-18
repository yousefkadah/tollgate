//! A normalized path is clean and normalizing it again changes nothing.
#![no_main]

use libfuzzer_sys::fuzz_target;
use tollgate_core::glob::normalize_path;

fuzz_target!(|input: &str| {
    let Ok(path) = normalize_path(input) else {
        return;
    };
    assert!(!path.is_empty());
    assert!(!path.starts_with('/') && !path.ends_with('/'));
    assert!(!path.contains('\\') && !path.contains('\0'));
    assert!(path.split('/').all(|segment| !matches!(segment, "" | "." | "..")));
    assert_eq!(normalize_path(&path).ok().as_deref(), Some(path.as_str()));
});
