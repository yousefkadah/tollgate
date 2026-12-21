//! Sign in with ChatGPT, as OpenAI documents it for open-source tools
//! (<https://developers.openai.com/siwc/token-sharing-open-source>, December 2026).
//!
//! Tollgate is a public client: it has no secret, so every attempt is bound to a PKCE
//! verifier that never leaves the server. The first sign-in registers Tollgate for that
//! person and returns the client ID to use from then on. An ID token's signature is
//! checked here; whether what it says is acceptable is the trust core's decision
//! (`tollgate_core::plan::accept`).
//!
//! Nothing here implements `Debug` over a token, and no error quotes a response body.

use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::http::client;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tollgate_core::hash::sha256;
use tollgate_core::plan::{self, ISSUER, Identity, USE_SCOPE};

/// The client ID that asks OpenAI to register Tollgate for a new person.
const NEW_REGISTRATION: &str = "dynamic_agent_client";

/// What the tokens are for: OpenAI's public API.
const RESOURCE: &str = "https://api.openai.com/v1";

/// The path OpenAI sends people back to. Only the port may differ between sign-ins.
pub const CALLBACK_PATH: &str = "/auth/callback";

/// OpenAI's word for a code or a refresh token it doesn't take.
pub const INVALID_GRANT: &str = "invalid_grant";

/// What a completed sign-in or a renewal returns.
pub struct Tokens {
    pub access: String,
    pub refresh: String,
    pub id: Option<String>,
    pub expires_in: i64,
    /// The scopes granted, separated by spaces.
    pub scope: Option<String>,
}

/// How asking for new tokens went.
pub enum Renewal {
    Renewed(Tokens),
    /// The refresh token no longer works, so the person must sign in again.
    SignInAgain,
    /// OpenAI couldn't be reached, or failed. The tokens kept still stand.
    Unavailable,
}

/// Where a person signs in. `client_id` is `None` the first time, which registers
/// Tollgate for them.
pub fn authorize_url(
    client_id: Option<&str>,
    host_id: &str,
    redirect_uri: &str,
    state: &str,
    nonce: &str,
    verifier: &str,
) -> String {
    let challenge = URL_SAFE_NO_PAD.encode(sha256(verifier.as_bytes()).0);
    let scope = format!("openid profile email offline_access resource.invoke {USE_SCOPE}");
    let mut query = vec![
        ("client_id", client_id.unwrap_or(NEW_REGISTRATION)),
        ("ext_agent_host_id", host_id),
        ("response_type", "code"),
        ("redirect_uri", redirect_uri),
        ("scope", &scope),
        ("resource", RESOURCE),
        ("state", state),
        ("nonce", nonce),
        ("code_challenge_method", "S256"),
        ("code_challenge", &challenge),
    ];
    // Only a registration names the app.
    if client_id.is_none() {
        query.push(("agent_name_hint", "Tollgate"));
    }
    let query: Vec<String> = query
        .iter()
        .map(|(name, value)| format!("{name}={}", encode(value)))
        .collect();
    format!("{ISSUER}/api/accounts/authorize?{}", query.join("&"))
}

