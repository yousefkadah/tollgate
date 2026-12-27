//! The end of `tollgate:claude`: the change is handed over, and whoever waits in the terminal
//! sees how far its checks are. They don't need the terminal.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use laravel::console::{Console, Signal};
use laravel::task;

use super::claude::PULSE;
use crate::actions::own_computer::HandedOver;
use crate::actions::{checking, runs};
use crate::models::AgentRun;
use crate::support::awake;

/// How often it looks how far the checks are.
const LOOKS: Duration = Duration::from_secs(1);

/// Waits until the run went as far as it goes by itself, or until whoever sits here presses
/// Ctrl+C. Returns the run as it stands then.
pub(super) async fn wait(console: &mut Console, mut handed: HandedOver) -> laravel::Result<AgentRun> {
    let leaves = Arc::new(AtomicBool::new(false));
    let pressed = Arc::clone(&leaves);
    console.trap(Signal::Interrupt, move |_| pressed.store(true, Ordering::Relaxed))?;

    let first = loop {
        if handed.is_done().await? || leaves.load(Ordering::Relaxed) {
            return handed.run().await;
        }
        if let Some(checking) = checking::of(&handed.run().await?).await? {
            break checking;
        }
        task::sleep(PULSE).await;
    };
    console.info(format!(
        "You can close this terminal: the checks go on without it. Follow them on {}",
        runs::run_url(handed.run_id())
    ));
    if awake::has_lid() {
        console.info(
            "Leave the lid open, though. A closed Mac sleeps, and the checks stand still until you open it again.",
        );
    }
    if let Some(percent) = awake::on_battery() {
        console.warn(format!(
            "This Mac runs on its battery, at {percent}%. Plug it in: the checks are hard work, and they stop if it runs out."
        ));
    }
    let mut shown = console.spinner(first.says())?;
    let mut looked = Instant::now();
    while !handed.is_done().await? {
        if leaves.load(Ordering::Relaxed) {
            shown.cancel("The checks go on without this terminal.")?;
            return handed.run().await;
        }
        if looked.elapsed() >= LOOKS {
            looked = Instant::now();
            if let Some(checking) = checking::of(&handed.run().await?).await? {
                shown.message(checking.says());
            }
        }
        task::sleep(PULSE).await;
    }
    shown.finish("The checks are done.")?;
    handed.run().await
}
