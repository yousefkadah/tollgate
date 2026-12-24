//! The second step of a sign-in with a password: a code from an app on the person's phone,
//! or one of a few codes they put away for when the phone is gone.
//!
//! The codes are the ones every authenticator app makes (RFC 6238: SHA-1, six digits, thirty
//! seconds). The app computes the keyed hash; what a hash says as a code, which moments
//! count, and that no code opens twice are decided here.

/// How long one code shows.
pub const STEP_SECONDS: u64 = 30;

/// How many digits a code has.
pub const DIGITS: usize = 6;

/// How many codes a person puts away. Each opens once.
pub const SPARE_CODES: usize = 8;

/// How many minutes someone has to give their code after their password.
pub const WAIT_MINUTES: u64 = 10;

/// The moments whose codes count at `now`, in seconds: this one, and the one before and
/// after it, for clocks that run a little off.
pub fn steps(now: u64) -> [u64; 3] {
    let step = now / STEP_SECONDS;
    [step.saturating_sub(1), step, step.saturating_add(1)]
}

/// The code an authenticator app shows for the HMAC-SHA1 of one moment (RFC 4226, 5.3).
/// `None` if `mac` isn't one.
pub fn code(mac: &[u8]) -> Option<String> {
    let mac: &[u8; 20] = mac.try_into().ok()?;
    let start = usize::from(mac[19] & 0x0f);
    let four = [mac[start] & 0x7f, mac[start + 1], mac[start + 2], mac[start + 3]];
    Some(format!("{:06}", u32::from_be_bytes(four) % 1_000_000))
}

/// The moment whose code `given` is, among the `expected` ones, if it opens. A moment that
/// opened before, or lies before one that did, doesn't open again, so a code someone saw
/// over a shoulder is worth nothing once it was used.
pub fn opens(given: &str, expected: &[(u64, String)], last: Option<u64>) -> Option<u64> {
    let given: String = given.chars().filter(|c| !c.is_whitespace()).collect();
    if given.len() != DIGITS || !given.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut found = None;
    for (step, code) in expected {
        // Every code is compared whole, so how long this takes says nothing about them.
        let differs =
            code.len() != given.len() || code.bytes().zip(given.bytes()).fold(0, |all, (a, b)| all | (a ^ b)) != 0;
        if !differs && last.is_none_or(|last| *step > last) {
            found = Some(*step);
        }
    }
    found
}

/// Whether someone who gave their password at `at` may still give their code at `now`, both
/// in seconds.
pub fn waits(at: u64, now: u64) -> bool {
    at <= now && now - at < WAIT_MINUTES * 60
}