/// Exchanges a sign-in's one-time code for tokens, or says in a word why OpenAI didn't
/// give any.
pub async fn exchange(
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> laravel::Result<Result<Tokens, String>> {
    let response = openai()
        .post("/api/accounts/oauth/token")
        .form([
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("code_verifier", verifier),
            ("redirect_uri", redirect_uri),
            ("resource", RESOURCE),
        ])
        .await?;
    let body: Value = response.json().unwrap_or_default();
    if !response.successful() {
        // The rest of the answer is OpenAI's text, and is never shown or logged.
        let code = error_code(&body).filter(|code| is_code(code)).map(String::from);
        return Ok(Err(
            code.unwrap_or_else(|| format!("error {}", response.status().as_u16()))
        ));
    }
    Ok(tokens(&body).ok_or_else(|| {
        let missing = ["access_token", "refresh_token"]
            .into_iter()
            .find(|name| body[*name].as_str().unwrap_or_default().is_empty());
        format!("no {}", missing.unwrap_or("tokens"))
    }))
}

/// Whether `text` is shaped like an error code, rather than a sentence or worse.
pub fn is_code(text: &str) -> bool {
    (1..=64).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// Trades a refresh token for new tokens. The old refresh token stops working.
pub async fn renew(client_id: &str, refresh_token: &str) -> Renewal {
    let sent = openai()
        .post("/api/accounts/oauth/token")
        .form([
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("refresh_token", refresh_token),
            ("resource", RESOURCE),
        ])
        .await;
    let Ok(response) = sent else {
        return Renewal::Unavailable;
    };
    let body: Value = response.json().unwrap_or_default();
    if response.successful() {
        return tokens(&body).map_or(Renewal::Unavailable, Renewal::Renewed);
    }
    let code = error_code(&body).unwrap_or_default();
    let ended = [
        INVALID_GRANT,
        "invalid_refresh_token",
        "token_expired",
        "refresh_token_expired",
        "refresh_token_invalidated",
        "refresh_token_reused",
    ];
    if ended.contains(&code) {
        Renewal::SignInAgain
    } else {
        Renewal::Unavailable
    }
}

/// Ends a sign-in at OpenAI. Returns whether OpenAI confirmed it.
pub async fn revoke(client_id: &str, refresh_token: &str) -> bool {
    let sent = openai()
        .post("/api/accounts/oauth/revoke")
        .form([
            ("token", refresh_token),
            ("token_type_hint", "refresh_token"),
            ("client_id", client_id),
        ])
        .await;
    sent.is_ok_and(|response| response.successful())
}

/// What an ID token says and the email address in it, if one of OpenAI's published keys
/// signed it.
pub async fn identity(id_token: &str) -> laravel::Result<Option<(Identity, Option<String>)>> {
    let keys = openai().get("/.well-known/jwks.json").await?;
    if !keys.successful() {
        return Err(laravel::Error::msg("OpenAI's signing keys could not be read"));
    }
    Ok(signed_claims(id_token, &keys.json()?).map(|claims| read_claims(&claims)))
}

/// A model a person's plan offers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Model {
    /// The name calls use, such as `gpt-6.2-sol`.
    pub slug: String,
    pub name: String,
}

/// The models a plan offers, in OpenAI's order. Empty if OpenAI doesn't say.
pub async fn models(access_token: &str) -> Vec<Model> {
    let sent = client::base_url(plan::UPSTREAM)
        .accept_json()
        .timeout(10.seconds())
        .token(access_token)
        .get("/v1/models")
        .await;
    let Ok(body) = sent.and_then(|response| response.json::<Value>()) else {
        return Vec::new();
    };
    let listed = body["models"].as_array().map(Vec::as_slice).unwrap_or_default();
    listed
        .iter()
        .filter(|model| model["visibility"] == "list")
        .filter_map(|model| {
            let slug = model["slug"].as_str()?.to_string();
            let name = model["display_name"].as_str().unwrap_or(&slug).to_string();
            Some(Model { slug, name })
        })
        .collect()
}

/// A person-readable reason why OpenAI refused a call on a plan, from its error code. In
/// Tollgate's words: the response's own text is never shown.
pub fn refusal(status: StatusCode, body: &[u8]) -> Option<&'static str> {
    let body: Value = serde_json::from_slice(body).unwrap_or_default();
    match (status.as_u16(), error_code(&body)) {
        (_, Some("subscription_sharing_usage_limit_exceeded")) => {
            Some("The plan reached one of OpenAI's own limits. ChatGPT's settings show which, under Usage.")
        }
        (_, Some("subscription_sharing_user_not_eligible")) => {
            Some("OpenAI does not let this ChatGPT account or workspace use its plan in other apps.")
        }
        (401, _) => Some("OpenAI did not accept the sign-in."),
        (403, _) => Some("OpenAI did not allow the call for this account."),
        _ => None,
    }
}

