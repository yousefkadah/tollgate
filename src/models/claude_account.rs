use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use tollgate_core::own_computer::{self, PlanUse, Window};

use crate::models::User;

/// A person's own Claude plan, as far as Tollgate knows it: how much of each limit their
/// Claude Code said is used, and where they want it to stop. Never their sign-in, which
/// stays with Claude Code on their computer.
#[model]
pub struct ClaudeAccount {
    pub id: u64,
    pub user_id: u64,
    /// The percentage of their week at which Claude Code stops, if they set one.
    pub week_limit_percent: Option<i32>,
    /// The percentage used, on everything the plan covers, when it was last reported.
    pub week_used_percent: Option<i32>,
    pub week_resets_at: Option<Timestamp>,
    /// The same three for the limit of each five hours.
    pub five_hour_limit_percent: Option<i32>,
    pub five_hour_used_percent: Option<i32>,
    pub five_hour_resets_at: Option<Timestamp>,
    pub reported_at: Option<Timestamp>,
    /// When the limit they were told is reached resets. Empty once they were told it has.
    pub told_until: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

/// A limit of the plan that is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reached {
    pub used: PlanUse,
    /// Whether it is the share the person set, which stops Claude Code, and not only the
    /// plan's own end.
    pub by_share: bool,
}

impl ClaudeAccount {
    /// What was last reported of `window`, or `None` once that one is over.
    pub fn used(&self, window: Window) -> Option<PlanUse> {
        let (percent, resets_at) = match window {
            Window::FiveHours => (self.five_hour_used_percent, &self.five_hour_resets_at),
            Window::Week => (self.week_used_percent, &self.week_resets_at),
        };
        let resets_at = u64::try_from(resets_at.as_ref()?.as_second()).ok()?;
        PlanUse::reported(window, f64::from(percent?), resets_at, now())
    }

    /// The share of `window` at which the person wants Claude Code to stop.
    pub fn share(&self, window: Window) -> Option<u8> {
        match window {
            Window::FiveHours => self.five_hour_limit_percent,
            Window::Week => self.week_limit_percent,
        }
        .map(|percent| u8::try_from(percent.clamp(0, 100)).unwrap_or(100))
    }

    /// Whether a share the person set is reached, so Claude Code stops.
    pub fn stopped(&self) -> bool {
        self.stopped_in().is_some()
    }

    /// The window whose share is reached: the one that resets last, if both are.
    pub fn stopped_in(&self) -> Option<Window> {
        Window::ALL
            .into_iter()
            .filter(|window| own_computer::share_reached(self.share(*window), self.used(*window), now()))
            .max_by_key(|window| self.used(*window).map(PlanUse::resets_at))
    }

    /// The limit that is reached: the one that resets last, if both are.
    pub fn reached(&self) -> Option<Reached> {
        Window::ALL
            .into_iter()
            .filter_map(|window| {
                let used = self.used(window)?;
                let by_share = own_computer::share_reached(self.share(window), Some(used), now());
                (by_share || used.used_up(now())).then_some(Reached { used, by_share })
            })
            .max_by_key(|reached| reached.used.resets_at())
    }
}

/// How long until `resets_at`, in words, such as "in 3 hours".
pub fn resets_in(used: PlanUse) -> String {
    let minutes = used.resets_at().saturating_sub(now()).div_ceil(60);
    let (count, unit) = match minutes {
        ..=1 => return "in a minute".to_string(),
        2..=90 => (minutes, "minutes"),
        91..=2160 => ((minutes + 30) / 60, "hours"),
        _ => ((minutes + 720) / 1440, "days"),
    };
    format!("in {count} {unit}")
}

fn now() -> u64 {
    u64::try_from(laravel::now().timestamp().as_second()).unwrap_or_default()
}
