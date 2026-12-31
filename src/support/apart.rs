//! Work that outlives the terminal it was asked for in. A terminal that is closed, and Ctrl+C in
//! one, ends every program of the group it runs there, so this work gets a group of its own.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use laravel::task;

/// How long the log may get before it starts over.
const LONGEST_LOG: u64 = 1024 * 1024;

/// Whether another program of this Tollgate can go on with a run. Only the `sync` queue runs one
/// where it is asked to go on, and a workflow kept in memory is there for this program alone.
pub fn is_possible() -> bool {
    let config = laravel::config();
    config.queue.default == "sync" && config.workflow.default != "memory"
}

/// Starts `command` of this Tollgate apart from the terminal. What it logs goes to
/// `logs/apart.log` in the storage folder, because the terminal may be gone by then.
pub fn start(command: &[&str]) -> io::Result<Child> {
    Command::new(std::env::current_exe()?)
        .args(command)
        .args(["--no-interaction", "--quiet"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log().map_or_else(|_| Stdio::null(), Stdio::from))
        .process_group(0)
        .spawn()
}

/// Waits for the end of `program`, which nobody else asks after: one that ended stays in the
/// system's list until someone does.
pub fn look_after(mut program: Child) {
    task::spawn(async move {
        while let Ok(None) = program.try_wait() {
            task::sleep(Duration::from_secs(1)).await;
        }
    });
}

/// Where that work logs what goes wrong.
pub fn log_path() -> PathBuf {
    laravel::config().app.storage_path("logs/apart.log")
}

fn log() -> io::Result<File> {
    let path = log_path();
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    if fs::metadata(&path).is_ok_and(|log| log.len() > LONGEST_LOG) {
        fs::remove_file(&path)?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}
