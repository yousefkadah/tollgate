use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use tollgate_core::plan::Standing;

use crate::models::User;

/// A person's own ChatGPT plan, which pays for the runs they start on a plan route. Its
/// tokens are encrypted at rest, never reach a browser, an API client or a sandbox, and
/// are deleted when the person disconnects. The registration is kept, as OpenAI asks, so
/// that signing in again doesn't register Tollgate twice.
#[model]
pub struct ChatgptAccount {
    pub id: u64,
    pub user_id: u64,
    /// The client ID OpenAI issued to this person's registration.
    pub client_id: String,
    /// The account's ID at OpenAI.
    #[serde(skip)]
    pub subject: String,
    /// Names this installation to OpenAI. Random, and not a credential.
    #[serde(skip)]
    pub host_id: String,
    pub email: Option<String>,
    #[serde(skip)]
    pub access_token: Option<Encrypted<String>>,
    #[serde(skip)]
    pub refresh_token: Option<Encrypted<String>>,
    /// When the access token stops working.
    pub expires_at: Option<Timestamp>,
    pub connected_at: Option<Timestamp>,
    /// The most tokens Tollgate may use in seven days, if the person set a limit.
    pub weekly_token_limit: Option<i64>,
    /// Why OpenAI last refused the plan, until a call works again.
    pub notice: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl ChatgptAccount {
    /// Whether the plan can be used, given what Tollgate used of it this week.
    pub fn standing(&self, week_used: u64) -> Standing {
        if self.refresh_token.is_none() {
            return match self.connected_at {
                Some(_) => Standing::SignInExpired,
                None => Standing::NotConnected,
            };
        }
        match self.week_limit() {
            Some(limit) if week_used >= limit => Standing::WeekUsed,
            _ => Standing::Ready,
        }
    }

    pub fn week_limit(&self) -> Option<u64> {
        self.weekly_token_limit
            .map(|limit| u64::try_from(limit).unwrap_or_default())
    }
}
