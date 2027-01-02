//! Acceptance (V37): Tollgate says how far an approved change has got in the repository of
//! whoever takes it home: on a branch, committed, pushed, merged. It reads that repository and
//! nothing else, and says so when what is there isn't what was approved.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use tollgate_core::folder::{Asked, Place, Standing};
use tollgate_core::hash::sha256;
use tollgate_core::patch::Patch;

use common::{TempDir, commit_all, git, write};

const BRANCH: &str = "tollgate/run-7";

/// Long enough that an edit at its end is outside the context of the change near its start.
const LIB: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\nten\neleven\ntwelve\n";

/// Somebody's repository with a code host beside it, and the change approved for its `main`.
struct Folder {
    dir: TempDir,
    base: String,
    patch: Patch,
}

/// The approved change: a line changed, a file added, one deleted, a binary file changed and a
/// path that Git quotes.
fn approved(dir: &Path) {
    write(dir, "src/lib.rs", &LIB.replacen("two\n", "TWO\n", 1));
    write(dir, "src/new.py", "if ready:\n    go()\n");
    write(dir, "docs/é \"b\".md", "quoted\n");
    fs::write(dir.join("logo.bin"), [0u8, 159, 146, 150, 0, 1, 2, 3]).unwrap();
    fs::remove_file(dir.join("old.md")).unwrap();
}

impl Folder {
    fn new() -> Folder {
        let dir = TempDir::new("folder");
        let repo = dir.path().join("repo");
        fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q"]);
        write(&repo, "src/lib.rs", LIB);
        write(&repo, "src/other.rs", "other\n");
        write(&repo, "old.md", "old\n");
        fs::write(repo.join("logo.bin"), [0u8, 159, 146, 150, 0, 1, 2]).unwrap();
        let base = commit_all(&repo, "base");
        // Attributes of the project don't change what is compared.
        approved(&repo);
        git(&repo, &["add", "-A"]);
        let options = ["diff", "--cached", "--binary", "--full-index", "--no-renames", "HEAD"];
        let bytes = Command::new("git")
            .current_dir(&repo)
            .args(options)
            .output()
            .unwrap()
            .stdout;
        git(&repo, &["reset", "-q", "--hard"]);
        Folder {
            dir,
            base,
            patch: Patch::new(bytes, sha256(b"the patched tree")),
        }
    }

    fn repo(&self) -> std::path::PathBuf {
        self.dir.path().join("repo")
    }

    fn git(&self, args: &[&str]) -> String {
        git(&self.repo(), args)
    }

    fn commit(&self, message: &str) -> String {
        commit_all(&self.repo(), message)
    }

    /// Runs what the page gives its owner: the change on a branch of its own, staged.
    fn take(&self) {
        self.git(&["switch", "-q", "-c", BRANCH, &self.base]);
        approved(&self.repo());
        self.git(&["add", "-A"]);
    }

    /// A code host that has what the folder has, as `origin`.
    fn host(&self) -> std::path::PathBuf {
        let host = self.dir.path().join("host.git");
        self.git(&["clone", "-q", "--bare", ".", host.to_str().unwrap()]);
        self.git(&["remote", "add", "origin", host.to_str().unwrap()]);
        self.git(&["fetch", "-q", "origin"]);
        host
    }

    /// Someone else's clone of the code host, where a request is merged.
    fn elsewhere(&self, host: &Path) -> std::path::PathBuf {
        let clone = self.dir.path().join("elsewhere");
        git(
            self.dir.path(),
            &["clone", "-q", host.to_str().unwrap(), clone.to_str().unwrap()],
        );
        clone
    }

    fn standing(&self) -> Standing {
        self.toward(&["main"])
    }

    fn toward(&self, targets: &[&str]) -> Standing {
        Standing::of(&Asked {
            repo: &self.repo(),
            patch: &self.patch,
            base: &self.base,
            branch: BRANCH,
            targets,
        })
        .expect("the folder is read")
    }
}

