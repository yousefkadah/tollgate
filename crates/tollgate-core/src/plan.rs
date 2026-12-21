//! A person's own ChatGPT plan, used for the runs they start.
//!
//! OpenAI lets people use their ChatGPT plan in open-source tools through Sign in with
//! ChatGPT. A sign-in belongs to one person, so three things must hold wherever Tollgate
//! uses one:
//!
//! - It is that person's, for this attempt, and they granted the use of their plan
//!   ([`accept`]).
//! - It serves only runs that person started. Routing passes a plan route over for
//!   anyone who has none ready ([`Standing`], `routing::choose`).
//! - It goes only to OpenAI ([`UPSTREAM`]), whatever address a route names, so nobody who
//!   manages routes can have people's sign-ins sent elsewhere.
//!
//! A plan has no price per call, so tokens limit it instead of money: a run has its own
//! limit, and each person sets how much of their plan Tollgate may use in a week
//! ([`Allowance`]).
//!
//! Checked December 2026 against <https://developers.openai.com/siwc/token-sharing-open-source>.

use std::fmt;

use crate::routing::Usage;

/// Where every call on a person's plan goes, and the only place their sign-in is sent
/// besides [`ISSUER`].
pub const UPSTREAM: &str = "https://api.openai.com";

/// Who issues sign-ins: the `iss` of every ID token.
pub const ISSUER: &str = "https://auth.openai.com";

/// The scope that lets an app use the person's plan. Signing in doesn't include it.
pub const USE_SCOPE: &str = "chatgpt.tokens.use.direct";

/// The days a person's weekly limit covers, counted back from now.
pub const WEEK_DAYS: u32 = 7;

/// What an ID token says, after its signature was checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    /// `iss`: who issued it.
    pub issuer: String,
    /// `aud`: the apps it was issued to.
    pub audience: Vec<String>,
    /// `sub`: the account.
    pub subject: String,
    /// `nonce`: the attempt it answers.
    pub nonce: Option<String>,
    /// `exp`, in seconds since the epoch.
    pub expires_at: u64,
}

/// The sign-in attempt an ID token must answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignIn<'a> {
    /// The client ID issued to this person's registration.
    pub client_id: &'a str,
    /// The random value sent with this attempt.
    pub nonce: &'a str,
    /// The account signing in again, or `None` when any account may.
    pub subject: Option<&'a str>,
    /// Now, in seconds since the epoch.
    pub now: u64,
}

/// Why a sign-in isn't accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignInRefused {
    /// The token isn't from [`ISSUER`].
    OtherIssuer,
    /// The token wasn't issued to this registration alone.
    OtherApp,
    /// The token doesn't answer this attempt.
    OtherAttempt,
    /// The token has expired.
    Expired,
    /// The token names no account.
    NoAccount,
    /// The token is for another account than the one signing in again.
    OtherAccount,
    /// The person signed in without letting Tollgate use their plan.
    PlanNotGranted,
}

impl fmt::Display for SignInRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SignInRefused::OtherIssuer => "The sign-in did not come from OpenAI.",
            SignInRefused::OtherApp => "The sign-in was issued to another app.",
            SignInRefused::OtherAttempt => "The sign-in answers another attempt. Start again.",
            SignInRefused::Expired => "The sign-in has expired. Start again.",
            SignInRefused::NoAccount => "The sign-in names no account.",
            SignInRefused::OtherAccount => "That is a different ChatGPT account from the one connected before.",
            SignInRefused::PlanNotGranted => "ChatGPT signed you in, but Tollgate was not allowed to use your plan.",
        })
    }
}

/// Whether `identity`, with the scopes `granted`, completes `attempt`.
pub fn accept(identity: &Identity, attempt: &SignIn<'_>, granted: &str) -> Result<(), SignInRefused> {
    if identity.issuer != ISSUER {
        return Err(SignInRefused::OtherIssuer);
    }
    if attempt.client_id.is_empty() || identity.audience != [attempt.client_id] {
        return Err(SignInRefused::OtherApp);
    }
    if attempt.nonce.is_empty() || identity.nonce.as_deref() != Some(attempt.nonce) {
        return Err(SignInRefused::OtherAttempt);
    }
    if identity.expires_at <= attempt.now {
        return Err(SignInRefused::Expired);
    }
    if identity.subject.is_empty() {
        return Err(SignInRefused::NoAccount);
    }
    if attempt.subject.is_some_and(|subject| subject != identity.subject) {
        return Err(SignInRefused::OtherAccount);
    }
    if !granted.split_whitespace().any(|scope| scope == USE_SCOPE) {
        return Err(SignInRefused::PlanNotGranted);
    }
    Ok(())
}

/// Whether the person who started a run has a plan it can use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Standing {
    /// They connected none.
    #[default]
    NotConnected,
    /// They must sign in again.
    SignInExpired,
    /// Tollgate used all they allow it in a week.
    WeekUsed,
    /// It can be used.
    Ready,
}

impl fmt::Display for Standing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Standing::NotConnected => "whoever started this run has not connected a ChatGPT plan",
            Standing::SignInExpired => "whoever started this run must sign in to ChatGPT again",
            Standing::WeekUsed => {
                "whoever started this run has reached the weekly limit they set for their ChatGPT plan"
            }
            Standing::Ready => "the ChatGPT plan can be used",
        })
    }
}

/// How much of a plan was used, and may be. All in tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Allowance {
    /// What this run's agent, or this reviewer, has used.
    pub run_used: u64,
    /// The most it may use.
    pub run_limit: u64,
    /// What Tollgate has used of the person's plan in the last [`WEEK_DAYS`] days.
    pub week_used: u64,
    /// The most the person lets it use, if they set a limit.
    pub week_limit: Option<u64>,
}

/// Which limit stops another call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exhausted {
    /// The run's own.
    Run {
        /// The limit, in tokens.
        limit: u64,
    },
    /// The person's weekly one.
    Week {
        /// The limit, in tokens.
        limit: u64,
    },
}

impl fmt::Display for Exhausted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Exhausted::Run { limit } => write!(f, "The run has used its {limit} tokens."),
            Exhausted::Week { limit } => write!(
                f,
                "Tollgate has used the {limit} tokens a week that this ChatGPT plan's owner allows it."
            ),
        }
    }
}

impl Allowance {
    /// The limit that stops another call, if one does. A call under way may pass a limit
    /// by at most that one response, as with a budget in money.
    pub fn exhausted(&self) -> Option<Exhausted> {
        if self.run_used >= self.run_limit {
            return Some(Exhausted::Run { limit: self.run_limit });
        }
        self.week_limit
            .filter(|limit| self.week_used >= *limit)
            .map(|limit| Exhausted::Week { limit })
    }
}

/// What to count for one call: what it reported, or, if it reported nothing, all the run
/// has left, since use that can't be measured must not look free.
pub fn charge(usage: Option<Usage>, run_used: u64, run_limit: u64) -> u64 {
    match usage {
        Some(usage) => usage.input_tokens.saturating_add(usage.output_tokens),
        None => run_limit.saturating_sub(run_used),
    }
}
