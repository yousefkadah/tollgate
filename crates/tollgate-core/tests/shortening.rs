//! A run that shortens an instruction file: its old text is moved word for word first, and the
//! run may change those two files and no other.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{TempDir, commit_all, demo_repo, write};
use tollgate_core::patch::Patch;
use tollgate_core::rules::{Denial, EffectiveScope, Mode, ScopeRules};
use tollgate_core::scope::{self, Inspection};
use tollgate_core::seal::Seal;
use tollgate_core::shortening::{Made, Obstacle, Shortening};

const OLD: &str = "# Shop\n\nUse whole cents. Größe zählt.\n\n## Releases\n\nAsk first.\n";

fn rules(writable: &[&str], protected: &[&str]) -> EffectiveScope {
    EffectiveScope::resolve(&[ScopeRules::new("org", Some(writable), protected, None).unwrap()]).unwrap()
}

fn claude() -> Shortening {
    Shortening::of("CLAUDE.md").unwrap()
}

/// A project whose `CLAUDE.md` says `OLD`, sealed.
fn sealed(tmp: &TempDir) -> Seal {
    let (repo, _) = demo_repo();
    write(repo.path(), "CLAUDE.md", OLD);
    write(repo.path(), "docs/notes.md", "Notes.\n");
    commit_all(repo.path(), "Tell the agents");
    Seal::create(repo.path(), "HEAD", &[], &tmp.path().join("sealed")).unwrap()
}

/// What an agent made of the source after `work` in its copy, which begins with the old text
/// moved.
fn worked(tmp: &TempDir, seal: &Seal, work: impl FnOnce(&Path)) -> (Inspection, Option<Patch>) {
    let scope = claude().narrow(&rules(&["**"], &[])).unwrap();
    let begun = claude().begin(seal, &scope, &tmp.path().join("begin")).unwrap();
    let tree: PathBuf = tmp.path().join("work");
    begun.apply(seal, &tree).unwrap();
    work(&tree);
    let inspection = scope::inspect(Mode::Build, &scope, seal, &tree).unwrap();
    let patch = inspection
        .report
        .passed()
        .then(|| Patch::build(seal, &tree, &inspection, &tmp.path().join("scratch")).unwrap());
    (inspection, patch)
}

#[test]
fn only_a_file_agents_start_with_is_shortened() {
    for (path, kept) in [
        ("CLAUDE.md", "CLAUDE-in-full.md"),
        ("AGENTS.md", "AGENTS-in-full.md"),
        ("GEMINI.md", "GEMINI-in-full.md"),
        // Beside it, so that what it names is still found from there.
        (".claude/CLAUDE.md", ".claude/CLAUDE-in-full.md"),
        ("api/AGENTS.override.md", "api/AGENTS.override-in-full.md"),
    ] {
        let shortening = Shortening::of(path).unwrap_or_else(|| panic!("{path}"));
        assert_eq!((shortening.path(), shortening.kept()), (path, kept));
    }
    // Each is measured by the strictest of those who read it, with room to grow.
    for (path, limit, most) in [
        ("CLAUDE.md", 40_000, 30_000),
        ("api/AGENTS.md", 32_768, 24_000),
        ("GEMINI.md", 40_000, 30_000),
    ] {
        let shortening = Shortening::of(path).unwrap();
        assert_eq!((shortening.limit(), shortening.most()), (limit, most), "{path}");
    }
    for path in [
        "README.md",
        "src/lib.rs",
        ".cursorrules",
        // Every file there is read at each start, so the old text would be too.
        ".claude/rules/CLAUDE.md",
        ".claude/rules/style.md",
        "../CLAUDE.md",
        "/CLAUDE.md",
        "docs//CLAUDE.md",
        "",
    ] {
        assert!(Shortening::of(path).is_none(), "{path}");
    }
}

#[test]
fn nothing_else_may_change_and_the_rules_still_hold() {
    let scope = claude().narrow(&rules(&["**"], &["secrets/**"])).unwrap();
    assert_eq!(scope.denial("CLAUDE.md"), None);
    assert_eq!(scope.denial("CLAUDE-in-full.md"), None);
    for path in [
        "src/lib.rs",
        "docs/notes.md",
        "api/CLAUDE.md",
        "AGENTS.md",
        "secrets/key",
    ] {
        assert!(scope.denial(path).is_some(), "{path}");
    }

    // What the rules close stays closed, and is said before a run is started.
    for (writable, protected, closed) in [
        (&["**"][..], &["CLAUDE.md"][..], "CLAUDE.md"),
        (&["**"], &["*-in-full.md"], "CLAUDE-in-full.md"),
        (&["CLAUDE.md", "src/**"], &[], "CLAUDE-in-full.md"),
        (&["src/**"], &[], "CLAUDE.md"),
    ] {
        let rules = rules(writable, protected);
        let shortening = claude();
        assert_eq!(shortening.denial(&rules).unwrap().0, closed);
        assert!(shortening.narrow(&rules).unwrap().denial(closed).is_some());
    }
    assert!(matches!(
        claude().denial(&rules(&["**"], &["CLAUDE.md"])),
        Some((_, Denial::Protected { .. }))
    ));
    assert_eq!(claude().denial(&rules(&["**"], &[])), None);
}

