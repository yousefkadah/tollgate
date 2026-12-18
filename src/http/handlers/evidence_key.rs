use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::evidence::SigningKey;

/// The public half of the evidence signing key, for anyone checking a statement.
pub async fn show() -> laravel::Result<Json<Value>> {
    let key = SigningKey::configured()?.or_abort(404)?;
    Ok(Json(json!({
        "keyid": key.keyid(),
        "algorithm": "ed25519",
        "public_key": STANDARD.encode(key.public_key()),
    })))
}
