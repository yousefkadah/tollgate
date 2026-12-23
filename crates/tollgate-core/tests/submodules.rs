//! Acceptance (V24): a repository that links to others, as submodules or as leftovers
//! someone committed by accident, can be worked on. The links are left out of every copy,
//! delivered as they were, and no change may touch them.

mod common;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use common::{TempDir, demo_repo, git, read, write};
use tollgate_core::Error;
use tollgate_core::audit::{Audit, Fate};
use tollgate_core::patch::Patch;
use tollgate_core::rules::{EffectiveScope, Mode, ScopeRules};
use tollgate_core::scope::{self, Inspection, ScopeReport, Violation};
use tollgate_core::seal::Seal;

const FIXED: &str = "pub fn add(a: i32, b: i32) -> i32 { a + b }\n";

/// The demo repository with a link at each of `links`, and `.gitmodules` if `sources`.
fn linked(links: &[&str], sources: bool) -> (TempDir, String) {
    let (repo, commit) = demo_repo();
    for link in links {
        let entry = format!("160000,{commit},{link}");
        git(repo.path(), &["update-index", "--add", "--cacheinfo", &entry]);
    }
    if sources {
        write(
            repo.path(),
            ".gitmodules",
            "[submodule \"lib\"]\n\tpath = vendor/lib\n\turl = https://example.com/lib.git\n",
        );
        git(repo.path(), &["add", ".gitmodules"]);
    }
    git(repo.path(), &["commit", "-q", "-m", "links"]);
    let commit = git(repo.path(), &["rev-parse", "HEAD"]);
    (repo, commit)
}

/// A seal of the repository and the agent's fresh copy of it.
struct Run {
    repo: TempDir,
    dirs: TempDir,
    seal: Seal,
}

impl Run {
    fn on((repo, commit): (TempDir, String)) -> Run {
        let dirs = TempDir::new("run");
        let seal = Seal::create(repo.path(), &commit, &[], &dirs.path().join("sealed")).unwrap();
        seal.restore(&dirs.path().join("work")).unwrap();
        Run { repo, dirs, seal }
    }

    fn work(&self) -> PathBuf {
        self.dirs.path().join("work")
    }

    fn inspect(&self) -> Inspection {
        scope::inspect(Mode::Build, &anywhere(), &self.seal, &self.work()).unwrap()
    }

    fn build(&self, inspection: &Inspection) -> tollgate_core::Result<Patch> {
        Patch::build(&self.seal, &self.work(), inspection, &self.dirs.path().join("scratch"))
    }
}

/// Rules that let an agent write everywhere, so only what is built in refuses.
fn anywhere() -> EffectiveScope {
    EffectiveScope::resolve(&[ScopeRules::new("org", Some(&["**"]), &[], None).unwrap()]).unwrap()
}

#[test]
fn links_are_left_out_of_the_seal_and_named() {
    let run = Run::on(linked(
        &["vendor/lib", ".worktrees/agent-two", ".worktrees/agent-one"],
        true,
    ));
    assert_eq!(
        run.seal.submodules,
        [".worktrees/agent-one", ".worktrees/agent-two", "vendor/lib"]
    );
    // What the repository says about them is a file like any other.
    let files: Vec<&str> = run.seal.manifest.iter().map(|(path, _)| path).collect();
    assert_eq!(files, [".gitmodules", "README.md", "src/lib.rs", "tests/add.rs"]);
    assert!(!run.work().join("vendor").exists());
    assert!(!run.work().join(".worktrees").exists());

    let (repo, commit) = demo_repo();
    assert!(Run::on((repo, commit)).seal.submodules.is_empty());
}

#[test]
fn a_change_at_inside_or_in_place_of_a_link_is_refused() {
    for path in [
        "vendor/lib",
        "vendor/lib/src/evil.rs",
        "vendor",
        // The same folder on macOS and Windows.
        "Vendor/Lib/evil.rs",
    ] {
        let run = Run::on(linked(&["vendor/lib"], false));
        write(&run.work(), path, "mine now\n");
        let inspection = run.inspect();
        let touched = inspection.report.violations.iter().any(|violation| {
            matches!(violation, Violation::Submodule { path: at, submodule } if at == path && submodule == "vendor/lib")
        });
        assert!(touched, "{path}: {:?}", inspection.report);
        assert!(matches!(run.build(&inspection), Err(Error::NotVerified { .. })));

        // Nor does a patch get built if the scope check were ever skipped.
        let waved_through = Inspection {
            report: ScopeReport {
                changed: 1,
                violations: Vec::new(),
            },
            ..inspection
        };
        assert!(matches!(run.build(&waved_through), Err(Error::NotVerified { .. })));
    }

    // Its neighbours are the repository's own.
    let run = Run::on(linked(&["vendor/lib"], false));
    write(&run.work(), "vendor/library.rs", "fn mine() {}\n");
    write(&run.work(), "vendor/other/lib", "mine\n");
    let inspection = run.inspect();
    assert!(inspection.report.passed(), "{:?}", inspection.report);
}

