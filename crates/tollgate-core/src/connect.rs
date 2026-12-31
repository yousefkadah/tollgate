//! Connecting a code host by allowing Tollgate there.
//!
//! The host makes an app for the organization and sends the person back with a code that
//! buys the app's key. Approved code is later delivered with that key, so four things
//! must hold:
//!
//! - The answer is to a connection this person started, for this organization
//!   ([`accept`]). Otherwise a link could slip someone else's app into their browser, and
//!   their code would be delivered to whoever owns it.
//! - It is from the server that was asked. That one sees the attempt, so it could send the
//!   person on to another service with it, and would be handed the other's answer. Each server
//!   has a page of its own to send people back to ([`page_of`]), and [`accept`] compares it.
//! - The app is used only on the account it was made on ([`counts`]). Its owner could let
//!   others install it too, and theirs aren't this organization's repositories.
//! - An organization can connect several accounts, and each project's code goes through its
//!   own ([`carries`]). Otherwise a company's code could travel with a personal account.
//!
//! Some services say themselves where their sign-in is. They are believed only about their
//! own servers ([`is_at`]), and a system an organization runs itself only about the very one it
//! is on ([`is_on`]). Otherwise it could name another service's sign-in as its own, and would be
//! handed what lets a person in there.
//!
//! A sign-in can reach several places at once, such as a person's own organization and their
//! company's. It is used for the one that is meant, and never for a guess ([`place`]).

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
    /// The page the server was told to send them back to.
    pub page: &'a str,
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
    /// The page they came back to.
    pub page: &'a str,
    /// Now, in seconds since the epoch.
    pub at: i64,
}

/// Whether `answer` completes `attempt`.
pub fn accept(attempt: &Attempt<'_>, answer: &Answer<'_>) -> bool {
    !attempt.state.is_empty()
        && answer.state == Some(attempt.state)
        && answer.person == attempt.person
        && answer.organization == attempt.organization
        && answer.page == attempt.page
        && (0..=ANSWER_SECONDS).contains(&answer.at.saturating_sub(attempt.started_at))
}

/// What the page is called that people come back to from the server at `address`, such as
/// `gitlab.example.com`. No other server's is called the same. Empty for an address without
/// HTTPS, where nobody signs in.
pub fn page_of(address: &str) -> String {
    let rest = address.strip_prefix("https://").unwrap_or_default();
    let server = rest.split(['/', '?', '#']).next().unwrap_or_default();
    server
        .bytes()
        .map(|byte| match byte.to_ascii_lowercase() {
            b @ (b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-') => char::from(b).to_string(),
            b => format!("_{b:02x}"),
        })
        .collect()
}

/// Whether an app made on `owner` may be used where it is installed on `account`.
pub fn counts(owner: &str, account: &str, suspended: bool) -> bool {
    !owner.is_empty() && !suspended && account.eq_ignore_ascii_case(owner)
}

/// Whether `address` is a page of `domain` or of a name below it, over HTTPS.
///
/// The person signs in at such an address, and what keeps them signed in is sent to one. So
/// anything that two programs could read differently, such as a port, a user name or a
/// backslash, is no address of the service.
pub fn is_at(address: &str, domain: &str) -> bool {
    let Some(rest) = address.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    let below = host.strip_suffix(domain).is_some_and(|name| name.ends_with('.'));
    !domain.is_empty()
        && (host == domain || below)
        && host.split('.').all(|part| !part.is_empty() && part.bytes().all(plain))
        && rest.bytes().all(|b| b.is_ascii_graphic() && b != b'\\')
}

/// Whether `address` is on the server that `own` is on, by the same name and port, over HTTPS.
/// What two programs could read differently is on none, as for [`is_at`].
pub fn is_on(address: &str, own: &str) -> bool {
    server(address).is_some_and(|there| server(own) == Some(there))
}

/// The name of the server that `address` is on, with its port if that isn't the usual one.
fn server(address: &str) -> Option<&str> {
    let rest = address.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let (host, port) = authority.split_once(':').unwrap_or((authority, "443"));
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
    let named = host.split('.').all(|part| !part.is_empty() && part.bytes().all(plain));
    let readable = rest.bytes().all(|b| b.is_ascii_graphic() && b != b'\\');
    let known = (1..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit());
    (named && readable && known).then_some(if port == "443" { host } else { authority })
}

/// What is known of the place that a sign-in is meant for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meant<'a> {
    /// Nothing: no place is connected, and nobody named one.
    Unsaid,
    /// This one is connected and works. Who signs in again may want to stay there, or to move.
    InUse(&'a str),
    /// This one: somebody named it, or it was connected and stopped working.
    This(&'a str),
}

/// Which of the places that a sign-in `reached` it is used for. Where there is none, its person
/// has to say which: of several it is never a guess, and a connection doesn't move by itself.
pub fn place<'a>(reached: &[&'a str], meant: Meant) -> Option<&'a str> {
    match (meant, reached) {
        (Meant::This(place), _) => reached.iter().copied().find(|one| *one == place),
        (Meant::InUse(place), [only]) => (*only == place).then_some(*only),
        (Meant::Unsaid, [only]) => Some(only),
        _ => None,
    }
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
