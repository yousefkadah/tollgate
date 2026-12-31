//! What a sign-in service says about someone, checked against its keys.

use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;

/// A token's claims, if the key it names among `keys` signed it with RS256. Any other
/// algorithm is refused, whatever the token's header asks for.
pub fn claims(token: &str, keys: &Value) -> Option<Value> {
    let mut parts = token.split('.');
    let (header, claims, signature) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let decode = |part: &str| URL_SAFE_NO_PAD.decode(part).ok();
    let read: Value = serde_json::from_slice(&decode(header)?).ok()?;
    if read["alg"] != "RS256" {
        return None;
    }
    let id = read["kid"].as_str()?;
    let key = keys["keys"]
        .as_array()?
        .iter()
        .find(|key| key["kid"] == id && key["kty"] == "RSA")?;
    let key = RsaPublicKeyComponents {
        n: decode(key["n"].as_str()?)?,
        e: decode(key["e"].as_str()?)?,
    };
    key.verify(
        &RSA_PKCS1_2048_8192_SHA256,
        format!("{header}.{claims}").as_bytes(),
        &decode(signature)?,
    )
    .ok()?;
    serde_json::from_slice(&decode(claims)?).ok()
}