fn openai() -> client::PendingRequest {
    client::base_url(ISSUER).accept_json().timeout(30.seconds())
}

fn tokens(body: &Value) -> Option<Tokens> {
    let text = |name: &str| body[name].as_str().filter(|value| !value.is_empty()).map(String::from);
    Some(Tokens {
        access: text("access_token")?,
        refresh: text("refresh_token")?,
        id: text("id_token"),
        expires_in: body["expires_in"].as_i64().unwrap_or(0),
        scope: text("scope"),
    })
}

/// OpenAI's error code, from either shape it uses: OAuth's `{"error": "code"}` or its
/// API's `{"error": {"code": "code"}}`.
fn error_code(body: &Value) -> Option<&str> {
    body["error"].as_str().or_else(|| body["error"]["code"].as_str())
}

/// A token's claims, if the key it names among `keys` signed it with RS256. Any other
/// algorithm is refused, whatever the token's header asks for.
fn signed_claims(token: &str, keys: &Value) -> Option<Value> {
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

fn read_claims(claims: &Value) -> (Identity, Option<String>) {
    let text = |name: &str| claims[name].as_str().map(String::from);
    let audience = match &claims["aud"] {
        Value::Array(apps) => apps.iter().filter_map(Value::as_str).map(String::from).collect(),
        Value::String(app) => vec![app.clone()],
        _ => Vec::new(),
    };
    let identity = Identity {
        issuer: text("iss").unwrap_or_default(),
        audience,
        subject: text("sub").unwrap_or_default(),
        nonce: text("nonce"),
        expires_at: claims["exp"].as_u64().unwrap_or(0),
    };
    (identity, text("email"))
}

/// Percent-encodes a query value.
fn encode(value: &str) -> String {
    value.bytes().fold(String::with_capacity(value.len()), |mut out, byte| {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
        out
    })
}

/// A query string's values by name, decoded. The first of a repeated name wins.
pub fn query(address: &str) -> std::collections::HashMap<String, String> {
    let query = address
        .split_once('?')
        .map_or("", |(_, query)| query.split('#').next().unwrap_or_default());
    let mut values = std::collections::HashMap::new();
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        values.entry(decode(name)).or_insert_with(|| decode(value));
    }
    values
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (b'+', _) => {
                out.push(b' ');
                at += 1;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_values_survive_the_round_trip() {
        let value = "a b&c=d/é+%";
        let address = format!("http://127.0.0.1:1455/auth/callback?code={}&state=s#top", encode(value));
        let read = query(&address);
        assert_eq!(read["code"], value);
        assert_eq!(read["state"], "s");
        assert_eq!(query("no query here").get("code"), None);
        assert_eq!(query("?code=%zz%4")["code"], "%zz%4");
    }

    #[test]
    fn the_address_asks_for_the_plan_and_keeps_the_verifier_back() {
        let address = authorize_url(
            None,
            "urn:uuid:1",
            "http://127.0.0.1:8000/auth/callback",
            "st",
            "no",
            "secret",
        );
        assert!(address.starts_with("https://auth.openai.com/api/accounts/authorize?"));
        let asked = query(&address);
        assert_eq!(asked["client_id"], NEW_REGISTRATION);
        assert_eq!(asked["agent_name_hint"], "Tollgate");
        assert!(asked["scope"].split(' ').any(|scope| scope == USE_SCOPE));
        assert!(!address.contains("secret"));

        let again = query(&authorize_url(
            Some("oaiapp_1"),
            "urn:uuid:1",
            "http://127.0.0.1:1/auth/callback",
            "s",
            "n",
            "v",
        ));
        assert_eq!(again["client_id"], "oaiapp_1");
        assert!(!again.contains_key("agent_name_hint"));
    }
}
