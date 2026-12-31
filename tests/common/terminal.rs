//! Tollgate's own program in a terminal, beside a test that looks on, and checks that wait
//! until the test lets them go.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use app::models::CheckSpec;
use laravel::Application;
use laravel::task;

use super::place::{KEY, Place, did};
use super::{Scratch, unique_dir};

/// How long anything here may take, on a computer that is busy with other tests.
const PATIENCE: Duration = Duration::from_secs(30);

/// Something that waits until it is let go, for twenty seconds at most.
pub struct Held(pub PathBuf);

impl Held {
    pub fn new(scratch: &mut Scratch) -> Held {
        let folder = scratch.keep(unique_dir("held"));
        fs::create_dir_all(&folder).unwrap();
        Held(folder)
    }

    /// A script that says it began, waits, and then does `then`.
    pub fn script(&self, then: &str) -> String {
        let (began, go) = (self.0.join("began"), self.0.join("go"));
        format!(
            "touch '{}'; n=0; while [ ! -e '{}' ] && [ $n -lt 400 ]; do sleep 0.05; n=$((n+1)); done; {then}",
            began.display(),
            go.display()
        )
    }

    /// The same as a check.
    pub fn check(&self, name: &str, then: &str) -> CheckSpec {
        CheckSpec {
            name: name.into(),
            command: vec!["sh".into(), "-c".into(), self.script(then)],
        }
    }

    pub fn began(&self) -> bool {
        self.0.join("began").exists()
    }

    pub fn let_go(&self) {
        fs::write(self.0.join("go"), "").unwrap();
    }
}

/// Waits until `is` holds. `what` says what never came.
pub async fn until(what: &str, mut is: impl AsyncFnMut() -> bool) {
    let began = Instant::now();
    while !is().await {
        assert!(began.elapsed() < PATIENCE, "{what}");
        task::sleep(Duration::from_millis(20)).await;
    }
}

/// A group of processes that a closed terminal hangs up on.
pub struct Terminal {
    program: Child,
    says: PathBuf,
}

impl Terminal {
    /// Types `arguments` after the name of the program, on the Tollgate at `place`.
    pub fn types(place: &Place, arguments: &[&str]) -> Terminal {
        let says = place.work.join(unique_dir("said").file_name().unwrap());
        let out = fs::File::create(&says).unwrap();
        let program = Command::new(env!("CARGO_BIN_EXE_tollgate"))
            .args(arguments)
            .current_dir(&place.work)
            .env_clear()
            .envs(
                ["HOME", "TMPDIR"]
                    .into_iter()
                    .filter_map(|name| Some((name, std::env::var(name).ok()?))),
            )
            // A stand-in for a program is found before the real one.
            .env(
                "PATH",
                format!("{}:{}", bin(place).display(), std::env::var("PATH").unwrap()),
            )
            .envs([("APP_ENV", "local"), ("LOG_CHANNEL", "stderr")])
            .envs(shared(place))
            .stdin(Stdio::null())
            .stdout(out.try_clone().unwrap())
            .stderr(out)
            .process_group(0)
            .spawn()
            .unwrap();
        Terminal { program, says }
    }

    /// Sends `signal` as the terminal does: `HUP` when it is closed, `INT` for Ctrl+C.
    pub fn send(&self, signal: &str) {
        let group = format!("-{}", self.program.id());
        did(Command::new("sh").args(["-c", "kill -s \"$0\" -- \"$1\"", signal, &group]));
    }

    /// Ends the program alone, without a word to it or to whatever it started.
    pub fn crashes(&mut self) {
        self.program.kill().unwrap();
        self.ends();
    }

    pub fn ends(&mut self) {
        let began = Instant::now();
        while self.program.try_wait().unwrap().is_none() {
            assert!(
                began.elapsed() < PATIENCE,
                "the terminal is still busy: {}",
                self.said()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn said(&self) -> String {
        fs::read_to_string(&self.says).unwrap()
    }
}

/// A test that fails leaves no server running.
impl Drop for Terminal {
    fn drop(&mut self) {
        if let Ok(None) = self.program.try_wait() {
            let group = format!("-{}", self.program.id());
            let _ = Command::new("sh")
                .args(["-c", "kill -s KILL -- \"$0\"", &group])
                .status();
            let _ = self.program.wait();
        }
    }
}

/// Everything the program and a test agree on: one database, and the folders runs use.
pub fn shared(place: &Place) -> Vec<(&'static str, String)> {
    let folder = |name: &str| place.work.join(name).display().to_string();
    vec![
        ("DATABASE_URL", place.url.clone()),
        ("APP_KEY", KEY.into()),
        ("WORKFLOW_STORE", "database".into()),
        ("CACHE_STORE", "database".into()),
        ("QUEUE_CONNECTION", "sync".into()),
        ("TOLLGATE_SANDBOX", "local".into()),
        // A folder can stand in for a code host.
        ("TOLLGATE_GIT_PROTOCOLS", "https:file".into()),
        ("TOLLGATE_STAY_AWAKE", "false".into()),
        ("TOLLGATE_WORK_DIR", folder("work")),
        ("TOLLGATE_CLAUDE", folder("claude")),
        ("TOLLGATE_OWN_COMPUTER_DIR", folder("runs")),
    ]
}

/// A test's own Tollgate on the same.
pub fn beside(place: &Place) -> Application {
    let start = app::testing::on_its_own_database();
    let settings = shared(place).into_iter();
    settings
        .fold(start, |app, (name, value)| app.with_env(name, value))
        .create()
}

/// The stand-ins for programs that the Tollgate at `place` finds by their name.
fn bin(place: &Place) -> PathBuf {
    place.work.join("bin")
}

/// Has the Tollgate at `place` wait for the code of a run until `held` is let go, as for a project
/// that takes long to fetch.
pub fn slow_code(place: &Place, held: &Held) {
    fs::create_dir_all(bin(place)).unwrap();
    let git = bin(place).join("git");
    let goes_on = "PATH=\"${PATH#*:}\"; export PATH; exec git \"$@\"";
    fs::write(
        &git,
        format!(
            "#!/bin/sh\ncase \" $* \" in *' ls-tree -r '*) {};; esac\n{goes_on}\n",
            held.script("true")
        ),
    )
    .unwrap();
    fs::set_permissions(&git, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Puts a stand-in for Claude Code at `place`. It does `work` in the folder it is started in.
pub fn claude(place: &Place, work: &str) {
    let claude = place.work.join("claude");
    fs::write(
        &claude,
        format!("#!/bin/sh\n[ \"$1\" = --version ] && {{ echo '2.1.353 (Claude Code)'; exit 0; }}\n{work}\n"),
    )
    .unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
}
