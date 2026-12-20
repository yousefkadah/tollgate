//! Delivering an organization's exported record: to a SIEM's HTTPS collector, signed
//! like a webhook, or to an S3-compatible bucket.

pub mod s3;

use laravel::http::client::{self, Response};
use laravel::time::{Timestamp, ToSpan};
use serde_json::{Value, json};

use crate::models::{ExportDestination, ExportKind};
use crate::notifications::signature;

/// One record, as every destination receives it.
pub struct Record {
    /// What a receiver drops repeats by: a journal event's hash, or an evidence
    /// statement's digest.
    pub key: String,
    /// `journal_event`, `evidence` or `organization_event`.
    pub kind: &'static str,
    pub at: Option<Timestamp>,
    pub body: Value,
}

/// Records delivered together, in order.
pub struct Batch {
    pub records: Vec<Record>,
    /// Names exactly these records, so a retry of the batch carries the same ID and
    /// writes the same object.
    pub id: String,
    /// The first record's day, `YYYY/MM/DD`, which a bucket files the batch under.
    pub day: String,
}

/// Sends `batch` to `destination`. The error says only what went wrong, never what the
/// destination answered.
pub async fn deliver(
    destination: &ExportDestination,
    organization_id: u64,
    batch: &Batch,
    retain_days: Option<i64>,
) -> Result<(), String> {
    let credential = destination
        .credential
        .as_ref()
        .map_or("", |credential| credential.as_str());
    match destination.kind {
        ExportKind::Splunk => {
            let body: String = batch
                .records
                .iter()
                .map(|record| {
                    let mut event = json!({
                        "host": "tollgate",
                        "source": "tollgate",
                        "sourcetype": format!("tollgate:{}", record.kind),
                        "event": record.body,
                    });
                    if let Some(at) = record.at {
                        event["time"] = json!(at.as_second());
                    }
                    format!("{event}\n")
                })
                .collect();
            let authorization = format!("Splunk {credential}");
            post(
                destination,
                &destination.endpoint,
                body.into_bytes(),
                "application/json",
                batch,
                Some(("Authorization", &authorization)),
            )
            .await
            .map(|_| ())
        }
        ExportKind::Datadog => {
            let entries: Vec<Value> = batch
                .records
                .iter()
                .map(|record| {
                    json!({
                        "ddsource": "tollgate",
                        "service": "tollgate",
                        "hostname": "tollgate",
                        "ddtags": format!("tollgate_record:{},tollgate_organization:{organization_id}", record.kind),
                        "message": record.body.to_string(),
                    })
                })
                .collect();
            let body =
                serde_json::to_vec(&entries).map_err(|_| "Tollgate could not encode the records.".to_string())?;
            post(
                destination,
                &destination.endpoint,
                body,
                "application/json",
                batch,
                Some(("DD-API-KEY", credential)),
            )
            .await
            .map(|_| ())
        }
        ExportKind::Elastic => {
            let index = destination.settings.index.as_deref().unwrap_or("tollgate");
            let body: String = batch
                .records
                .iter()
                .map(|record| {
                    format!(
                        "{}\n{}\n",
                        json!({ "create": { "_index": index, "_id": record.key } }),
                        record.body
                    )
                })
                .collect();
            let url = format!("{}/_bulk", destination.endpoint.trim_end_matches('/'));
            let authorization = format!("ApiKey {credential}");
            let response = post(
                destination,
                &url,
                body.into_bytes(),
                "application/x-ndjson",
                batch,
                Some(("Authorization", &authorization)),
            )
            .await?;
            bulk_result(&response)
        }
        ExportKind::Webhook => {
            let records: Vec<&Value> = batch.records.iter().map(|record| &record.body).collect();
            let body = serde_json::to_vec(&json!({ "delivery": batch.id, "records": records }))
                .map_err(|_| "Tollgate could not encode the records.".to_string())?;
            post(
                destination,
                &destination.endpoint,
                body,
                "application/json",
                batch,
                None,
            )
            .await
            .map(|_| ())
        }
        ExportKind::S3 => {
            let body: String = batch
                .records
                .iter()
                .map(|record| format!("{}\n", record.body))
                .collect();
            let key = format!("{organization_id}/{}/{}.ndjson", batch.day, batch.id);
            s3::put(destination, &key, body.into_bytes(), retain_days).await
        }
    }
}

/// Posts a signed delivery: `Tollgate-Signature` is the same HMAC as a webhook's, over
/// the exact body.
async fn post(
    destination: &ExportDestination,
    url: &str,
    body: Vec<u8>,
    content_type: &str,
    batch: &Batch,
    authorization: Option<(&str, &str)>,
) -> Result<Response, String> {
    let secret = destination
        .secret
        .as_deref()
        .ok_or("The destination has no signing secret.")?;
    let timestamp = laravel::now().timestamp().as_second();
    let mut request = client::post(url)
        .redact_url()
        .configure_transport(no_redirects)
        .timeout(30.seconds())
        .header("User-Agent", "Tollgate")
        .header("Tollgate-Delivery", batch.id.as_str())
        .header("Tollgate-Signature", signature(secret, timestamp, &body));
    if let Some((name, value)) = authorization {
        request = request.header(name, value);
    }
    let response = request
        .body(body, content_type)
        .await
        .map_err(|_| "Tollgate could not reach the collector.".to_string())?;
    if response.successful() {
        Ok(response)
    } else {
        Err(format!("The collector answered {}.", response.status().as_u16()))
    }
}

/// A destination's answer is final: following a redirect would let whoever answers for
/// it send the record, and its credentials, somewhere a chief engineer never named.
pub(crate) fn no_redirects(transport: client::reqwest::ClientBuilder) -> client::reqwest::ClientBuilder {
    transport.redirect(client::reqwest::redirect::Policy::none())
}

/// Elasticsearch answers a bulk request with each item's own status. A record already
/// there (409) was a repeat, which is what keying by hash is for.
fn bulk_result(response: &Response) -> Result<(), String> {
    let answer: Value = response
        .json()
        .map_err(|_| "Elasticsearch's answer was not JSON.".to_string())?;
    if answer["errors"] != json!(true) {
        return Ok(());
    }
    let refused = answer["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["create"]["status"].as_u64())
        .find(|status| !matches!(status, 200 | 201 | 409));
    match refused {
        Some(status) => Err(format!("Elasticsearch refused a record with {status}.")),
        None => Ok(()),
    }
}