#[test]
fn the_old_text_is_moved_word_for_word_before_the_agent_starts() {
    let tmp = TempDir::new("moved");
    let seal = sealed(&tmp);
    let (inspection, patch) = worked(&tmp, &seal, |tree| {
        assert!(!tree.join("CLAUDE.md").exists());
        assert_eq!(fs::read_to_string(tree.join("CLAUDE-in-full.md")).unwrap(), OLD);
        fs::write(tree.join("CLAUDE.md"), "# Shop\n\nUse whole cents.\n").unwrap();
    });
    assert!(!tmp.path().join("begin").exists(), "its own copy is left behind");
    let made = claude().made(&inspection.changes, patch.unwrap().bytes());
    assert_eq!(
        made,
        Made {
            kept_whole: true,
            before: Some(OLD.chars().count()),
            after: Some("# Shop\n\nUse whole cents.\n".chars().count()),
        }
    );
}

#[test]
fn what_became_of_it_is_told_as_it_is() {
    // The old text was changed after all.
    let tmp = TempDir::new("changed");
    let seal = sealed(&tmp);
    let (inspection, patch) = worked(&tmp, &seal, |tree| {
        fs::write(tree.join("CLAUDE.md"), "Short.").unwrap();
        fs::write(tree.join("CLAUDE-in-full.md"), OLD.replace("Ask first.", "Just do it.")).unwrap();
    });
    let made = claude().made(&inspection.changes, patch.unwrap().bytes());
    assert_eq!((made.kept_whole, made.before), (false, None));
    assert_eq!(made.after, None);

    // Nothing was written in its place. A file without a last line break counts as it is.
    let tmp = TempDir::new("unwritten");
    let seal = sealed(&tmp);
    let (inspection, patch) = worked(&tmp, &seal, |_| ());
    let made = claude().made(&inspection.changes, patch.unwrap().bytes());
    assert_eq!((made.kept_whole, made.after), (true, None));

    let tmp = TempDir::new("no-line-break");
    let seal = sealed(&tmp);
    let (inspection, patch) = worked(&tmp, &seal, |tree| {
        fs::write(tree.join("CLAUDE.md"), "Kurz für alle").unwrap()
    });
    let made = claude().made(&inspection.changes, patch.unwrap().bytes());
    assert_eq!(made.after, Some(13));

    // Another file changed as well: the rules of the run refuse it.
    let tmp = TempDir::new("another");
    let seal = sealed(&tmp);
    let (inspection, patch) = worked(&tmp, &seal, |tree| {
        fs::write(tree.join("CLAUDE.md"), "Short.\n").unwrap();
        fs::write(tree.join("docs/notes.md"), "Other notes.\n").unwrap();
    });
    assert!(patch.is_none());
    assert_eq!(inspection.report.violations.len(), 1);
    assert_eq!(inspection.report.violations[0].path(), Some("docs/notes.md"));
}

#[test]
fn it_does_not_begin_where_the_old_text_can_not_be_moved() {
    let open = rules(&["**"], &[]);
    let refused = |tmp: &TempDir, change: &dyn Fn(&Path)| {
        let (repo, _) = demo_repo();
        write(repo.path(), "AGENTS.md", OLD);
        change(repo.path());
        commit_all(repo.path(), "Tell the agents");
        let seal = Seal::create(repo.path(), "HEAD", &[], &tmp.path().join("sealed")).unwrap();
        let why = claude().obstacle(&seal.manifest);
        let begun = claude().begin(&seal, &open, &tmp.path().join("begin"));
        assert!(begun.is_err());
        assert!(!tmp.path().join("begin").exists());
        (why, begun.unwrap_err().to_string())
    };
    let tmp = TempDir::new("link");
    let (why, said) = refused(&tmp, &|repo| {
        std::os::unix::fs::symlink("AGENTS.md", repo.join("CLAUDE.md")).unwrap();
    });
    assert_eq!(why, Some(Obstacle::Link));
    assert!(said.contains("link"), "{said}");

    let tmp = TempDir::new("taken");
    let (why, said) = refused(&tmp, &|repo| {
        write(repo, "CLAUDE.md", OLD);
        write(repo, "CLAUDE-in-full.md", "From an earlier time.\n");
    });
    assert_eq!(why, Some(Obstacle::Taken));
    assert!(said.contains("already"), "{said}");

    let tmp = TempDir::new("gone");
    let (why, _) = refused(&tmp, &|_| ());
    assert_eq!(why, Some(Obstacle::Gone));

    // And not where the rules close one of the two.
    let tmp = TempDir::new("closed");
    let seal = sealed(&tmp);
    let closed = rules(&["**"], &["CLAUDE.md"]);
    assert!(claude().begin(&seal, &closed, &tmp.path().join("begin")).is_err());
}
