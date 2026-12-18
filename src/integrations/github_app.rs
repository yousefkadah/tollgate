//! Signing in as a GitHub App. A JWT signed with the App's private key, valid for under
//! ten minutes, buys an installation token that expires within the hour and reaches only
//! the repositories the App is installed on. The private key never leaves this process.

use std::time::{SystemTime, UNIX_EPOCH};

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{RSA_PKCS1_SHA256, RsaKeyPair};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use laravel::http::client;
use laravel::prelude::*;
use serde_json::{Value, json};

use super::expect_success;
use crate::models::Provider;

/// The JWT that identifies the App itself, issued at `now` (seconds since the epoch).
pub fn app_jwt(app_id: &str, private_key_pem: &str, now: u64) -> laravel::Result<String> {
    let key = parse_key(private_key_pem)?;
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
    // Backdated a minute for clock drift; GitHub refuses anything valid for over ten.
    let claims = json!({ "iat": now.saturating_sub(60), "exp": now + 540, "iss": app_id });
    let claims = URL_SAFE_NO_PAD.encode(claims.to_string());
    let message = format!("{header}.{claims}");
    let mut signature = vec![0; key.public_modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        message.as_bytes(),
        &mut signature,
    )
    .map_err(|_| laravel::Error::msg("could not sign the GitHub App token"))?;
    Ok(format!("{message}.{}", URL_SAFE_NO_PAD.encode(signature)))
}

/// A fresh installation token for `installation_id`.
pub async fn installation_token(
    api_url: &str,
    app_id: &str,
    installation_id: &str,
    private_key_pem: &str,
) -> laravel::Result<String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default();
    let jwt = app_jwt(app_id, private_key_pem, now)?;
    let response = client::base_url(api_url)
        .accept_json()
        .timeout(30.seconds())
        .token(&jwt)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .post("/app/installations/{installation}/access_tokens")
        .url_parameters([("installation", installation_id)])
        .await?;
    let body: Value = expect_success(response, Provider::Github, "issue an installation token")?.json()?;
    body["token"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| laravel::Error::msg("GitHub returned no installation token"))
}

/// Accepts the PKCS#1 key GitHub hands out and the PKCS#8 form `openssl` converts it to.
fn parse_key(pem: &str) -> laravel::Result<RsaKeyPair> {
    let rejected = || laravel::Error::msg("the GitHub App private key is not an RSA key in PEM form");
    // Splitting on the dashes rather than on lines also reads a key pasted into a
    // single-line field, which drops the line breaks.
    let body: String = pem
        .split("-----")
        .filter(|part| !part.starts_with("BEGIN") && !part.starts_with("END"))
        .flat_map(|part| part.chars().filter(|c| !c.is_whitespace()))
        .collect();
    let der = STANDARD.decode(body).map_err(|_| rejected())?;
    let key = if pem.contains("BEGIN RSA PRIVATE KEY") {
        RsaKeyPair::from_der(&der)
    } else {
        RsaKeyPair::from_pkcs8(&der)
    };
    key.map_err(|_| rejected())
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::encoding::AsDer;
    use aws_lc_rs::rsa::KeySize;
    use aws_lc_rs::signature::{KeyPair, RSA_PKCS1_2048_8192_SHA256, UnparsedPublicKey};

    use super::*;

    #[test]
    fn the_app_token_is_signed_by_the_key_and_short_lived() {
        let key = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
        let der = AsDer::<aws_lc_rs::encoding::Pkcs8V1Der>::as_der(&key).unwrap();
        let pem = format!(
            "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
            STANDARD.encode(der.as_ref())
        );

        let jwt = app_jwt("12345", &pem, 1_800_000_000).unwrap();
        let parts: Vec<&str> = jwt.split('.').collect();
        assert_eq!(parts.len(), 3);
        let claims: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(
            claims,
            json!({ "iat": 1_799_999_940u64, "exp": 1_800_000_540u64, "iss": "12345" })
        );

        let signature = URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
        let public = UnparsedPublicKey::new(&RSA_PKCS1_2048_8192_SHA256, key.public_key().as_ref());
        public
            .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature)
            .unwrap();

        let pasted_on_one_line = pem.replace('\n', "");
        assert!(app_jwt("12345", &pasted_on_one_line, 1_800_000_000).is_ok());
    }

    #[test]
    fn a_key_that_is_not_rsa_is_refused() {
        assert!(
            app_jwt(
                "1",
                "-----BEGIN PRIVATE KEY-----\nbm90IGEga2V5\n-----END PRIVATE KEY-----",
                0
            )
            .is_err()
        );
        assert!(app_jwt("1", "not pem at all", 0).is_err());
    }
}
