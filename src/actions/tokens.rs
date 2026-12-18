use laravel::model::create;
use laravel::str;
use tollgate_core::hash::sha256;

use crate::models::{ApiToken, Scope, User};

/// Issues an API token and returns it with the plain token, which is shown once and
/// never stored.
pub async fn issue(user: &User, name: &str, scopes: Vec<Scope>) -> laravel::Result<(ApiToken, String)> {
    let plain = format!("tg_{}", str::random(40));
    let token_hash = sha256(plain.as_bytes()).to_hex();

    let token = create!(ApiToken {
        user_id: user.id,
        name,
        token_hash,
        scopes,
    })
    .await?;

    Ok((token, plain))
}
