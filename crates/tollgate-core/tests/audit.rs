//! Acceptance (V3): a post-merge audit says what became of an approved change on the
//! branch it was merged into: still there, changed again, or undone, file by file.

mod common;

use std::path::Path;

use tollgate_core::audit::{Audit, Fate, FileFate};
use tollgate_core::hash::sha256;
use tollgate_core::patch::Patch;

use common::{TempDir, commit_all, git, write};

/// A file long enough that an edit at one end is outside the context of a change at
/// the other.
const LONG: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve\n";

/// A repository and the change approved on it: one line of `src/lib.rs` changed near
/// its start, a file added, a file deleted, a binary file added and a path with a space.
struct Merged {
    repo: TempDir,
    patch: Patch,
}

impl Merged {
    fn new() -> Merged {
        let repo = TempDir::new("audit");
        let dir = repo.path();
        git(dir, &["init", "-q"]);
        write(dir, "src/lib.rs", LONG);
        write(dir, "README.md", "# demo\n");
        write(dir, "docs/notes.md", "notes\n");
        let base = commit_all(dir, "base");

        write(dir, "src/lib.rs", &LONG.replacen("two\n", "TWO\n", 1));
        write(dir, "src/new.rs", "pub fn new() {}\n");
        write(dir, "docs/a b.md", "spaced\n");
        std::fs::write(dir.join("logo.bin"), [0u8, 159, 146, 150, 0, 1, 2]).unwrap();
        std::fs::remove_file(dir.join("README.md")).unwrap();
        let change = commit_all(dir, "the approved change");
        let bytes = git_bytes(dir, &["diff", "--binary", "--full-index", &base, &change]);
        Merged {
            repo,
            patch: Patch::new(bytes, sha256(b"the patched tree")),
        }
    }

    fn dir(&self) -> &Path {
        self.repo.path()
    }

    /// Commits `edit` on top of the merged change and audits the result.
    fn after(&self, edit: impl FnOnce(&Path)) -> Audit {
        edit(self.dir());
        let tip = commit_all(self.dir(), "later");
        Audit::of(&self.patch, &self.dir().join(".git"), &tip).expect("the audit runs")
    }
}

fn git_bytes(dir: &Path, args: &[&str]) -> Vec<u8> {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success());
    output.stdout
}

fn files(audit: &Audit) -> Vec<(&str, FileFate)> {
    audit.files.iter().map(|file| (file.path.as_str(), file.fate)).collect()
}

#[test]
fn a_change_left_alone_is_kept_whatever_happens_around_it() {
    let merged = Merged::new();
    let audit = merged.after(|dir| {
        write(dir, "docs/notes.md", "other people's notes\n");
        write(
            dir,
            "src/lib.rs",
            &LONG.replacen("two\n", "TWO\n", 1).replacen("twelve\n", "TWELVE\n", 1),
        );
        write(dir, "src/other.rs", "pub fn other() {}\n");
    });
    assert_eq!(audit.fate, Fate::Kept);
    assert_eq!(
        files(&audit),
        [
            ("README.md", FileFate::Kept),
            ("docs/a b.md", FileFate::Kept),
            ("logo.bin", FileFate::Kept),
            ("src/lib.rs", FileFate::Kept),
            ("src/new.rs", FileFate::Kept),
        ]
    );
    assert!(audit.not_kept().is_empty());
}

#[test]
fn a_change_undone_everywhere_is_reverted() {
    let merged = Merged::new();
    let audit = merged.after(|dir| {
        git(dir, &["revert", "--no-commit", "HEAD"]);
    });
    assert_eq!(audit.fate, Fate::Reverted);
    assert!(
        audit.files.iter().all(|file| file.fate == FileFate::Undone),
        "{audit:?}"
    );
    assert_eq!(audit.not_kept().len(), 5);
}

#[test]
fn a_change_edited_again_is_reworked_and_says_which_files() {
    let merged = Merged::new();
    let audit = merged.after(|dir| {
        write(dir, "src/lib.rs", &LONG.replacen("two\n", "Two, fixed\n", 1));
        write(dir, "src/new.rs", "pub fn new() -> u8 { 1 }\n");
    });
    assert_eq!(audit.fate, Fate::Reworked);
    assert_eq!(
        files(&audit),
        [
            ("README.md", FileFate::Kept),
            ("docs/a b.md", FileFate::Kept),
            ("logo.bin", FileFate::Kept),
            ("src/lib.rs", FileFate::ChangedAgain),
            ("src/new.rs", FileFate::ChangedAgain),
        ]
    );
    assert_eq!(audit.not_kept(), ["src/lib.rs", "src/new.rs"]);
}