#[test]
fn nothing_is_there_until_its_owner_takes_it() {
    let folder = Folder::new();
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Nowhere);
    assert_eq!(standing.branch, None);
    assert_eq!(standing.target.as_deref(), Some("main"));
    assert_eq!(standing.remote, None);
    assert!(!standing.pushed && !standing.merged);

    // Other work in the folder isn't taken for it.
    write(&folder.repo(), "src/lib.rs", "something else\n");
    folder.git(&["add", "-A"]);
    assert_eq!(folder.standing().place, Place::Nowhere);
    folder.commit("something else");
    assert_eq!(folder.standing().place, Place::Nowhere);

    // Nor is the branch alone, as when the patch didn't go on.
    folder.git(&["branch", BRANCH, &folder.base]);
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Nowhere);
    assert_eq!(standing.branch.as_deref(), Some(BRANCH));
    assert!(!standing.checked_out);
}

#[test]
fn it_goes_from_staged_to_committed() {
    let folder = Folder::new();
    folder.take();
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Staged);
    assert_eq!(standing.branch.as_deref(), Some(BRANCH));
    assert!(standing.checked_out);
    assert_eq!(standing.unlike, Vec::<String>::new());

    folder.commit("take it");
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Committed);
    assert_eq!(standing.unlike, Vec::<String>::new());
    assert!(!standing.merged);

    // Back on another branch it is still there.
    folder.git(&["switch", "-q", "main"]);
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Committed);
    assert!(!standing.checked_out);
}

// An editor saves files and stages nothing, and `git apply` without its options does the same.
#[test]
fn it_is_found_in_files_nobody_staged() {
    let folder = Folder::new();
    folder.git(&["switch", "-q", "-c", BRANCH, &folder.base]);
    approved(&folder.repo());
    let every = ["docs/é \"b\".md", "logo.bin", "old.md", "src/lib.rs", "src/new.py"];
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Unstaged);
    assert_eq!(standing.unstaged, every);
    assert_eq!(standing.branch.as_deref(), Some(BRANCH));
    assert!(standing.checked_out);
    assert_eq!(standing.unlike, Vec::<String>::new());

    // Some of it is staged, and some of that isn't what was approved.
    folder.git(&["add", "src/lib.rs"]);
    write(&folder.repo(), "src/new.py", "if ready:\n  go()\n");
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Staged);
    assert_eq!(standing.unstaged, ["docs/é \"b\".md", "logo.bin", "old.md"]);
    assert_eq!(standing.unlike, ["src/new.py"]);

    // Once it is staged, what lies in the files is nobody's question any more.
    folder.git(&["add", "-A"]);
    write(&folder.repo(), "src/lib.rs", "edited again\n");
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Staged);
    assert_eq!(standing.unstaged, Vec::<String>::new());
    assert_eq!(standing.unlike, ["src/new.py"]);
}

#[test]
fn files_elsewhere_count_only_with_the_whole_change_in_them() {
    let folder = Folder::new();
    approved(&folder.repo());
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Unstaged);
    assert_eq!(standing.branch.as_deref(), Some("main"));

    // Something else that is staged would go along.
    write(&folder.repo(), "src/other.rs", "nobody asked\n");
    folder.git(&["add", "src/other.rs"]);
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Unstaged);
    assert_eq!(standing.unlike, ["src/other.rs"]);

    // Half of it could be anybody's work.
    write(&folder.repo(), "src/new.py", "another script\n");
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Nowhere);
    assert_eq!(standing.unstaged, Vec::<String>::new());
    assert_eq!(standing.unlike, Vec::<String>::new());

    // As could a file that is only gone, on the branch made for the change too.
    let folder = Folder::new();
    folder.git(&["switch", "-q", "-c", BRANCH, &folder.base]);
    fs::remove_file(folder.repo().join("old.md")).unwrap();
    assert_eq!(folder.standing().place, Place::Nowhere);
}

