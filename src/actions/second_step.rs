//! The code from an authenticator app that follows a password. What a code is, which moments
//! count and that none opens twice are the trust core's (`tollgate_core::second_step`).

use aws_lc_rs::hmac;
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use laravel::cache;
use laravel::db::Json;
use laravel::model::update;
use laravel::str;
use laravel::time::{Timestamp, ToSpan};
use tollgate_core::hash::sha256;
use tollgate_core::second_step::{self, SPARE_CODES, STEP_SECONDS};

use crate::models::User;

/// What authenticator apps read keys in (RFC 4648).
const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Whether a code is asked for after this person's password.
pub fn on(user: &User) -> bool {
    user.second_step_at.is_some() && user.second_step_key.is_some()
}

/// A new key for the person's app. Nothing asks for its codes until [`turn_on`].
pub async fn begin(user: &mut User) -> laravel::Result<String> {
    let mut bytes = [0_u8; 20];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| laravel::Error::msg("The system gave no random bytes."))?;
    let key = base32(&bytes);
    update!(user {
        second_step_key: Some(key.clone()),
        second_step_at: None::<Timestamp>,
        second_step_used: None::<i64>,
        spare_codes: None::<Json<Vec<String>>>,
    })
    .await?;
    Ok(key)
}

/// The key as an authenticator app takes it from a picture.
pub fn address(user: &User, key: &str) -> String {
    let service = laravel::config().app.name.clone();
    let encoded = |text: &str| url_encoded(text);
    format!(
        "otpauth://totp/{}:{}?secret={key}&issuer={}&algorithm=SHA1&digits={}&period={STEP_SECONDS}",
        encoded(&service),
        encoded(&user.email),
        encoded(&service),
        second_step::DIGITS,
    )
}

/// Turns the second step on once the person's app made a right code, and returns the codes
/// to put away, which are shown only now. `None` if the code is wrong.
pub async fn turn_on(user: &mut User, code: &str) -> laravel::Result<Option<Vec<String>>> {
    let Some(step) = opened(user, code)? else {
        return Ok(None);
    };
    let spare: Vec<String> = (0..SPARE_CODES)
        .map(|_| {
            let code = str::random(10).to_lowercase();
            format!("{}-{}", &code[..5], &code[5..])
        })
        .collect();
    update!(user {
        second_step_at: Some(laravel::now().timestamp()),
        second_step_used: Some(i64::try_from(step)?),
        spare_codes: Some(Json(spare.iter().map(|code| hashed(code)).collect::<Vec<_>>())),
    })
    .await?;
    Ok(Some(spare))
}

/// Forgets the key and the codes put away: the password is enough again.
pub async fn turn_off(user: &mut User) -> laravel::Result<()> {
    update!(user {
        second_step_key: None::<String>,
        second_step_at: None::<Timestamp>,
        second_step_used: None::<i64>,
        spare_codes: None::<Json<Vec<String>>>,
    })
    .await?;
    Ok(())
}

/// Whether `code` lets `user` in: the one their app shows, or one they put away. Either
/// opens once, also when two people send it at the same moment.
pub async fn lets_in(user: &User, code: &str) -> laravel::Result<bool> {
    cache::lock(&format!("second-step:{}", user.id), 1.minutes())?
        .block(10.seconds())
        .get(async || {
            let mut user = User::find_or_fail(user.id).await?;
            if !on(&user) {
                return Ok(false);
            }
            if let Some(step) = opened(&user, code)? {
                update!(user {
                    second_step_used: Some(i64::try_from(step)?)
                })
                .await?;
                return Ok(true);
            }
            let given = hashed(&code.trim().to_lowercase());
            let mut left = user.spare_codes.clone().map(|codes| codes.0).unwrap_or_default();
            let before = left.len();
            left.retain(|hash| *hash != given);
            if left.len() == before {
                return Ok(false);
            }
            update!(user {
                spare_codes: Some(Json(left))
            })
            .await?;
            Ok(true)
        })
        .await
}

fn opened(user: &User, code: &str) -> laravel::Result<Option<u64>> {
    let Some(key) = user.second_step_key.as_ref().and_then(|key| bytes_of(key)) else {
        return Ok(None);
    };
    let now = u64::try_from(laravel::now().timestamp().as_second())?;
    let expected: Vec<(u64, String)> = second_step::steps(now)
        .into_iter()
        .filter_map(|step| Some((step, code_at(&key, step)?)))
        .collect();
    let last = user.second_step_used.and_then(|step| u64::try_from(step).ok());
    Ok(second_step::opens(code, &expected, last))
}

/// The code an app with `key` shows at the moment `step`.
fn code_at(key: &[u8], step: u64) -> Option<String> {
    let key = hmac::Key::new(hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, key);
    second_step::code(hmac::sign(&key, &step.to_be_bytes()).as_ref())
}

/// The code for `key`, as shown in an app, at `at`. For tests, which have no phone.
pub fn code_for(key: &str, at: Timestamp) -> Option<String> {
    code_at(&bytes_of(key)?, u64::try_from(at.as_second()).ok()? / STEP_SECONDS)
}

fn hashed(code: &str) -> String {
    sha256(code.as_bytes()).to_hex()
}

fn base32(bytes: &[u8]) -> String {
    let mut text = String::new();
    let (mut held, mut bits) = (0_u32, 0);
    for byte in bytes {
        held = (held << 8) | u32::from(*byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            text.push(char::from(BASE32[(held >> bits) as usize & 31]));
        }
        held &= (1 << bits) - 1;
    }
    if bits > 0 {
        text.push(char::from(BASE32[(held << (5 - bits)) as usize & 31]));
    }
    text
}

fn bytes_of(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let (mut held, mut bits) = (0_u32, 0);
    for letter in text.bytes() {
        let value = BASE32.iter().position(|known| *known == letter)?;
        held = (held << 5) | u32::try_from(value).ok()?;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from((held >> bits) & 255).ok()?);
        }
        held &= (1 << bits) - 1;
    }
    Some(bytes)
}

fn url_encoded(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_makes_the_codes_of_the_standard() {
        // RFC 6238, appendix B, whose eight digits end in the six apps show.
        let key = base32(b"12345678901234567890");
        assert_eq!(key, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        for (at, code) in [(59, "287082"), (1_111_111_109, "081804"), (20_000_000_000, "353130")] {
            let at = Timestamp::from_second(at).unwrap();
            assert_eq!(code_for(&key, at).as_deref(), Some(code));
        }
    }

    #[test]
    fn keys_read_back_as_they_were() {
        for length in 0..24_u8 {
            let bytes: Vec<u8> = (0..length).map(|n| n.wrapping_mul(37)).collect();
            assert_eq!(bytes_of(&base32(&bytes)), Some(bytes));
        }
        assert_eq!(bytes_of("not a key"), None);
    }
}
