//! Programs that Tollgate starts and waits for. They end with it. Only if Tollgate itself is
//! killed can't it see to that, and then they work on with nobody to wait for them. So it writes
//! down which one it started, for whoever needs its place next.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use laravel::task;

/// How long a program that is asked to end has to do so by itself.
pub const GRACE: Duration = Duration::from_secs(5);

/// Writes down at `place` that `program` is at work.
pub fn remember(place: &Path, program: &Child) -> io::Result<()> {
    // When it began tells it from a later program with the same number, which is none of ours.
    let seen = look(program.id()).ok_or_else(|| io::Error::other("the system doesn't say when it began"))?;
    fs::write(place, format!("{} {}", program.id(), seen.began))
}

/// Ends the program that was written down at `place`, if it is still at work.
pub async fn end(place: &Path) -> laravel::Result<()> {
    let written = match fs::read_to_string(place) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        written => written?,
    };
    let Some((id, began)) = written.split_once(' ') else {
        return Ok(());
    };
    let Ok(id) = id.parse() else { return Ok(()) };
    let is_at_work = || look(id).is_some_and(|seen| !seen.ended && seen.began == began);
    for signal in ["TERM", "KILL"] {
        if is_at_work() {
            tracing::warn!(program = id, signal, "ending a program that nobody waits for any more");
            send(signal, id);
        }
        let asked = Instant::now();
        while is_at_work() && asked.elapsed() < GRACE {
            task::sleep(Duration::from_millis(50)).await;
        }
    }
    match is_at_work() {
        false => Ok(()),
        true => Err(laravel::Error::msg(format!(
            "Program {id} is still at work in {}, and Tollgate can’t end it.",
            place.display()
        ))),
    }
}

/// Asks `program` to end, as closing its window would.
pub fn ask_to_end(program: &Child) {
    send("TERM", program.id());
}

/// Rust has no way of its own to send another signal than the one that kills.
fn send(signal: &str, id: u32) {
    let _ = Command::new("kill")
        .args(["-s", signal, &id.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// What the system says of a program.
#[derive(Debug, PartialEq)]
struct Seen {
    /// It has ended, and keeps its number until whoever started it looks.
    ended: bool,
    began: String,
}

/// Looks for the program with the number `id`. `None` if there is none.
fn look(id: u32) -> Option<Seen> {
    // Linux has the exact time there. Its ps works it out anew, and is a second off now and then.
    if let Ok(told) = fs::read_to_string(format!("/proc/{id}/stat")) {
        return on_linux(&told);
    }
    let told = Command::new("ps")
        .args(["-o", "stat=", "-o", "lstart=", "-p", &id.to_string()])
        // In the same words whoever asks, and wherever this computer has gone since.
        .envs([("LC_ALL", "C"), ("TZ", "UTC")])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let told = String::from_utf8_lossy(&told.stdout);
    let (state, began) = told.trim().split_once(' ')?;
    Some(Seen {
        ended: state.starts_with('Z'),
        began: began.trim().to_string(),
    })
}

/// Reads `/proc/<id>/stat`: the number, the name in brackets, the state, and as the 22nd of all
/// the time from the start of the system to that of the program.
fn on_linux(told: &str) -> Option<Seen> {
    // The name may have brackets and spaces of its own.
    let (_, told) = told.rsplit_once(") ")?;
    let mut told = told.split(' ');
    Some(Seen {
        ended: told.next()?.starts_with('Z'),
        began: told.nth(18)?.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program at work, until the test is over.
    struct AtWork(Child);

    impl AtWork {
        fn new() -> AtWork {
            AtWork(Command::new("sleep").arg("60").spawn().unwrap())
        }

        fn has_ended(&self) -> bool {
            look(self.0.id()).is_none_or(|seen| seen.ended)
        }
    }

    impl Drop for AtWork {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[laravel::test]
    async fn only_the_program_that_was_written_down_is_ended() -> laravel::Result<()> {
        let place = std::env::temp_dir().join(format!("tollgate-program-{}", std::process::id()));
        end(&place).await?;

        // The same number, and another beginning: that one came later, and is somebody else's.
        let another = AtWork::new();
        fs::write(&place, format!("{} Thu Jan  1 00:00:00 1970", another.0.id()))?;
        end(&place).await?;
        assert!(!another.has_ended());

        let ours = AtWork::new();
        remember(&place, &ours.0)?;
        end(&place).await?;
        assert!(ours.has_ended() && !another.has_ended());
        end(&place).await?;
        fs::remove_file(&place)?;
        Ok(())
    }

    #[test]
    fn linux_says_when_a_program_began() {
        let told = |state: &str| {
            format!(
                "4711 (a (b) c) {state} 1 4711 4711 0 -1 4194304 512 0 0 0 7 3 0 0 20 0 9 0 98765 104857600 2048 18446744073709551615 1 1 0"
            )
        };
        for (state, ended) in [("S", false), ("Z", true)] {
            let began = "98765".to_string();
            assert_eq!(on_linux(&told(state)), Some(Seen { ended, began }));
        }
        assert_eq!(on_linux("4711 (sleep"), None);
    }
}