#[test]
fn a_file_that_is_no_plain_file_is_not_read() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let folder = Folder::new();
    folder.git(&["switch", "-q", "-c", BRANCH, &folder.base]);
    approved(&folder.repo());
    let repo = folder.repo();
    // The right words behind a link, a folder that is one, and a pipe nobody writes to.
    fs::rename(repo.join("src/new.py"), folder.dir.path().join("new.py")).unwrap();
    symlink(folder.dir.path().join("new.py"), repo.join("src/new.py")).unwrap();
    fs::rename(repo.join("docs"), folder.dir.path().join("docs")).unwrap();
    symlink(folder.dir.path().join("docs"), repo.join("docs")).unwrap();
    fs::remove_file(repo.join("logo.bin")).unwrap();
    assert!(
        Command::new("mkfifo")
            .arg(repo.join("logo.bin"))
            .status()
            .unwrap()
            .success()
    );
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Unstaged);
    assert_eq!(standing.unstaged, ["old.md", "src/lib.rs"]);

    // Who may start it is part of what was approved.
    fs::set_permissions(repo.join("src/lib.rs"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(folder.standing().place, Place::Nowhere);
}

// The page promises that exactly what was approved is on its way. What someone changed since is
// theirs to do, and theirs to know.
#[test]
fn what_nobody_approved_is_named() {
    let folder = Folder::new();
    folder.take();
    write(&folder.repo(), "src/new.py", "if ready:\n  go()\n");
    folder.git(&["add", "-A"]);
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Staged);
    assert_eq!(standing.unlike, ["src/new.py"], "white space counts");

    write(&folder.repo(), "docs/é \"b\".md", "quoted, and longer\n");
    write(&folder.repo(), "src/other.rs", "nobody asked\n");
    folder.commit("take it, and more");
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Committed);
    assert_eq!(standing.unlike, ["docs/é \"b\".md", "src/new.py", "src/other.rs"]);

    // As does what comes after a commit of exactly the change.
    let folder = Folder::new();
    folder.take();
    folder.commit("take it");
    write(&folder.repo(), "src/other.rs", "nobody asked\n");
    folder.commit("and more");
    assert_eq!(folder.standing().unlike, ["src/other.rs"]);

    // A part of it is committed, and says what is missing.
    let folder = Folder::new();
    folder.take();
    folder.git(&[
        "commit",
        "-q",
        "-m",
        "half of it",
        "--",
        "src/lib.rs",
        "old.md",
        "logo.bin",
    ]);
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Committed);
    assert_eq!(standing.unlike, ["docs/é \"b\".md", "src/new.py"]);
}

#[test]
fn it_may_be_committed_in_several_steps() {
    let folder = Folder::new();
    folder.take();
    folder.git(&["commit", "-q", "-m", "first", "--", "src/lib.rs", "old.md"]);
    folder.commit("second");
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Committed);
    assert_eq!(standing.unlike, Vec::<String>::new());
}

// Companies have names for branches, and people have habits.
#[test]
fn it_is_found_under_another_name() {
    let folder = Folder::new();
    folder.take();
    folder.commit("take it");
    folder.git(&["branch", "-m", "feature/multi-select"]);
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Committed);
    assert_eq!(standing.branch.as_deref(), Some("feature/multi-select"));
    assert!(standing.checked_out);

    let folder = Folder::new();
    folder.git(&["switch", "-q", "-c", "feature/multi-select"]);
    approved(&folder.repo());
    folder.git(&["add", "-A"]);
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Staged);
    assert_eq!(standing.branch.as_deref(), Some("feature/multi-select"));

    // Straight on the branch it is for, there is nothing left to merge.
    let folder = Folder::new();
    approved(&folder.repo());
    folder.commit("take it");
    let standing = folder.standing();
    assert_eq!((standing.place, standing.merged), (Place::Committed, true));
    assert_eq!(standing.branch, None);
}

