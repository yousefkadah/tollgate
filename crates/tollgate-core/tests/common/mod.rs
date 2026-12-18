//! Helpers shared by the integration tests: temporary directories that clean up after
//! themselves, throwaway Git repositories and the Docker test image.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

/// A small multi-arch image (linux/amd64 and linux/arm64) with `sh`, pinned by digest.
pub const TEST_IMAGE: &str = "busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028";

/// The Docker sandbox the tests run in: runc, or the runtime `TOLLGATE_TEST_RUNTIME` names
/// (`gvisor` or `kata`), registered as `TOLLGATE_TEST_RUNTIME_NAME` when Docker knows it
/// by another name. Setting it runs every Docker test under that runtime.
pub fn docker() -> tollgate_core::sandbox::DockerSandbox {
    use tollgate_core::sandbox::{DockerSandbox, Runtime};
    let Ok(name) = std::env::var("TOLLGATE_TEST_RUNTIME") else {
        return DockerSandbox::new();
    };
    let runtime = Runtime::parse(&name).expect("TOLLGATE_TEST_RUNTIME is gvisor or kata");
    let registered = std::env::var("TOLLGATE_TEST_RUNTIME_NAME").ok();
    DockerSandbox::new()
        .with_runtime(runtime, registered.as_deref())
        .expect("a runtime name Docker accepts")
}

/// A directory under the system temp dir, removed when dropped, even if a test panics.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(name: &str) -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tollgate-core-{}-{name}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // Canonical, so Docker sees the same path (macOS temp dirs sit behind /var -> /private/var).
        TempDir(dir.canonicalize().unwrap())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(error) = tollgate_core::tree::remove_tree(&self.0) {
            eprintln!("could not remove {}: {error}", self.0.display());
        }
    }
}

pub fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

pub fn read(root: &Path, relative: &str) -> String {
    fs::read_to_string(root.join(relative)).unwrap()
}

/// Runs git with a fixed identity and none of the user's own Git configuration.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args(["-c", "user.name=Tollgate Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// A Git repository with a buggy `add`, a test the agent must not touch, and a README.
pub fn demo_repo() -> (TempDir, String) {
    let repo = TempDir::new("repo");
    git(repo.path(), &["init", "-q"]);
    write(
        repo.path(),
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a - b }\n",
    );
    write(repo.path(), "tests/add.rs", "assert_eq!(add(2, 2), 4);\n");
    write(repo.path(), "README.md", "# demo\n");
    let commit = commit_all(repo.path(), "base");
    (repo, commit)
}

pub fn commit_all(repo: &Path, message: &str) -> String {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", message]);
    git(repo, &["rev-parse", "HEAD"])
}

/// Whether Docker tests can run here. Pulls the test image once.
///
/// Without Docker the tests that need it print a note and pass, so contributors can run
/// the suite anywhere. CI sets `TOLLGATE_REQUIRE_DOCKER=1`, which turns a missing Docker
/// into a failure instead.
pub fn docker_ready() -> bool {
    static READY: OnceLock<bool> = OnceLock::new();
    let ready = *READY.get_or_init(|| {
        let quiet = |args: &[&str]| {
            Command::new("docker")
                .args(args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        };
        quiet(&["version"]) && (quiet(&["image", "inspect", TEST_IMAGE]) || quiet(&["pull", "-q", TEST_IMAGE]))
    });
    if !ready {
        assert!(
            std::env::var("TOLLGATE_REQUIRE_DOCKER").as_deref() != Ok("1"),
            "TOLLGATE_REQUIRE_DOCKER=1 but Docker or the test image is not available"
        );
        eprintln!("skipping: Docker is not available");
    }
    ready
}
