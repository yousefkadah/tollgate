//! Connecting a code host by allowing Tollgate there.
//!
//! The host makes an app for the organization and sends the person back with a code that
//! buys the app's key. Approved code is later delivered with that key, so three things
//! must hold:
//!
//! - The answer is to a connection this person started, for this organization
//!   ([`accept`]). Otherwise a link could slip someone else's app into their browser, and
//!   their code would be delivered to whoever owns it.
//! - The app is used only on the account it was made on ([`counts`]). Its owner could let
//!   others install it too, and theirs aren't this organization's repositories.
//! - An organization can connect several accounts, and each project's code goes through its
//!   own ([`carries`]). Otherwise a company's code could travel with a personal account.

/// How long the host's code works, and so how long an answer is waited for.
pub const ANSWER_SECONDS: i64 = 3600;

/// A connection someone started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt<'a> {
    /// The random value sent with it, which only this person's browser and the host know.
    pub state: &'a str,
    /// Who started it.
    pub person: u64,
    /// The organization it is for.
    pub organization: u64,
    /// When, in seconds since the epoch.
    pub started_at: i64,
}

/// What came back through a browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer<'a> {
    /// The random value in the address.
    pub state: Option<&'a str>,
    /// Who is logged in to that browser.
    pub person: u64,
    /// The organization the address names.
    pub organization: u64,
    /// Now, in seconds since the epoch.
    pub at: i64,
}

/// Whether `answer` completes `attempt`.
pub fn accept(attempt: &Attempt<'_>, answer: &Answer<'_>) -> bool {
    !attempt.state.is_empty()
        && answer.state == Some(attempt.state)
        && answer.person == attempt.person
        && answer.organization == attempt.organization
        && (0..=ANSWER_SECONDS).contains(&answer.at.saturating_sub(attempt.started_at))
}

/// Whether an app made on `owner` may be used where it is installed on `account`.
pub fn counts(owner: &str, account: &str, suspended: bool) -> bool {
    !owner.is_empty() && !suspended && account.eq_ignore_ascii_case(owner)
}

/// An account an organization connected at a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Account<'a> {
    /// Whose connection it is.
    pub organization: u64,
    /// The service, such as `github`.
    pub host: &'a str,
    /// For an app, the one account it is on. A token has none: its host says what it reaches.
    pub only: Option<&'a str>,
}

/// A repository whose code is read and delivered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repository<'a> {
    /// The organization whose project it is.
    pub organization: u64,
    /// The service it is on.
    pub host: &'a str,
    /// Its path there, which starts with the account that owns it.
    pub path: &'a str,
}

/// Why an account may not carry a repository's code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mismatch {
    /// Another organization connected it.
    Organization,
    /// It is at another host.
    Host,
    /// It is an app on an account that doesn't own the repository.
    Account,
}

/// Whether the code of `repository` may be read and delivered with `account`.
pub fn carries(account: &Account<'_>, repository: &Repository<'_>) -> Result<(), Mismatch> {
    if account.organization != repository.organization {
        return Err(Mismatch::Organization);
    }
    if account.host != repository.host {
        return Err(Mismatch::Host);
    }
    let Some(only) = account.only else { return Ok(()) };
    match repository.path.split_once('/') {
        Some((owner, name)) if !owner.is_empty() && !name.is_empty() && owner.eq_ignore_ascii_case(only) => Ok(()),
        _ => Err(Mismatch::Account),
    }
}