#[test]
fn it_is_pushed_once_the_remote_has_all_of_it() {
    let folder = Folder::new();
    folder.host();
    folder.take();
    folder.commit("take it");
    let standing = folder.standing();
    let remote = standing.remote.as_ref().expect("a remote");
    assert_eq!(remote.name, "origin");
    assert!(remote.url.ends_with("host.git"));
    assert!(!standing.pushed);

    folder.git(&["push", "-q", "-u", "origin", BRANCH]);
    assert!(folder.standing().pushed);

    // A later commit isn't there yet.
    write(&folder.repo(), "src/other.rs", "more\n");
    folder.commit("more");
    assert!(!folder.standing().pushed);
}

#[test]
fn it_goes_to_the_remote_its_owner_pushes_to() {
    let folder = Folder::new();
    folder.git(&["remote", "add", "company", "https://git.example.com/acme/api.git"]);
    folder.git(&["remote", "add", "mine", "https://git.example.com/sam/api.git"]);
    let named = || folder.standing().remote.map(|remote| remote.name);
    assert_eq!(named().as_deref(), Some("company"));
    folder.git(&["remote", "add", "origin", "https://git.example.com/acme/fork.git"]);
    assert_eq!(named().as_deref(), Some("origin"));
    folder.git(&["config", "branch.main.remote", "company"]);
    assert_eq!(named().as_deref(), Some("company"));
    folder.git(&["config", "remote.pushDefault", "mine"]);
    assert_eq!(named().as_deref(), Some("mine"));
}

#[test]
fn it_is_merged_here_or_on_the_code_host() {
    // By its owner, in the folder.
    let folder = Folder::new();
    folder.host();
    folder.take();
    folder.commit("take it");
    folder.git(&["switch", "-q", "main"]);
    folder.git(&["merge", "-q", BRANCH]);
    let standing = folder.standing();
    assert!(standing.merged && standing.merged_here && !standing.pushed);
    folder.git(&["branch", "-q", "-d", BRANCH]);
    let standing = folder.standing();
    assert!(standing.merged && standing.merged_here);
    folder.git(&["push", "-q", "origin", "main"]);
    let standing = folder.standing();
    assert!(standing.merged && standing.pushed);

    // By a team, on the code host, which the folder hears of when it fetches.
    let folder = Folder::new();
    let host = folder.host();
    folder.take();
    folder.commit("take it");
    folder.git(&["push", "-q", "origin", BRANCH]);
    let team = folder.elsewhere(&host);
    write(&team, "src/other.rs", "their work\n");
    commit_all(&team, "their work");
    git(
        &team,
        &["merge", "-q", "--no-ff", "-m", "merge", &format!("origin/{BRANCH}")],
    );
    git(&team, &["push", "-q", "origin", "main"]);
    assert!(!folder.standing().merged);
    folder.git(&["fetch", "-q"]);
    let standing = folder.standing();
    assert!(standing.merged && standing.pushed);
    assert_eq!(standing.unlike, Vec::<String>::new());
    // The folder's own branch has it only once it was pulled.
    assert!(!standing.merged_here);
    folder.git(&["switch", "-q", "main"]);
    folder.git(&["merge", "-q", "--ff-only", "origin/main"]);
    assert!(folder.standing().merged_here);
}

// A squash or a rebase makes a new commit, on newer code. The change in it is the same one.
#[test]
fn it_is_found_after_a_squash_on_newer_code() {
    let folder = Folder::new();
    let host = folder.host();
    folder.take();
    folder.commit("take it");
    folder.git(&["push", "-q", "origin", BRANCH]);
    let team = folder.elsewhere(&host);
    write(&team, "src/lib.rs", &LIB.replacen("twelve\n", "TWELVE\n", 1));
    commit_all(&team, "their work in the same file");
    git(&team, &["merge", "-q", "--squash", &format!("origin/{BRANCH}")]);
    commit_all(&team, "squashed");
    git(&team, &["push", "-q", "origin", "main", &format!(":{BRANCH}")]);
    folder.git(&["fetch", "-q", "--prune"]);
    let standing = folder.standing();
    assert!(standing.merged && standing.pushed);

    // Also when nothing else is left of the branch.
    folder.git(&["switch", "-q", "main"]);
    folder.git(&["branch", "-q", "-D", BRANCH]);
    let standing = folder.standing();
    assert_eq!(standing.place, Place::Committed);
    assert!(standing.merged && standing.pushed);
}

