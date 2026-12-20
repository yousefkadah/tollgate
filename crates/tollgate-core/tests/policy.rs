//! Acceptance (V6): rule files are read from one commit of a policy repository: the
//! regular `.json` files directly in one directory. A link, a submodule or a file too
//! large is refused by name, never followed or cut short, and the work tree never counts.

mod common;

use tollgate_core::policy::{self, MAX_FILE_BYTES};

use common::{TempDir, commit_all, git, write};

fn paths(read: &policy::PolicyFiles) -> Vec<&str> {
    read.files.iter().map(|file| file.path.as_str()).collect()
}

#[test]
fn reads_only_regular_json_files_directly_in_the_directory_at_the_commit() {
    let repo = TempDir::new("policy");
    let dir = repo.path();
    git(dir, &["init", "-q"]);
    write(dir, "tollgate/org.json", "{\"version\": 1}\n");
    write(dir, "tollgate/team payments.json", "{\"team\": true}\n");
    write(dir, "tollgate/notes.md", "not rules\n");
    write(dir, "tollgate/nested/deep.json", "{}\n");
    write(dir, "tollgate[1]/org.json", "{}\n");
    write(dir, "other.json", "{\"root\": true}\n");
    write(dir, "tollgate/big.json", &"x".repeat(MAX_FILE_BYTES as usize + 1));
    std::os::unix::fs::symlink("../other.json", dir.join("tollgate/link.json")).unwrap();
    let first = commit_all(dir, "rules");
    write(dir, "tollgate/org.json", "{\"version\": 2}\n");
    let second = commit_all(dir, "later");
    // Uncommitted work is never read.
    write(dir, "tollgate/org.json", "{\"version\": 3}\n");
    write(dir, "tollgate/new.json", "{}\n");

    let git_dir = dir.join(".git");
    let read = policy::read(&git_dir, &first, "tollgate").unwrap();
    assert_eq!(paths(&read), ["tollgate/org.json", "tollgate/team payments.json"]);
    assert_eq!(read.files[0].bytes, b"{\"version\": 1}\n");
    let refused: Vec<&str> = read.refused.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(refused, ["tollgate/big.json", "tollgate/link.json"]);
    assert!(read.refused[0].reason.contains("64 KiB"), "{}", read.refused[0].reason);
    assert!(read.refused[1].reason.contains("link"), "{}", read.refused[1].reason);

    let later = policy::read(&git_dir, &second, "tollgate/").unwrap();
    assert_eq!(later.files[0].bytes, b"{\"version\": 2}\n");
    assert_eq!(paths(&later), paths(&read));

    // The root, a directory named like a pattern, and one that isn't there.
    assert_eq!(paths(&policy::read(&git_dir, &first, "").unwrap()), ["other.json"]);
    assert_eq!(
        paths(&policy::read(&git_dir, &first, "tollgate[1]").unwrap()),
        ["tollgate[1]/org.json"]
    );
    let missing = policy::read(&git_dir, &first, "rules").unwrap();
    assert!(missing.files.is_empty() && missing.refused.is_empty());

    for directory in ["../etc", "/etc", "a//b", "tollgate/../other", "a\\b"] {
        assert!(policy::read(&git_dir, &first, directory).is_err(), "{directory}");
    }
    let tree = git(dir, &["rev-parse", &format!("{first}^{{tree}}")]);
    for commit in ["HEAD", &first[..12], tree.as_str(), "--output=x"] {
        assert!(policy::read(&git_dir, commit, "tollgate").is_err(), "{commit}");
    }
}

#[test]
fn a_directory_with_too_many_rule_files_is_refused_whole() {
    let repo = TempDir::new("policy-many");
    let dir = repo.path();
    git(dir, &["init", "-q"]);
    for n in 0..=policy::MAX_FILES {
        write(dir, &format!("rules/{n:03}.json"), "{}\n");
    }
    let commit = commit_all(dir, "too many");
    assert!(policy::read(&dir.join(".git"), &commit, "rules").is_err());
}
