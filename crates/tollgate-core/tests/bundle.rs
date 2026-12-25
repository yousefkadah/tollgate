//! Bundles carry a sealed tree to a worker and the agent's changes back. The worker may
//! be compromised, so every way of reading one is tested against hostile bytes.

mod common;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use common::{TempDir, write};
use tollgate_core::Error;
use tollgate_core::bundle::Bundle;
use tollgate_core::hash::{Digest, sha256};
use tollgate_core::seal::Seal;
use tollgate_core::tree::{Change, ChangeKind, Entry, EntryKind, Manifest};

fn seal_of(dir: &Path) -> Seal {
    Seal {
        base_commit: "0".repeat(40),
        included: Vec::new(),
        manifest: Manifest::scan(dir).unwrap(),
        submodules: Vec::new(),
        dir: dir.to_path_buf(),
    }
}

/// A base tree with a file, an executable, a symlink, and files that will turn into
/// directories and back.
fn base(root: &Path) {
    write(root, "src/lib.rs", "pub fn add() {}\n");
    write(root, "run.sh", "#!/bin/sh\n");
    fs::set_permissions(root.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    write(root, "notes", "a file that becomes a directory\n");
    write(root, "docs/old/readme.md", "a directory that becomes a file\n");
    write(root, "gone.txt", "deleted\n");
    symlink("src/lib.rs", root.join("lib")).unwrap();
}

// The changes an agent makes come back exactly: new, changed, deleted, executable or
// not, symlinks, and paths that switch between file and directory.
#[test]
fn changes_round_trip_to_the_same_tree() {
    let dir = TempDir::new("bundle-round-trip");
    let (sealed, work, copy) = (
        dir.path().join("sealed"),
        dir.path().join("work"),
        dir.path().join("copy"),
    );
    fs::create_dir(&sealed).unwrap();
    base(&sealed);
    let seal = seal_of(&sealed);
    seal.restore(&work).unwrap();

    write(&work, "src/lib.rs", "pub fn add(a: i32, b: i32) -> i32 { a + b }\n");
    fs::set_permissions(work.join("run.sh"), fs::Permissions::from_mode(0o644)).unwrap();
    fs::remove_file(work.join("notes")).unwrap();
    write(&work, "notes/today.md", "now a directory\n");
    fs::remove_dir_all(work.join("docs/old")).unwrap();
    write(&work, "docs/old", "now a file\n");
    fs::remove_file(work.join("gone.txt")).unwrap();
    fs::remove_file(work.join("lib")).unwrap();
    symlink("../elsewhere", work.join("lib")).unwrap();
    fs::write(work.join("binary.bin"), [0u8, 159, 146, 150, 255]).unwrap();

    let bundle = Bundle::changes(&seal.manifest, &work).unwrap();
    assert_eq!(bundle.len(), 9);
    let read = Bundle::from_bytes(&bundle.to_bytes()).unwrap();
    assert_eq!(read, bundle);
    let applied = read.apply(&seal, &copy).unwrap();
    assert_eq!(applied, Manifest::scan(&work).unwrap());
    assert_eq!(applied.tree_hash(), bundle.tree_hash());
    assert_eq!(fs::read_link(copy.join("lib")).unwrap().to_str(), Some("../elsewhere"));
}

// Where the disk ignores letter case, as on macOS, a folder that is still there would keep its
// old name.
#[test]
fn a_rename_in_letter_case_alone_comes_back() {
    let dir = TempDir::new("bundle-letter-case");
    let (sealed, work, copy) = (
        dir.path().join("sealed"),
        dir.path().join("work"),
        dir.path().join("copy"),
    );
    fs::create_dir(&sealed).unwrap();
    for file in ["Docs/deep/a.md", "Docs/b.md", "src/Foo.rs", "src/bar.rs"] {
        write(&sealed, file, file);
    }
    let seal = seal_of(&sealed);
    seal.restore(&work).unwrap();
    fs::rename(work.join("Docs"), work.join("docs")).unwrap();
    fs::rename(work.join("src/Foo.rs"), work.join("src/foo.rs")).unwrap();

    let bundle = Bundle::from_bytes(&Bundle::changes(&seal.manifest, &work).unwrap().to_bytes()).unwrap();
    let applied = bundle.apply(&seal, &copy).unwrap();
    let paths: Vec<&str> = applied.iter().map(|(path, _)| path).collect();
    assert_eq!(paths, ["docs/b.md", "docs/deep/a.md", "src/bar.rs", "src/foo.rs"]);
}

// A whole tree goes to a worker the same way, and unpacks to exactly the seal.
#[test]
fn a_whole_tree_unpacks_to_the_seal() {
    let dir = TempDir::new("bundle-tree");
    let (sealed, unpacked) = (dir.path().join("sealed"), dir.path().join("unpacked"));
    fs::create_dir(&sealed).unwrap();
    base(&sealed);
    let seal = seal_of(&sealed);

    let bundle = Bundle::from_bytes(&Bundle::tree(&sealed).unwrap().to_bytes()).unwrap();
    assert_eq!(bundle.tree_hash(), seal.tree_hash());
    assert_eq!(bundle.unpack(&unpacked).unwrap(), seal.manifest);

    let unchanged = Bundle::changes(&seal.manifest, &sealed).unwrap();
    assert!(unchanged.is_empty());
}

// Every cut of a real bundle is refused, and so is one extra byte. Nothing panics.
#[test]
fn a_bundle_cut_short_or_run_long_is_refused() {
    let dir = TempDir::new("bundle-cut");
    let sealed = dir.path().join("sealed");
    fs::create_dir(&sealed).unwrap();
    base(&sealed);
    let bytes = Bundle::tree(&sealed).unwrap().to_bytes();
    for end in 0..bytes.len() {
        assert!(Bundle::from_bytes(&bytes[..end]).is_err(), "cut at {end}");
    }
    let mut long = bytes.clone();
    long.push(0);
    assert!(matches!(Bundle::from_bytes(&long), Err(Error::InvalidBundle { .. })));
}

/// A bundle written by hand, as a compromised worker could send it.
fn forged(tree: Digest, entries: &[(&str, u8, &[u8])]) -> Vec<u8> {
    let mut out = b"tollgate-bundle 1\n".to_vec();
    out.extend_from_slice(&tree.0);
    out.extend_from_slice(&(entries.len() as u64).to_be_bytes());
    for (path, kind, content) in entries {
        out.extend_from_slice(&(path.len() as u32).to_be_bytes());
        out.extend_from_slice(path.as_bytes());
        out.push(*kind);
        if *kind != 0 {
            out.extend_from_slice(&(content.len() as u64).to_be_bytes());
            out.extend_from_slice(content);
        }
    }
    out
}

// Paths that aren't clean, that repeat or come out of order, unknown kinds and absurd
// counts are refused before anything is written.
#[test]
fn hostile_entries_are_refused_on_reading() {
    let tree = Digest([0; 32]);
    for path in ["../x", "/etc/passwd", "a//b", "a/./b", "a\\b", "a/", "", "nul\0byte"] {
        assert!(
            Bundle::from_bytes(&forged(tree, &[(path, 1, b"x")])).is_err(),
            "{path:?}"
        );
    }
    let repeated = forged(tree, &[("a", 1, b"x"), ("a", 1, b"y")]);
    assert!(matches!(
        Bundle::from_bytes(&repeated),
        Err(Error::InvalidBundle { .. })
    ));
    let unordered = forged(tree, &[("b", 1, b"x"), ("a", 1, b"y")]);
    assert!(matches!(
        Bundle::from_bytes(&unordered),
        Err(Error::InvalidBundle { .. })
    ));
    assert!(Bundle::from_bytes(&forged(tree, &[("a", 9, b"x")])).is_err());
    for target in [&b""[..], b"a\0b", &[0xff, 0xfe]] {
        assert!(Bundle::from_bytes(&forged(tree, &[("link", 3, target)])).is_err());
    }
    let mut huge = b"tollgate-bundle 1\n".to_vec();
    huge.extend_from_slice(&tree.0);
    huge.extend_from_slice(&u64::MAX.to_be_bytes());
    assert!(matches!(Bundle::from_bytes(&huge), Err(Error::InvalidBundle { .. })));
    let mut long_content = forged(tree, &[("a", 1, b"")]);
    let at = long_content.len() - 8;
    long_content[at..].copy_from_slice(&u64::MAX.to_be_bytes());
    assert!(matches!(
        Bundle::from_bytes(&long_content),
        Err(Error::InvalidBundle { .. })
    ));
}

// A bundle can't write through a symlink, whether the seal has it or the bundle makes
// it, can't delete what isn't there, and can't promise one tree and give another. Each
// refusal leaves nothing behind, and nothing outside the tree changes.
#[test]
fn hostile_bundles_never_write_outside_the_tree() {
    let dir = TempDir::new("bundle-hostile");
    let (sealed, outside) = (dir.path().join("sealed"), dir.path().join("outside"));
    fs::create_dir(&sealed).unwrap();
    fs::create_dir(&outside).unwrap();
    write(&sealed, "src/lib.rs", "pub fn add() {}\n");
    symlink(&outside, sealed.join("escape")).unwrap();
    let seal = seal_of(&sealed);
    // The tree the attack claims to give, worked out from the manifest alone, so only
    // the attack itself can fail.
    let promised = |entries: &[(&str, u8, &[u8])]| {
        let changes: Vec<Change> = entries
            .iter()
            .map(|(path, kind, content)| Change {
                path: path.to_string(),
                kind: if *kind == 0 {
                    ChangeKind::Deleted
                } else {
                    ChangeKind::Added
                },
                before: seal.manifest.get(path).copied(),
                after: (*kind != 0).then(|| Entry {
                    kind: match kind {
                        3 => EntryKind::Symlink,
                        _ => EntryKind::File { executable: *kind == 2 },
                    },
                    digest: sha256(content),
                    size: content.len() as u64,
                }),
            })
            .collect();
        seal.manifest.apply(&changes).tree_hash()
    };

    let attacks: [&[(&str, u8, &[u8])]; 4] = [
        &[("escape/planted", 1, b"pwned")],
        &[("made", 3, b"../outside"), ("made/planted", 1, b"pwned")],
        &[("src/lib.rs/x", 1, b"pwned")],
        &[("missing.txt", 0, b"")],
    ];
    for (n, entries) in attacks.iter().enumerate() {
        let dest = dir.path().join(format!("dest-{n}"));
        let bundle = Bundle::from_bytes(&forged(promised(entries), entries)).unwrap();
        let refused = bundle.apply(&seal, &dest);
        assert!(
            matches!(refused, Err(Error::InvalidPath { .. })),
            "attack {n}: {refused:?}"
        );
        assert!(!dest.exists(), "attack {n} left its tree behind");
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0, "attack {n} wrote outside");
    }

    let lying = Bundle::from_bytes(&forged(Digest([7; 32]), &[("src/new.rs", 1, b"x")])).unwrap();
    let dest = dir.path().join("dest-lying");
    assert!(matches!(lying.apply(&seal, &dest), Err(Error::TreeMismatch { .. })));
    assert!(!dest.exists());

    let deleting = Bundle::from_bytes(&forged(Digest([0; 32]), &[("src/lib.rs", 0, b"")])).unwrap();
    let dest = dir.path().join("dest-unpack");
    let refused = deleting.unpack(&dest);
    assert!(
        matches!(refused, Err(Error::InvalidPath { .. })),
        "a whole tree deletes nothing: {refused:?}"
    );
    assert!(!dest.exists());
}

// A directory is replaced by a file only once everything in it was deleted.
#[test]
fn a_directory_that_still_holds_files_is_not_replaced() {
    let dir = TempDir::new("bundle-dir");
    let sealed = dir.path().join("sealed");
    fs::create_dir(&sealed).unwrap();
    write(&sealed, "docs/a.md", "a\n");
    write(&sealed, "docs/b.md", "b\n");
    let seal = seal_of(&sealed);
    // It promises the tree it would give if the directory went with everything in it.
    let mut wiped = Manifest::new();
    let file = Entry {
        kind: EntryKind::File { executable: false },
        digest: sha256(b"file"),
        size: 4,
    };
    wiped.insert("docs", file).unwrap();
    let entries: &[(&str, u8, &[u8])] = &[("docs", 1, b"file"), ("docs/a.md", 0, b"")];
    let bundle = Bundle::from_bytes(&forged(wiped.tree_hash(), entries)).unwrap();
    let dest = dir.path().join("dest");
    let refused = bundle.apply(&seal, &dest);
    assert!(matches!(refused, Err(Error::InvalidPath { .. })), "{refused:?}");
    assert!(!dest.exists());
    assert_eq!(fs::read_to_string(sealed.join("docs/b.md")).unwrap(), "b\n");
}
