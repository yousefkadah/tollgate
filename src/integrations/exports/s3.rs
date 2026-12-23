//! Writing to an S3-compatible bucket: AWS Signature Version 4, path-style addressing,
//! and S3 Object Lock where the organization has a retention period.

use aws_lc_rs::hmac;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client;
use laravel::time::{Dates, ToSpan, ZonedDateTime};
use tollgate_core::hash::sha256;

use crate::models::ExportDestination;

/// A request as Signature Version 4 signs it. `path` is already URI-encoded; every
/// header given is signed, so it must include `host` and `x-amz-date`.
pub struct Signed<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub query: &'a str,
    pub headers: Vec<(String, String)>,
    pub payload_sha256: &'a str,
}

pub struct Credentials<'a> {
    pub access_key_id: &'a str,
    pub secret_access_key: &'a str,
    pub region: &'a str,
    pub service: &'a str,
}

/// The `Authorization` header for `request`.
pub fn authorization(request: &Signed, credentials: &Credentials) -> String {
    let mut headers: Vec<(String, String)> = request
        .headers
        .iter()
        .map(|(name, value)| {
            let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
            (name.to_ascii_lowercase(), value)
        })
        .collect();
    headers.sort();
    let amz_date = headers
        .iter()
        .find(|(name, _)| name == "x-amz-date")
        .map(|(_, value)| value.clone())
        .unwrap_or_default();
    let date = amz_date.get(..8).unwrap_or_default();
    let signed_headers = headers
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>()
        .join(";");
    let canonical_headers: String = headers
        .iter()
        .map(|(name, value)| format!("{name}:{value}\n"))
        .collect();
    let canonical_request = format!(
        "{}\n{}\n{}\n{canonical_headers}\n{signed_headers}\n{}",
        request.method, request.path, request.query, request.payload_sha256
    );
    let scope = format!("{date}/{}/{}/aws4_request", credentials.region, credentials.service);
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        sha256(canonical_request.as_bytes()).to_hex()
    );

    let key = format!("AWS4{}", credentials.secret_access_key);
    let key = sign(key.as_bytes(), date.as_bytes());
    let key = sign(&key, credentials.region.as_bytes());
    let key = sign(&key, credentials.service.as_bytes());
    let key = sign(&key, b"aws4_request");
    let signature = hex(&sign(&key, string_to_sign.as_bytes()));
    format!(
        "AWS4-HMAC-SHA256 Credential={}/{scope}, SignedHeaders={signed_headers}, Signature={signature}",
        credentials.access_key_id
    )
}

/// Writes `body` to `key` under the destination's bucket and prefix, locked until
/// `retain_days` from now when the destination locks objects.
pub async fn put(
    destination: &ExportDestination,
    key: &str,
    body: Vec<u8>,
    retain_days: Option<i64>,
) -> Result<(), String> {
    let settings = &destination.settings;
    let (Some(region), Some(bucket), Some(access_key_id), Some(secret)) = (
        settings.region.as_deref(),
        settings.bucket.as_deref(),
        settings.access_key_id.as_deref(),
        destination.credential.as_deref(),
    ) else {
        return Err("The bucket's settings are incomplete.".to_string());
    };
    let endpoint = destination.endpoint.trim_end_matches('/');
    let host = host_of(endpoint).ok_or("The bucket's endpoint is not an https:// address.")?;
    let path = format!(
        "/{}/{}{}",
        encode(bucket),
        settings.prefix.as_deref().map(encode).unwrap_or_default(),
        encode(key)
    );
    let now = laravel::now();
    let digest = sha256(&body);
    let mut headers = vec![
        ("host".to_string(), host),
        ("x-amz-date".to_string(), now.format("%Y%m%dT%H%M%SZ").to_string()),
        ("x-amz-content-sha256".to_string(), digest.to_hex()),
        ("x-amz-checksum-sha256".to_string(), STANDARD.encode(digest.0)),
        ("x-amz-sdk-checksum-algorithm".to_string(), "SHA256".to_string()),
    ];
    if let Some(lock) = settings.object_lock {
        let days = retain_days.ok_or("Object lock is on, but the organization has no retention period.")?;
        headers.push(("x-amz-object-lock-mode".to_string(), lock.mode().to_string()));
        headers.push((
            "x-amz-object-lock-retain-until-date".to_string(),
            retain_until(&now, days),
        ));
    }
    let authorization = authorization(
        &Signed {
            method: "PUT",
            path: &path,
            query: "",
            headers: headers.clone(),
            payload_sha256: &digest.to_hex(),
        },
        &Credentials {
            access_key_id,
            secret_access_key: secret,
            region,
            service: "s3",
        },
    );

    let mut request = client::put(format!("{}{path}", endpoint_base(endpoint)))
        .redact_url()
        .configure_transport(crate::integrations::no_redirects)
        .timeout(30.seconds())
        .header("User-Agent", "Tollgate")
        .header("Authorization", authorization);
    for (name, value) in headers.iter().filter(|(name, _)| name != "host") {
        request = request.header(name.as_str(), value.as_str());
    }
    let response = request
        .body(body, "application/x-ndjson")
        .await
        .map_err(|_| "Tollgate could not reach the bucket.".to_string())?;
    if response.successful() {
        Ok(())
    } else {
        Err(format!("The bucket answered {}.", response.status().as_u16()))
    }
}

/// `days` from `now`, as S3 Object Lock reads it.
fn retain_until(now: &ZonedDateTime, days: i64) -> String {
    (now.clone() + days.days()).format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// The endpoint's scheme and authority, without any path it was given.
fn endpoint_base(endpoint: &str) -> String {
    let rest = endpoint.strip_prefix("https://").unwrap_or(endpoint);
    let authority = rest.split('/').next().unwrap_or(rest);
    format!("https://{authority}")
}

/// The `Host` header an HTTPS client sends for `endpoint`: its authority, without the
/// default port.
fn host_of(endpoint: &str) -> Option<String> {
    let rest = endpoint.strip_prefix("https://")?;
    let authority = rest.split('/').next()?.to_ascii_lowercase();
    Some(authority.strip_suffix(":443").unwrap_or(&authority).to_string())
}

/// Percent-encodes everything but unreserved characters and `/`, as S3 paths are signed.
fn encode(path: &str) -> String {
    path.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn sign(key: &[u8], data: &[u8]) -> Vec<u8> {
    hmac::sign(&hmac::Key::new(hmac::HMAC_SHA256, key), data)
        .as_ref()
        .to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
