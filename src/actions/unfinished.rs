//! What a person started and has to finish, such as a sign-in at a service: one of a kind at a
//! time, for an hour, and encrypted, because it can hold tokens.
//!
//! It isn't kept in their session. Pages ask for what is new every few seconds, and such a
//! request writes the whole session back as it was when it began.

use laravel::time::ToSpan;
use laravel::{cache, crypt};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::models::User;

fn key(kind: &str, user: &User) -> String {
    format!("unfinished:{kind}:{}", user.id)
}

/// Keeps `started` for `user`, in place of an earlier one of that kind.
pub async fn keep<T: Serialize>(kind: &str, user: &User, started: &T) -> laravel::Result<()> {
    cache::put(&key(kind, user), crypt::encrypt(started)?, 1.hour()).await
}

pub async fn find<T: DeserializeOwned>(kind: &str, user: &User) -> laravel::Result<Option<T>> {
    let kept: Option<String> = cache::get(&key(kind, user)).await?;
    // After an update, one from before it may not be readable.
    Ok(kept.and_then(|kept| crypt::decrypt(&kept).ok()))
}

pub async fn forget(kind: &str, user: &User) -> laravel::Result<()> {
    cache::forget(&key(kind, user)).await?;
    Ok(())
}
