//! A Tollgate of its own, on the kind of database the tests run on.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use laravel::Application;
use laravel::foundation::ApplicationBuilder;

use super::unique_dir;

pub const KEY: &str = "base64:AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";

/// A Tollgate of its own: a database, a work folder and a key. All of it goes with it, also
/// when its test fails.
pub struct Place {
    pub app: Application,
    pub url: String,
    pub work: PathBuf,
    /// Last, so that the app has let go of both by then.
    _left: Left,
}

/// What a [`Place`] has outside the test.
struct Left {
    url: String,
    work: PathBuf,
}

impl Drop for Left {
    fn drop(&mut self) {
        if self.url.starts_with("postgres") {
            let name = self.url.rsplit('/').next().unwrap();
            program("dropdb", &std::env::var("DATABASE_URL").unwrap(), name);
        }
        let _ = fs::remove_dir_all(&self.work);
    }
}

impl Place {
    pub fn new(key: &str) -> Place {
        let work = unique_dir("backup");
        fs::create_dir_all(&work).unwrap();
        let tests = std::env::var("DATABASE_URL").expect("the tests need DATABASE_URL");
        let url = if tests.starts_with("postgres") {
            let name = work
                .file_name()
                .unwrap()
                .to_string_lossy()
                .replace('-', "_")
                .to_lowercase();
            let (server, _) = tests.rsplit_once('/').unwrap();
            program("createdb", &tests, &name);
            format!("{server}/{name}")
        } else {
            format!("sqlite://{}?mode=rwc", work.join("tollgate.sqlite").display())
        };
        let left = Left {
            url: url.clone(),
            work: work.clone(),
        };
        Place {
            app: Place::open(&url, &work, key),
            url,
            work,
            _left: left,
        }
    }

    fn open(url: &str, work: &Path, key: &str) -> Application {
        Place::configured(url, work, key).create()
    }

    fn configured(url: &str, work: &Path, key: &str) -> ApplicationBuilder {
        app::testing::on_its_own_database()
            .with_env("DATABASE_URL", url)
            .with_env("APP_KEY", key)
            .with_env("TOLLGATE_WORK_DIR", work.join("work").display().to_string())
    }

    /// The same Tollgate with one setting more.
    pub fn with(&self, name: &'static str, value: &str) -> Application {
        Place::configured(&self.url, &self.work, KEY)
            .with_env(name, value)
            .create()
    }

    /// The same Tollgate as a new process finds it.
    pub fn again(&self) -> Application {
        Place::open(&self.url, &self.work, KEY)
    }

    /// Takes all of it away before the test goes on.
    pub fn gone(self) {}
}

fn program(name: &str, server: &str, database: &str) {
    let mut command = Command::new(name);
    if name == "dropdb" {
        command.arg("--force");
    }
    did(command.arg(format!("--maintenance-db={server}")).arg(database));
}

pub fn did(command: &mut Command) {
    let done = command.output().unwrap();
    // A test that failed already says why.
    if !std::thread::panicking() {
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
    }
}
