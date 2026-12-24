//! Sealing: the source an agent starts from is one commit's exact tree, plus only the
//! uncommitted paths a person named.

mod common;

use std::fs;

use common::{TempDir, commit_all, demo_repo, git, read, write};
use tollgate_core::Error;
use tollgate_core::hash::sha256;
use tollgate_core::seal::Seal;
use tollgate_core::tree::Manifest;

// Acceptance (M2): the sealed tree hash is identical across two seals of the same commit.
#[test]
fn sealing_the_same_commit_twice_gives_the_same_tree_hash() {
    let (repo, commit) = demo_repo();
    let out = TempDir::new("seals");

    let first = Seal::create(repo.path(), &commit, &[], &out.path().join("first")).unwrap();
    assert_eq!(first.base_commit, commit);
    assert_eq!(first.manifest.len(), 3);
    assert_eq!(
        read(&out.path().join("first"), "src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 { a - b }\n"
    );

    // Uncommitted edits, untracked files and a later commit do not change the seal.
    write(repo.path(), "src/lib.rs", "dirty\n");
    write(repo.path(), "notes.txt", "untracked\n");
    let second = Seal::create(repo.path(), &commit, &[], &out.path().join("second")).unwrap();

    let clone = out.path().join("clone");
    git(out.path(), &["clone", "-q", repo.path().to_str().unwrap(), "clone"]);
    write(&clone, "README.md", "# changed later\n");
    commit_all(&clone, "later");
    let third = Seal::create(&clone, &commit, &[], &out.path().join("third")).unwrap();

    assert_eq!(first.tree_hash(), second.tree_hash());
    assert_eq!(first.tree_hash(), third.tree_hash());
    assert!(first.included.is_empty());
}

#[test]
fn a_branch_name_resolves_to_its_full_commit() {
    let (repo, commit) = demo_repo();
    let out = TempDir::new("seals");
    let seal = Seal::create(repo.path(), "main", &[], &out.path().join("seal")).unwrap();
    assert_eq!(seal.base_commit, commit);
}

#[test]
fn only_the_uncommitted_paths_a_person_names_are_sealed() {
    let (repo, commit) = demo_repo();
    let out = TempDir::new("seals");
    let committed = Seal::create(repo.path(), &commit, &[], &out.path().join("committed")).unwrap();

    write(
        repo.path(),
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    );
    write(repo.path(), "docs/new.md", "untracked\n");
    fs::remove_file(repo.path().join("README.md")).unwrap();

    let edit = out.path().join("edit");
    let seal = Seal::create(repo.path(), &commit, &["src/lib.rs"], &edit).unwrap();
    assert_eq!(seal.included, ["src/lib.rs"]);
    assert_eq!(
        read(&edit, "src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n"
    );
    assert!(!edit.join("docs/new.md").exists(), "untracked files need to be named");
    assert!(edit.join("README.md").exists(), "a deletion needs to be named too");
    assert_ne!(seal.tree_hash(), committed.tree_hash());

    let others = out.path().join("others");
    let seal = Seal::create(
        repo.path(),
        &commit,
        &["./docs/new.md", "README.md", "docs/new.md"],
        &others,
    )
    .unwrap();
    assert_eq!(seal.included, ["README.md", "docs/new.md"]);
    assert_eq!(read(&others, "docs/new.md"), "untracked\n");
    assert!(!others.join("README.md").exists());
    assert_eq!(
        read(&others, "src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 { a - b }\n"
    );
}

#[test]
fn export_attributes_in_the_repo_do_not_change_the_seal() {
    let (repo, _) = demo_repo();
    write(
        repo.path(),
        ".gitattributes",
        "tests/** export-ignore\nversion.txt export-subst\n",
    );
    write(repo.path(), "version.txt", "$Format:%H$\n");
    let commit = commit_all(repo.path(), "attributes");

    let out = TempDir::new("seals");
    let sealed = out.path().join("seal");
    Seal::create(repo.path(), &commit, &[], &sealed).unwrap();
    assert_eq!(read(&sealed, "tests/add.rs"), "assert_eq!(add(2, 2), 4);\n");
    assert_eq!(read(&sealed, "version.txt"), "$Format:%H$\n");
}

#[cfg(unix)]
#[test]
fn symlinks_and_execute_bits_survive_sealing() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    use tollgate_core::tree::EntryKind;

    let (repo, _) = demo_repo();
    write(repo.path(), "run.sh", "#!/bin/sh\necho hi\n");
    fs::set_permissions(repo.path().join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("src/lib.rs", repo.path().join("lib-link")).unwrap();
    let commit = commit_all(repo.path(), "script and link");

    let out = TempDir::new("seals");
    let sealed = out.path().join("seal");
    let seal = Seal::create(repo.path(), &commit, &[], &sealed).unwrap();
    assert_eq!(
        seal.manifest.get("run.sh").unwrap().kind,
        EntryKind::File { executable: true }
    );
    assert_eq!(
        seal.manifest.get("src/lib.rs").unwrap().kind,
        EntryKind::File { executable: false }
    );
    assert_eq!(seal.manifest.get("lib-link").unwrap().kind, EntryKind::Symlink);
    assert_eq!(
        fs::read_link(sealed.join("lib-link")).unwrap().to_str(),
        Some("src/lib.rs")
    );
}

#[test]
fn unsafe_or_unclear_includes_are_refused_and_leave_nothing_behind() {
    let (repo, commit) = demo_repo();
    let out = TempDir::new("seals");
    let dest = out.path().join("seal");

    for include in [
        ".git/config",
        ".GIT/config",
        ".tollgate/rules.toml",
        "../outside.txt",
        "/etc/passwd",
        "src",
        "missing.txt",
    ] {
        let result = Seal::create(repo.path(), &commit, &[include], &dest);
        assert!(result.is_err(), "{include} should be refused");
        assert!(!dest.exists(), "a failed seal must not leave files behind ({include})");
    }
}

#[cfg(unix)]
#[test]
fn an_include_through_a_symlinked_directory_is_refused() {
    let (repo, commit) = demo_repo();
    let outside = TempDir::new("outside");
    write(outside.path(), "secret.txt", "do not seal\n");
    std::os::unix::fs::symlink(outside.path(), repo.path().join("linked")).unwrap();

    let out = TempDir::new("seals");
    let result = Seal::create(repo.path(), &commit, &["linked/secret.txt"], &out.path().join("seal"));
    assert!(matches!(result, Err(Error::InvalidPath { .. })), "{result:?}");
}

#[test]
fn bad_bases_and_existing_destinations_are_refused() {
    let (repo, commit) = demo_repo();
    let out = TempDir::new("seals");
    let dest = out.path().join("seal");

    for base in ["", "--output=/tmp/x", "no-such-branch", "main two"] {
        assert!(Seal::create(repo.path(), base, &[], &dest).is_err(), "{base:?}");
        assert!(!dest.exists());
    }
    let unknown = Seal::create(repo.path(), "no-such-branch", &[], &dest).unwrap_err();
    assert!(
        unknown
            .to_string()
            .contains("\"no-such-branch\" is no branch, tag or commit"),
        "{unknown}"
    );
    let missing = Seal::create(&out.path().join("nowhere"), "main", &[], &dest).unwrap_err();
    assert!(missing.to_string().contains("nowhere"), "{missing}");

    fs::create_dir(&dest).unwrap();
    write(&dest, "keep.txt", "mine\n");
    assert!(Seal::create(repo.path(), &commit, &[], &dest).is_err());
    assert_eq!(
        read(&dest, "keep.txt"),
        "mine\n",
        "an existing destination is never touched"
    );
}

// The list of a sealed tree is kept beside it, so a page needn't read the tree again. Whoever can
// write to the one can write to the other, so the list is only as good as its tree hash.
#[test]
fn a_kept_list_stands_for_the_sealed_tree_only_while_it_hashes_the_same() {
    let (repo, commit) = demo_repo();
    let out = TempDir::new("seals");
    let seal = Seal::create(repo.path(), &commit, &[], &out.path().join("seal")).unwrap();
    let list = seal.manifest.to_list();

    assert_eq!(Manifest::from_list(&list, seal.tree_hash()).unwrap(), seal.manifest);
    assert_eq!(list, Manifest::scan(&seal.dir).unwrap().to_list());

    write(&seal.dir, "src/lib.rs", "changed\n");
    let changed = Manifest::scan(&seal.dir).unwrap();
    assert!(matches!(
        Manifest::from_list(&changed.to_list(), seal.tree_hash()),
        Err(Error::TreeMismatch { what: "kept list", .. })
    ));
    for cut in [0, 1, list.len() / 2, list.len() - 1] {
        assert!(Manifest::from_list(&list[..cut], seal.tree_hash()).is_err(), "{cut}");
    }
}

#[test]
fn a_tree_with_many_files_is_listed_whole() {
    let tree = TempDir::new("many");
    let mut expected = Vec::new();
    for number in 0..700 {
        let path = format!("d{}/e{}/f{number}.txt", number % 7, number % 3);
        // One is larger than what is read at once.
        let content = format!("{number}\n").repeat(if number == 350 { 50_000 } else { number });
        write(tree.path(), &path, &content);
        expected.push((path, sha256(content.as_bytes()), content.len() as u64));
    }
    expected.sort();

    let manifest = Manifest::scan(tree.path()).unwrap();
    let found: Vec<_> = manifest
        .iter()
        .map(|(path, entry)| (path.to_string(), entry.digest, entry.size))
        .collect();
    assert_eq!(found, expected);
}

#[cfg(unix)]
#[test]
fn one_file_that_cannot_be_read_fails_the_whole_list() {
    use std::os::unix::fs::PermissionsExt;

    let tree = TempDir::new("unreadable");
    for number in 0..300 {
        write(tree.path(), &format!("f{number}"), "text");
    }
    let hidden = tree.path().join("f200");
    fs::set_permissions(&hidden, fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(&hidden).is_ok() {
        return; // The superuser reads everything.
    }
    let error = Manifest::scan(tree.path()).unwrap_err().to_string();
    assert!(error.contains("f200"), "{error}");
}
