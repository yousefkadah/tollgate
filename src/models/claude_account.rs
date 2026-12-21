use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use tollgate_core::own_computer::{self, WeekUse};

use crate::models::User;

/// A person's own Claude plan, as far as Tollgate knows it: how much of the week their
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
    pub reported_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl ClaudeAccount {
    /// The week under way as last reported, or `None` if that week is over.
    pub fn week(&self) -> Option<WeekUse> {
        let resets_at = u64::try_from(self.week_resets_at.as_ref()?.as_second()).ok()?;
        WeekUse::reported(f64::from(self.week_used_percent?), resets_at, now())
    }

    pub fn limit(&self) -> Option<u8> {
        self.week_limit_percent
            .map(|percent| u8::try_from(percent.clamp(0, 100)).unwrap_or(100))
    }

    /// Whether the week has reached the person's limit.
    pub fn stopped(&self) -> bool {
        own_computer::week_reached(self.limit(), self.week(), now())
    }
}

fn now() -> u64 {
    u64::try_from(laravel::now().timestamp().as_second()).unwrap_or_default()
}
