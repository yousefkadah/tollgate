//! What work that takes minutes says of itself meanwhile, for whoever waits for it in another
//! program. It is kept in the cache, since it is worth nothing once the work is done.

use std::pin::pin;
use std::time::{Duration, Instant};

use laravel::cache;
use laravel::task;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;

/// How often the work is looked at, and how often it is told when nothing changed.
const LOOKS: Duration = Duration::from_secs(1);
const TELLS: Duration = Duration::from_secs(10);

/// Waits for `working` and keeps what it `says` under `key`: at once when where it `stands`
/// changed, and every few seconds besides, so that silence means it is gone.
pub async fn told<T, S: PartialEq, K: Serialize>(
    key: &str,
    stands: impl Fn() -> S,
    says: impl Fn() -> K,
    working: impl Future<Output = T>,
) -> T {
    let mut working = pin!(working);
    let mut last: Option<(S, Instant)> = None;
    loop {
        let now = stands();
        if last
            .as_ref()
            .is_none_or(|(before, at)| *before != now || at.elapsed() >= TELLS)
        {
            // Whoever waits sees less without it. The work doesn't need it.
            if let Err(error) = cache::put(key, says(), 1.day()).await {
                tracing::warn!(%error, key, "could not tell how far the work is");
            }
            last = Some((now, Instant::now()));
        }
        task::select! {
            done = &mut working => {
                if let Err(error) = cache::forget(key).await {
                    tracing::warn!(%error, key, "could not forget how far the work was");
                }
                return done;
            }
            () = task::sleep(LOOKS) => {}
        }
    }
}

/// How many seconds ago `at` was.
pub fn since(at: Timestamp) -> u64 {
    let now = laravel::now().timestamp().as_second();
    u64::try_from(now - at.as_second()).unwrap_or(0)
}
