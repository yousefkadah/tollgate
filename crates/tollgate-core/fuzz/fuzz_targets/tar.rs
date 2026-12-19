//! Reads the input as a tar archive of a tree, as a hosted sandbox sends one back. If it
//! reads, it unpacks to exactly the tree it promised and survives another trip through
//! tar; if it doesn't unpack, nothing is left. Nothing ever appears outside the tree.
#![no_main]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use tollgate_core::bundle::Bundle;

fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("tollgate-fuzz-tar-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("outside")).unwrap();
        root
    })
}

fuzz_target!(|data: &[u8]| {
    let Ok(bundle) = Bundle::from_tar(data) else {
        return;
    };
    let root = root();
    let dest = root.join("dest");
    let _ = fs::remove_dir_all(&dest);
    match bundle.unpack(&dest) {
        Ok(unpacked) => assert_eq!(unpacked.tree_hash(), bundle.tree_hash()),
        Err(_) => assert!(!dest.exists()),
    }
    assert_eq!(fs::read_dir(root.join("outside")).unwrap().count(), 0, "wrote outside the tree");
    let again = Bundle::from_tar(&bundle.to_tar().unwrap()).unwrap();
    assert_eq!(again.tree_hash(), bundle.tree_hash(), "a tree doesn't survive another trip");
});
