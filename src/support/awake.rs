//! A computer that falls asleep stops whatever runs on it. A Mac does so by itself after a while
//! without a person, so Tollgate keeps it from that while an agent or checks are at work on it.
//! Nothing keeps a Mac awake whose lid is closed or whose battery is empty, so whoever waits is told
//! to leave it open and to plug it in.

use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;

use crate::actions::runs;

const KEEPS_AWAKE: &str = "/usr/bin/caffeinate";
const KNOWS_THE_BATTERY: &str = "/usr/bin/pmset";

/// Keeps this Mac from falling asleep by itself until it is dropped. Anywhere else it does
/// nothing, and it never stands in the way of the work it is held for.
#[must_use = "the Mac may fall asleep as soon as this is dropped"]
pub struct Awake(Option<Child>);

impl Awake {
    pub fn hold() -> Awake {
        if !is_kept() {
            return Awake(None);
        }
        // It ends with this program as well, should that be killed.
        let holding = Command::new(KEEPS_AWAKE)
            .args(["-i", "-w", &std::process::id().to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        Awake(
            holding
                .inspect_err(|error| tracing::warn!(%error, "this Mac may fall asleep while a run is at work"))
                .ok(),
        )
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(holding) = &mut self.0 {
            let _ = holding.kill();
            let _ = holding.wait();
        }
    }
}

/// Whether this is a Mac that Tollgate keeps awake while a run is at work on it.
pub fn is_kept() -> bool {
    cfg!(target_os = "macos") && runs::settings().stay_awake
}

/// Whether this is a Mac that sleeps once its lid is closed: one with a battery.
pub fn has_lid() -> bool {
    static LID: OnceLock<bool> = OnceLock::new();
    *LID.get_or_init(|| battery().contains("InternalBattery"))
}

/// How much is left in this Mac's battery, in percent, while nothing charges it. Checks are hard
/// work, and a Mac that runs out of power stops them, awake or not.
pub fn on_battery() -> Option<u8> {
    has_lid().then(battery).as_deref().and_then(left_in)
}

/// The same, in what `pmset -g batt` says.
pub fn left_in(told: &str) -> Option<u8> {
    let (source, batteries) = told.split_once('\n')?;
    if !source.contains("'Battery Power'") {
        return None;
    }
    let (before, _) = batteries.split_once('%')?;
    before.rsplit(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

/// What this Mac says about its battery: nothing, anywhere else.
fn battery() -> String {
    if !cfg!(target_os = "macos") {
        return String::new();
    }
    let told = Command::new(KNOWS_THE_BATTERY)
        .args(["-g", "batt"])
        .stdin(Stdio::null())
        .output();
    told.map(|told| String::from_utf8_lossy(&told.stdout).into_owned())
        .unwrap_or_default()
}