#[test]
fn what_others_did_meanwhile_is_not_held_against_it() {
    let folder = Folder::new();
    folder.take();
    folder.commit("take it");
    folder.git(&["switch", "-q", "main"]);
    write(&folder.repo(), "src/other.rs", "their work\n");
    write(&folder.repo(), "src/lib.rs", &LIB.replacen("twelve\n", "TWELVE\n", 1));
    folder.commit("their work");
    folder.git(&["switch", "-q", BRANCH]);
    folder.git(&["merge", "-q", "--no-ff", "-m", "catch up", "main"]);
    let standing = folder.standing();
    assert_eq!((standing.place, standing.merged), (Place::Committed, false));
    assert_eq!(standing.unlike, Vec::<String>::new());

    // The same after a rebase instead.
    let folder = Folder::new();
    folder.take();
    folder.commit("take it");
    folder.git(&["switch", "-q", "main"]);
    write(&folder.repo(), "src/other.rs", "their work\n");
    folder.commit("their work");
    folder.git(&["rebase", "-q", "main", BRANCH]);
    let standing = folder.standing();
    assert_eq!((standing.place, standing.merged), (Place::Committed, false));
    assert_eq!(standing.unlike, Vec::<String>::new());

    // A branch that only followed `main` has nothing of the change.
    let folder = Folder::new();
    folder.git(&["branch", BRANCH]);
    write(&folder.repo(), "src/lib.rs", "their work\n");
    folder.commit("their work");
    folder.git(&["branch", "-q", "-f", BRANCH, "main"]);
    let standing = folder.standing();
    assert_eq!((standing.place, standing.merged), (Place::Nowhere, false));
}

#[test]
fn where_it_goes_is_the_first_name_that_is_a_branch() {
    let folder = Folder::new();
    folder.host();
    folder.git(&["tag", "v1"]);
    let target = |names: &[&str]| folder.toward(names).target;
    assert_eq!(target(&["origin/main"]).as_deref(), Some("main"));
    assert_eq!(target(&["refs/heads/main"]).as_deref(), Some("main"));
    assert_eq!(target(&["v1", "main"]).as_deref(), Some("main"));
    assert_eq!(target(&["gone", "main"]).as_deref(), Some("main"));
    assert_eq!(target(&[&folder.base, "main"]).as_deref(), Some("main"));
    // `HEAD` is whatever is checked out today.
    folder.take();
    assert_eq!(target(&["HEAD", "main"]).as_deref(), Some("main"));
    assert_eq!(target(&["HEAD"]), None);
    assert_eq!(target(&[BRANCH]), None);
    assert_eq!(target(&["--all"]), None);

    // One that only the remote has counts too.
    folder.git(&["commit", "-q", "-m", "take it"]);
    folder.git(&["branch", "-q", "-D", "main"]);
    let standing = folder.standing();
    assert_eq!(standing.target.as_deref(), Some("main"));
    assert!(!standing.target_here && !standing.merged);
}

