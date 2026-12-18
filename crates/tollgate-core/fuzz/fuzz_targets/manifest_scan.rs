//! Builds a tree of files, directories and symlinks from the input, then checks that the
//! scanner lists exactly what was made, by content, without following any link, and
//! refuses a tree whose names it could misread.
#![no_main]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use arbitrary::Arbitrary;
use libfuzzer_sys::fuzz_target;
use tollgate_core::hash::sha256;
use tollgate_core::tree::{EntryKind, Manifest};

#[derive(Arbitrary, Debug)]
enum Node {
    File {
        name: String,
        bytes: Vec<u8>,
        executable: bool,
    },
    Link {
        name: String,
        target: String,
    },
    Dir {
        name: String,
        children: Vec<Node>,
    },
}

type Expected = BTreeMap<String, (EntryKind, Vec<u8>)>;

fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| std::env::temp_dir().join(format!("tollgate-fuzz-scan-{}", std::process::id())))
}

/// Whether the name can be created as a new entry. The lookup also skips names the file
/// system treats as one already made, such as case or Unicode variants on macOS.
fn usable(name: &str, dir: &Path) -> bool {
    !name.is_empty()
        && name.len() < 200
        && !matches!(name, "." | "..")
        && !name.contains(['/', '\0'])
        && fs::symlink_metadata(dir.join(name)).is_err()
}

fn build(nodes: &[Node], dir: &Path, prefix: &str, depth: usize, expected: &mut Expected) {
    for node in nodes {
        let name = match node {
            Node::File { name, .. } | Node::Link { name, .. } | Node::Dir { name, .. } => name,
        };
        if !usable(name, dir) {
            continue;
        }
        let path = dir.join(name);
        let relative = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        match node {
            Node::File { bytes, executable, .. } => {
                if fs::write(&path, bytes).is_err() {
                    continue;
                }
                let mode = if *executable { 0o755 } else { 0o644 };
                fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
                let kind = EntryKind::File {
                    executable: *executable,
                };
                expected.insert(relative, (kind, bytes.clone()));
            }
            Node::Link { target, .. } => {
                if target.is_empty() || target.contains('\0') || symlink(target, &path).is_err() {
                    continue;
                }
                expected.insert(relative, (EntryKind::Symlink, target.clone().into_bytes()));
            }
            Node::Dir { children, .. } if depth < 4 => {
                if fs::create_dir(&path).is_ok() {
                    build(children, &path, &relative, depth + 1, expected);
                }
            }
            Node::Dir { .. } => {}
        }
    }
}

fuzz_target!(|nodes: Vec<Node>| {
    let root = root();
    let _ = fs::remove_dir_all(root);
    fs::create_dir_all(root).unwrap();
    let mut expected = Expected::new();
    build(&nodes, root, "", 0, &mut expected);

    let misreadable = expected.keys().any(|path| path.contains('\\'));
    match Manifest::scan(root) {
        Err(_) => assert!(misreadable, "a valid tree failed to scan: {expected:?}"),
        Ok(manifest) => {
            assert!(!misreadable, "a name with a backslash was accepted");
            let found: Vec<&str> = manifest.iter().map(|(path, _)| path).collect();
            let wanted: Vec<&str> = expected.keys().map(String::as_str).collect();
            assert_eq!(found, wanted);
            for (path, entry) in manifest.iter() {
                let (kind, bytes) = &expected[path];
                assert_eq!(&entry.kind, kind, "{path}");
                assert_eq!(entry.digest, sha256(bytes), "{path}");
            }
        }
    }
    let _ = fs::remove_dir_all(root);
});