// Undoing part of a change and keeping the rest is reworking it, not reverting it.
#[test]
fn a_change_partly_undone_is_reworked() {
    let merged = Merged::new();
    let audit = merged.after(|dir| {
        write(dir, "README.md", "# demo\n");
        std::fs::remove_file(dir.join("logo.bin")).unwrap();
    });
    assert_eq!(audit.fate, Fate::Reworked);
    assert_eq!(
        files(&audit),
        [
            ("README.md", FileFate::Undone),
            ("docs/a b.md", FileFate::Kept),
            ("logo.bin", FileFate::Undone),
            ("src/lib.rs", FileFate::Kept),
            ("src/new.rs", FileFate::Kept),
        ]
    );
}

// A file the change deleted and someone brought back with other content, or one it
// changed and someone deleted, is neither kept nor undone.
#[test]
fn a_file_brought_back_or_deleted_again_was_changed_again() {
    let merged = Merged::new();
    let audit = merged.after(|dir| {
        write(dir, "README.md", "# demo, rewritten\n");
        std::fs::remove_file(dir.join("src/lib.rs")).unwrap();
    });
    assert_eq!(audit.fate, Fate::Reworked);
    assert_eq!(audit.not_kept(), ["README.md", "src/lib.rs"]);
    assert!(
        audit
            .files
            .iter()
            .filter(|file| audit.not_kept().contains(&file.path.as_str()))
            .all(|file| file.fate == FileFate::ChangedAgain)
    );
}

// The audit reads the branch's commit, never a work tree, and leaves the repository as
// it found it.
#[test]
fn an_audit_reads_only_the_commit_it_is_given() {
    let merged = Merged::new();
    let tip = git(merged.dir(), &["rev-parse", "HEAD"]);
    write(merged.dir(), "src/lib.rs", "uncommitted\n");
    let audit = Audit::of(&merged.patch, &merged.dir().join(".git"), &tip).unwrap();
    assert_eq!(audit.fate, Fate::Kept);
    assert_eq!(common::read(merged.dir(), "src/lib.rs"), "uncommitted\n");
    assert_eq!(git(merged.dir(), &["status", "--porcelain"]), "M src/lib.rs");
    let left: Vec<_> = std::fs::read_dir(merged.dir().join(".git"))
        .unwrap()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_name().to_string_lossy().contains("audit"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn an_audit_of_something_it_cannot_read_is_refused() {
    let merged = Merged::new();
    let git_dir = merged.dir().join(".git");
    let tip = git(merged.dir(), &["rev-parse", "HEAD"]);
    let tree = git(merged.dir(), &["rev-parse", "HEAD^{tree}"]);
    for commit in ["HEAD", "--output=/tmp/x", "", &"0".repeat(40), &tip[..12], &tree] {
        assert!(Audit::of(&merged.patch, &git_dir, commit).is_err(), "{commit:?}");
    }
    let empty = Patch::new(Vec::new(), sha256(b""));
    assert!(Audit::of(&empty, &git_dir, &tip).is_err(), "nothing to audit");
    let garbage = Patch::new(b"diff --git a/x b/x\nnot a patch\n".to_vec(), sha256(b""));
    assert!(Audit::of(&garbage, &git_dir, &tip).is_err());
    assert!(Audit::of(&merged.patch, &merged.dir().join("missing"), &tip).is_err());
}

#[test]
fn fates_have_stable_names() {
    assert_eq!(
        [Fate::Kept, Fate::Reworked, Fate::Reverted].map(Fate::as_str),
        ["kept", "reworked", "reverted"]
    );
    assert_eq!(
        [FileFate::Kept, FileFate::ChangedAgain, FileFate::Undone].map(FileFate::as_str),
        ["kept", "changed", "undone"]
    );
    assert_eq!(Fate::parse("reverted"), Some(Fate::Reverted));
    assert_eq!(Fate::parse("Reverted"), None);
}