/// A program for each way a repository can have Git start one while it is read.
fn trap(folder: &Folder) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let sprung = folder.dir.path().join("sprung");
    let program = folder.dir.path().join("trap");
    fs::write(&program, format!("#!/bin/sh\ntouch '{}'\n", sprung.display())).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let program = program.to_str().unwrap();
    for (key, value) in [
        ("core.fsmonitor", program),
        ("core.pager", program),
        ("core.sshCommand", program),
        ("diff.external", program),
        ("diff.trap.textconv", program),
        ("diff.trap.command", program),
        ("filter.trap.clean", program),
        ("filter.trap.smudge", program),
        ("gpg.program", program),
        ("log.showSignature", "true"),
        ("protocol.ext.allow", "always"),
        ("remote.far.url", &format!("ext::{program}")),
        ("remote.far.promisor", "true"),
        ("remote.far.partialCloneFilter", "blob:none"),
        // And settings that change what a diff says.
        ("diff.noprefix", "true"),
        ("diff.context", "0"),
        ("diff.algorithm", "patience"),
        ("diff.renames", "copies"),
        ("diff.orderFile", "/dev/null"),
        ("diff.suppressBlankEmpty", "true"),
        ("core.quotePath", "false"),
        ("color.ui", "always"),
    ] {
        folder.git(&["config", key, value]);
    }
    let hooks = folder.repo().join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    for hook in ["post-index-change", "reference-transaction", "post-checkout"] {
        fs::copy(program, hooks.join(hook)).unwrap();
    }
    fs::write(
        folder.repo().join(".gitattributes"),
        "* diff=trap filter=trap\n*.py -diff\n",
    )
    .unwrap();
    sprung
}

#[test]
fn reading_starts_no_program_of_the_repository_and_changes_nothing() {
    let folder = Folder::new();
    folder.take();
    folder.commit("take it");
    folder.git(&["switch", "-q", "main"]);
    let index = folder.repo().join(".git/index");
    let blob = folder.git(&["rev-parse", &format!("{BRANCH}:src/lib.rs")]);
    let sprung = trap(&folder);
    let _ = fs::remove_file(&sprung);
    let before = (
        fs::read(&index).unwrap(),
        fs::metadata(&index).unwrap().modified().unwrap(),
    );

    let standing = folder.standing();
    assert_eq!(standing.place, Place::Committed);
    assert_eq!(standing.unlike, Vec::<String>::new());
    assert_eq!(standing.remote.map(|remote| remote.name).as_deref(), Some("far"));

    assert!(!sprung.exists(), "a program of the repository ran");
    let after = (
        fs::read(&index).unwrap(),
        fs::metadata(&index).unwrap().modified().unwrap(),
    );
    assert!(before == after, "the index was written");

    // Nor do they run for files that wait to be staged, whose attributes may stand beside them.
    let other = Folder::new();
    other.git(&["switch", "-q", "-c", BRANCH, &other.base]);
    approved(&other.repo());
    let sprung_there = trap(&other);
    fs::create_dir_all(other.repo().join(".git/info")).unwrap();
    fs::write(other.repo().join(".git/info/attributes"), "* filter=trap\n").unwrap();
    let _ = fs::remove_file(&sprung_there);
    let index = other.repo().join(".git/index");
    let before = fs::read(&index).unwrap();
    assert_eq!(other.standing().place, Place::Unstaged);
    assert!(!sprung_there.exists(), "a program of the repository ran for a file");
    assert!(before == fs::read(&index).unwrap(), "the index was written");

    // Nor does it fetch what a partial clone never got.
    fs::remove_file(
        folder
            .repo()
            .join(format!(".git/objects/{}/{}", &blob[..2], &blob[2..])),
    )
    .unwrap();
    let asked = Asked {
        repo: &folder.repo(),
        patch: &folder.patch,
        base: &folder.base,
        branch: BRANCH,
        targets: &["main"],
    };
    assert!(Standing::of(&asked).is_err());
    assert!(!sprung.exists(), "it went to fetch a file");
}

#[test]
fn a_folder_that_cannot_be_read_says_why() {
    let folder = Folder::new();
    let ask = |repo: &Path, base: &str| {
        Standing::of(&Asked {
            repo,
            patch: &folder.patch,
            base,
            branch: BRANCH,
            targets: &["main"],
        })
    };
    assert!(ask(&folder.dir.path().join("gone"), &folder.base).is_err());
    assert!(ask(folder.dir.path(), &folder.base).is_err());
    // The commit it was made on is no longer there, or no commit at all.
    assert!(ask(&folder.repo(), &"0".repeat(40)).is_err());
    assert!(ask(&folder.repo(), "--all").is_err());
}
