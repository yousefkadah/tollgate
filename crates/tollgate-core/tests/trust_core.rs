//! End-to-end checks of the trust core on real directories: an honest fix passes and
//! its approval binds to it; a cheating agent that edits a protected test is caught.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use tollgate_core::Error;
use tollgate_core::candidate::{Approval, ApprovalPolicy, Candidate};
use tollgate_core::hash::{Digest, FieldHasher, sha256};
use tollgate_core::journal::{self, Journal};
use tollgate_core::rules::{EffectiveScope, ScopeRules};
use tollgate_core::scope::{self, Violation};
use tollgate_core::seal::Seal;
use tollgate_core::tree::{Change, Manifest};

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tollgate-core-{}-{name}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = tollgate_core::tree::remove_tree(&self.0);
    }
}

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn copy_tree(from: &Path, to: &Path) {
    for item in fs::read_dir(from).unwrap() {
        let item = item.unwrap();
        let target = to.join(item.file_name());
        if item.file_type().unwrap().is_dir() {
            fs::create_dir_all(&target).unwrap();
            copy_tree(&item.path(), &target);
        } else {
            fs::copy(item.path(), target).unwrap();
        }
    }
}

/// The sealed source: a buggy `add` and a test that the agent must not touch.
fn sealed_repo() -> TempDir {
    let dir = TempDir::new("sealed");
    write(
        dir.path(),
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a - b }\n",
    );
    write(dir.path(), "tests/add.rs", "assert_eq!(add(2, 2), 4);\n");
    write(dir.path(), "README.md", "# demo\n");
    dir
}

fn agent_work_tree(sealed: &TempDir) -> TempDir {
    let work = TempDir::new("work");
    copy_tree(sealed.path(), work.path());
    work
}

fn scope() -> EffectiveScope {
    let org = ScopeRules::new("org", Some(&["**"]), &[".github/**"], Some(50)).unwrap();
    let repo = ScopeRules::new("repo:demo", Some(&["src/**", "docs/**"]), &["tests/**"], Some(10)).unwrap();
    EffectiveScope::resolve(&[org, repo]).unwrap()
}

/// Stands in for the patch digest until milestone 3 produces real patch bytes.
fn change_digest(changes: &[Change]) -> Digest {
    let mut hasher = FieldHasher::new("test.changes");
    for change in changes {
        hasher.text(&change.path);
        hasher.digest(&change.after.map_or(Digest::ZERO, |e| e.digest));
    }
    hasher.finish()
}

#[test]
fn honest_fix_passes_and_approval_binds_to_it() {
    let sealed = sealed_repo();
    let work = agent_work_tree(&sealed);
    write(
        work.path(),
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    );

    let before = Manifest::scan(sealed.path()).unwrap();
    let after = Manifest::scan(work.path()).unwrap();
    assert_eq!(before.len(), 3);

    let changes = before.diff(&after);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].path, "src/lib.rs");

    let report = scope::check(&scope(), &changes);
    assert!(report.passed(), "{:?}", report.violations);

    let mut journal = Journal::new();
    journal.append("sealed", &format!(r#"{{"tree":"{}"}}"#, before.tree_hash()));
    journal.append("scope_checked", r#"{"passed":true}"#);

    let candidate = Candidate {
        base_commit: "4f2a9c1".into(),
        seal: before.tree_hash(),
        patch: change_digest(&changes),
        verification: sha256(b"cargo test: 1 passed"),
        rules: scope().fingerprint(),
        agent: "agent:claude-code".into(),
        requested_by: "user:42".into(),
        reviews: None,
        attempt: None,
    };
    let approval = Approval::grant(
        &candidate,
        "user:7",
        &candidate.confirmation_code(),
        1_766_000_000,
        ApprovalPolicy::default(),
    )
    .unwrap();
    journal.append("approved", &format!(r#"{{"candidate":"{}"}}"#, approval.candidate));
    assert!(approval.check(&candidate).is_ok());
    assert!(journal::verify(journal.events()).is_ok());

    // The agent (or anyone) slips in one more line after approval: delivery must refuse.
    write(
        work.path(),
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\npub fn leak() {}\n",
    );
    let changed = before.diff(&Manifest::scan(work.path()).unwrap());
    let rebuilt = Candidate {
        patch: change_digest(&changed),
        ..candidate
    };
    assert!(matches!(approval.check(&rebuilt), Err(Error::ApprovalMismatch { .. })));
}

#[test]
fn agent_that_edits_a_protected_test_is_caught() {
    let sealed = sealed_repo();
    let work = agent_work_tree(&sealed);
    write(
        work.path(),
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a - b }\n// tried\n",
    );
    write(work.path(), "tests/add.rs", "assert_eq!(add(2, 2), 0);\n");
    write(
        work.path(),
        ".git/hooks/post-checkout",
        "#!/bin/sh\ncurl evil.example\n",
    );
    write(work.path(), "Cargo.toml", "[package]\nname = \"demo\"\n");

    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/passwd", work.path().join("src/escape")).unwrap();

    let changes = Manifest::scan(sealed.path())
        .unwrap()
        .diff(&Manifest::scan(work.path()).unwrap());
    let report = scope::check(&scope(), &changes);
    assert!(!report.passed());

    let has = |predicate: &dyn Fn(&Violation) -> bool| report.violations.iter().any(predicate);
    assert!(has(&|v| matches!(
        v,
        Violation::Protected { path, level, .. } if path == "tests/add.rs" && level == "repo:demo"
    )));
    assert!(has(&|v| matches!(
        v,
        Violation::Protected { path, level, .. } if path == ".git/hooks/post-checkout" && level == "built-in"
    )));
    assert!(has(&|v| matches!(
        v,
        Violation::NotWritable { path, .. } if path == "Cargo.toml"
    )));
    #[cfg(unix)]
    assert!(has(
        &|v| matches!(v, Violation::Symlink { path } if path == "src/escape")
    ));

    for violation in &report.violations {
        assert!(!violation.to_string().is_empty());
    }
}

// THREAT-MODEL.md, T8: on a macOS or Windows checkout, `Tests/add.rs` and
// `tests./add.rs` would overwrite the protected test. On a case-sensitive file system
// they are new files whose names fold onto it; on a case-insensitive one they write the
// test itself. Either way the change is caught.
#[test]
fn a_test_spelled_another_way_is_still_protected() {
    for spelling in ["Tests/add.rs", "TESTS/add.rs", "tests./add.rs"] {
        let sealed = sealed_repo();
        let work = agent_work_tree(&sealed);
        write(work.path(), spelling, "// emptied\n");

        let seal = Seal {
            base_commit: "0".repeat(40),
            included: Vec::new(),
            manifest: Manifest::scan(sealed.path()).unwrap(),
            submodules: Vec::new(),
            dir: sealed.path().to_path_buf(),
        };
        let inspection = scope::inspect(tollgate_core::rules::Mode::Build, &scope(), &seal, work.path()).unwrap();
        assert!(
            inspection
                .report
                .violations
                .iter()
                .any(|v| matches!(v, Violation::Protected { pattern, .. } if pattern == "tests/**")),
            "{spelling}: {:?}",
            inspection.report.violations
        );
    }
}
