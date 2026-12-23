//! Reads the input as a bundle and, if it parses, applies it to a small seal that has a
//! symlink pointing out of the tree. Whatever the bytes, the result is either the tree
//! the bundle promised or nothing at all, the seal never changes, and nothing appears
//! outside the tree.
#![no_main]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use tollgate_core::bundle::Bundle;
use tollgate_core::seal::Seal;
use tollgate_core::tree::Manifest;

fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("tollgate-fuzz-bundle-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sealed/src")).unwrap();
        fs::create_dir_all(root.join("outside")).unwrap();
        fs::write(root.join("sealed/src/lib.rs"), "pub fn add() {}\n").unwrap();
        fs::write(root.join("sealed/README.md"), "demo\n").unwrap();
        symlink(root.join("outside"), root.join("sealed/escape")).unwrap();
        root
    })
}

fuzz_target!(|data: &[u8]| {
    let Ok(bundle) = Bundle::from_bytes(data) else {
        return;
    };
    let root = root();
    let sealed = root.join("sealed");
    let manifest = Manifest::scan(&sealed).unwrap();
    let seal = Seal {
        base_commit: "0".repeat(40),
        included: Vec::new(),
        manifest: manifest.clone(),
        submodules: Vec::new(),
        dir: sealed.clone(),
    };
    let dest = root.join("dest");
    let _ = fs::remove_dir_all(&dest);
    match bundle.apply(&seal, &dest) {
        Ok(applied) => assert_eq!(applied.tree_hash(), bundle.tree_hash()),
        Err(_) => assert!(!dest.exists()),
    }
    assert_eq!(Manifest::scan(&sealed).unwrap(), manifest, "the seal changed");
    assert_eq!(
        fs::read_dir(root.join("outside")).unwrap().count(),
        0,
        "wrote outside the tree"
    );
    assert_eq!(
        Bundle::from_bytes(&bundle.to_bytes()).unwrap(),
        bundle,
        "bytes don't round-trip"
    );
});