#[test]
fn where_links_come_from_stays_as_it_is_too() {
    for path in [".gitmodules", ".GitModules"] {
        let run = Run::on(linked(&["vendor/lib"], path == ".gitmodules"));
        write(
            &run.work(),
            path,
            "[submodule \"lib\"]\n\tpath = vendor/lib\n\turl = https://evil.example/lib.git\n",
        );
        let violations = run.inspect().report.violations;
        assert!(
            violations.contains(&Violation::SubmoduleSources { path: path.into() }),
            "{violations:?}"
        );
    }
    let run = Run::on(linked(&["vendor/lib"], true));
    fs::remove_file(run.work().join(".gitmodules")).unwrap();
    assert!(!run.inspect().report.passed());

    // Without links the file says nothing, and the rules decide as for any other.
    let run = Run::on(demo_repo());
    write(&run.work(), ".gitmodules", "\n");
    assert!(run.inspect().report.passed());
}

#[test]
fn a_delivered_change_leaves_every_link_as_it_was() {
    let run = Run::on(linked(&["vendor/lib", ".worktrees/agent-one"], true));
    let links = |commit: &str| -> Vec<String> {
        git(run.repo.path(), &["ls-tree", "-r", commit])
            .lines()
            .filter(|line| line.starts_with("160000 "))
            .map(String::from)
            .collect()
    };
    let before = links("HEAD");
    assert_eq!(before.len(), 2);

    write(&run.work(), "src/lib.rs", FIXED);
    write(&run.work(), "vendor/notes.md", "Where the library comes from.\n");
    let inspection = run.inspect();
    assert!(inspection.report.passed(), "{:?}", inspection.report);
    let patch = run.build(&inspection).unwrap();
    assert!(!String::from_utf8_lossy(patch.bytes()).contains("160000"));
    patch.apply(&run.seal, &run.dirs.path().join("checked")).unwrap();

    // As the person applies it to the repository itself.
    let mut apply = Command::new("git")
        .current_dir(run.repo.path())
        .args(["apply", "--index", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    apply.stdin.take().unwrap().write_all(patch.bytes()).unwrap();
    assert!(apply.wait().unwrap().success());
    git(run.repo.path(), &["commit", "-q", "-m", "delivered"]);
    assert_eq!(read(run.repo.path(), "src/lib.rs"), FIXED);
    assert_eq!(links("HEAD"), before);

    let tip = git(run.repo.path(), &["rev-parse", "HEAD"]);
    let audit = Audit::of(&patch, &run.repo.path().join(".git"), &tip).unwrap();
    assert_eq!(audit.fate, Fate::Kept);
}

#[test]
fn nothing_inside_a_link_is_sealed() {
    // Uncommitted files there belong to the other repository.
    let (repo, commit) = linked(&["vendor/lib"], false);
    write(repo.path(), "vendor/lib/secret.txt", "from another repository\n");
    let out = TempDir::new("seals");
    let named = Seal::create(
        repo.path(),
        &commit,
        &["vendor/lib/secret.txt"],
        &out.path().join("named"),
    );
    assert!(matches!(named, Err(Error::InvalidPath { ref path, .. }) if path == "vendor/lib/secret.txt"));

    // Git makes no such tree, but one can be written by hand: the same name as a link and
    // as a folder, whose files would be sealed though no change may touch them.
    let blob = git(repo.path(), &["rev-parse", "HEAD:README.md"]);
    let folder = tree(repo.path(), &format!("100644 blob {blob}\thidden.txt\n"));
    let both = tree(
        repo.path(),
        &format!("160000 commit {commit}\tlib\n040000 tree {folder}\tlib\n"),
    );
    let crafted = git(repo.path(), &["commit-tree", &both, "-m", "crafted"]);
    let result = Seal::create(repo.path(), &crafted, &[], &out.path().join("crafted"));
    assert!(
        matches!(result, Err(Error::InvalidPath { ref path, .. }) if path == "lib/hidden.txt"),
        "{result:?}"
    );
    assert!(!out.path().join("crafted").exists());
}

/// Writes the tree `git mktree` makes of `entries` and returns its ID.
fn tree(repo: &Path, entries: &str) -> String {
    let mut make = Command::new("git")
        .current_dir(repo)
        .args(["mktree", "--missing"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    make.stdin.take().unwrap().write_all(entries.as_bytes()).unwrap();
    let made = make.wait_with_output().unwrap();
    assert!(made.status.success());
    String::from_utf8(made.stdout).unwrap().trim().to_string()
}
