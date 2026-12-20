use std::collections::HashMap;

use laravel::model::update;
use laravel::time::{Dates, Timestamp, ToSpan};
use serde_json::{Value, json};
use tollgate_core::hash::sha256;

use crate::integrations::exports::{self, Batch, Record};
use crate::models::{AgentRun, ExportDestination, Organization, OrganizationEvent, Project, RunEvent};

/// Records of each journal per delivery.
const BATCH: u64 = 200;
/// Deliveries per destination each time exports run, so one long backlog can't hold up
/// the others.
const DELIVERIES: usize = 20;
/// How long an event waits before it leaves, so one written just before another, but
/// stored just after it, is never skipped.
const SETTLE_SECONDS: i64 = 10;
/// How long one export may hold a destination.
const CLAIM_MINUTES: i64 = 5;

/// What one destination's turn delivered.
pub struct Exported {
    pub name: String,
    pub records: usize,
    pub failure: Option<String>,
}

/// Delivers every destination that is due. A destination that fails waits longer each
/// time before it is tried again, up to an hour; runs never wait for any of it.
pub async fn export_due() -> laravel::Result<Vec<Exported>> {
    let now = laravel::now();
    let due = ExportDestination::query()
        .filter(ExportDestination::next_attempt_at.is_null() | ExportDestination::next_attempt_at.le(now.clone()))
        .filter(ExportDestination::claimed_until.is_null() | ExportDestination::claimed_until.lt(now))
        .order_by(ExportDestination::id.asc())
        .get()
        .await?;
    let mut exported = Vec::new();
    for destination in due {
        if claim(destination.id).await? {
            exported.push(export(destination.id).await?);
        }
    }
    Ok(exported)
}

/// Takes a destination for this export, unless another export holds it.
async fn claim(destination_id: u64) -> laravel::Result<bool> {
    let now = laravel::now();
    let free = ExportDestination::query().filter(
        ExportDestination::id.eq(destination_id)
            & (ExportDestination::claimed_until.is_null() | ExportDestination::claimed_until.lt(now.clone())),
    );
    let claimed = update!(free {
        claimed_until: Some(now + CLAIM_MINUTES.minutes()),
    })
    .await?;
    Ok(claimed > 0)
}

/// Delivers a claimed destination's next records, oldest first, then lets it go.
async fn export(destination_id: u64) -> laravel::Result<Exported> {
    let mut destination = ExportDestination::find_or_fail(destination_id).await?;
    let organization = Organization::find_or_fail(destination.organization_id).await?;
    let mut records = 0;
    let mut failure = None;
    for _ in 0..DELIVERIES {
        let pending = next_batch(&destination, &organization).await?;
        if pending.batch.records.is_empty() {
            break;
        }
        match exports::deliver(
            &destination,
            organization.id,
            &pending.batch,
            organization.retention_days,
        )
        .await
        {
            Ok(()) => {
                let count = pending.batch.records.len();
                let exported = destination.exported + i64::try_from(count)?;
                update!(destination {
                    run_event_cursor: pending.run_event_cursor,
                    organization_event_cursor: pending.organization_event_cursor,
                    exported,
                    failures: 0,
                    last_error: None::<String>,
                    last_success_at: Some(laravel::now()),
                })
                .await?;
                records += count;
            }
            Err(reason) => {
                failure = Some(reason);
                break;
            }
        }
    }

    let now = laravel::now();
    match &failure {
        Some(reason) => {
            let failures = destination.failures + 1;
            update!(destination {
                failures,
                last_error: Some(reason.clone()),
                last_attempt_at: Some(now.clone()),
                next_attempt_at: Some(now + backoff_minutes(failures).minutes()),
                claimed_until: None::<Timestamp>,
            })
            .await?;
        }
        None => {
            update!(destination {
                failures: 0,
                last_error: None::<String>,
                last_attempt_at: Some(now),
                next_attempt_at: None::<Timestamp>,
                claimed_until: None::<Timestamp>,
            })
            .await?;
        }
    }
    Ok(Exported {
        name: destination.name,
        records,
        failure,
    })
}

/// One minute after the first failure, doubling each time to an hour.
fn backoff_minutes(failures: i64) -> i64 {
    (1_i64 << (failures.max(1) - 1).min(6)).min(60)
}

/// The next records a destination hasn't had, and where its cursors stand once they
/// are delivered.
struct Pending {
    batch: Batch,
    run_event_cursor: i64,
    organization_event_cursor: i64,
}

async fn next_batch(destination: &ExportDestination, organization: &Organization) -> laravel::Result<Pending> {
    let settled = (laravel::now() - SETTLE_SECONDS.seconds()).timestamp();
    let is_settled = |at: Option<Timestamp>| at.is_none_or(|at| at <= settled);
    let mut records = Vec::new();

    let run_events: Vec<RunEvent> = run_events(organization.id, destination.run_event_cursor)
        .limit(BATCH)
        .get()
        .await?
        .into_iter()
        .take_while(|event| is_settled(event.created_at))
        .collect();
    let mut run_event_cursor = destination.run_event_cursor;
    let mut runs: HashMap<u64, (AgentRun, String)> = HashMap::new();
    for event in run_events {
        if !runs.contains_key(&event.agent_run_id) {
            let run = AgentRun::find_or_fail(event.agent_run_id).await?;
            let project = Project::find_or_fail(run.project_id).await?;
            runs.insert(run.id, (run, project.name));
        }
        let (run, project) = &runs[&event.agent_run_id];
        let subject = json!({ "id": run.id, "project": project });
        records.push(journal_record(
            "journal_event",
            organization,
            Some(&subject),
            event.seq,
            &event.kind,
            &event.payload,
            &event.prev_hash,
            &event.hash,
            event.created_at,
        ));
        if event.kind == "evidence.issued"
            && let Some(record) = evidence_record(organization, run, &subject, &event)
        {
            records.push(record);
        }
        run_event_cursor = i64::try_from(event.id)?;
    }

    let organization_events: Vec<OrganizationEvent> =
        organization_events(organization.id, destination.organization_event_cursor)
            .limit(BATCH)
            .get()
            .await?
            .into_iter()
            .take_while(|event| is_settled(event.created_at))
            .collect();
    let mut organization_event_cursor = destination.organization_event_cursor;
    for event in organization_events {
        records.push(journal_record(
            "organization_event",
            organization,
            None,
            event.seq,
            &event.kind,
            &event.payload,
            &event.prev_hash,
            &event.hash,
            event.created_at,
        ));
        organization_event_cursor = i64::try_from(event.id)?;
    }

    let keys: Vec<&str> = records.iter().map(|record| record.key.as_str()).collect();
    let id = sha256(keys.join("\n").as_bytes()).to_hex();
    let day = records.iter().find_map(|record| record.at).map_or_else(
        || laravel::now().format("%Y/%m/%d").to_string(),
        |at| at.format("%Y/%m/%d").to_string(),
    );
    Ok(Pending {
        batch: Batch { records, id, day },
        run_event_cursor,
        organization_event_cursor,
    })
}

/// The organization's run events after `cursor`, in the order they were written.
fn run_events(organization_id: u64, cursor: i64) -> laravel::db::Builder<RunEvent> {
    let runs = AgentRun::query()
        .join("projects", Project::id.eq(AgentRun::project_id))
        .filter(Project::organization_id.eq(organization_id))
        .select_column(AgentRun::id);
    RunEvent::query()
        .filter(RunEvent::agent_run_id.is_in(runs))
        .filter(RunEvent::id.gt(u64::try_from(cursor).unwrap_or(0)))
        .order_by(RunEvent::id.asc())
}

/// The organization's own events after `cursor`, in order.
fn organization_events(organization_id: u64, cursor: i64) -> laravel::db::Builder<OrganizationEvent> {
    OrganizationEvent::query()
        .filter(OrganizationEvent::organization_id.eq(organization_id))
        .filter(OrganizationEvent::id.gt(u64::try_from(cursor).unwrap_or(0)))
        .order_by(OrganizationEvent::id.asc())
}

/// A journal event exactly as stored, so a receiver can recompute every hash: the
/// payload goes as the same text the hash covers.
#[allow(clippy::too_many_arguments)]
fn journal_record(
    kind: &'static str,
    organization: &Organization,
    run: Option<&Value>,
    seq: i64,
    event: &str,
    payload: &str,
    prev_hash: &str,
    hash: &str,
    at: Option<Timestamp>,
) -> Record {
    let mut body = json!({
        "key": hash,
        "type": kind,
        "organization": { "id": organization.id, "name": organization.name },
        "seq": seq,
        "kind": event,
        "payload": payload,
        "prev_hash": prev_hash,
        "hash": hash,
        "at": at.map(rfc3339),
    });
    if let Some(run) = run {
        body["run"] = run.clone();
    }
    Record {
        key: hash.to_string(),
        kind,
        at,
        body,
    }
}

/// The signed statement an `evidence.issued` event names, when the run still holds it.
fn evidence_record(organization: &Organization, run: &AgentRun, subject: &Value, event: &RunEvent) -> Option<Record> {
    let envelope = &run.evidence.as_ref()?.0;
    let digest = envelope.digest();
    let issued: Value = serde_json::from_str(&event.payload).ok()?;
    if issued["statement"] != json!(digest) {
        return None;
    }
    Some(Record {
        key: digest.clone(),
        kind: "evidence",
        at: event.created_at,
        body: json!({
            "key": digest,
            "type": "evidence",
            "organization": { "id": organization.id, "name": organization.name },
            "run": subject,
            "envelope": envelope,
            "at": event.created_at.map(rfc3339),
        }),
    })
}

fn rfc3339(at: Timestamp) -> String {
    at.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// How far behind a destination is: the records it hasn't had, and when the oldest of
/// them was written.
pub async fn backlog(destination: &ExportDestination) -> laravel::Result<(u64, Option<Timestamp>)> {
    let runs = run_events(destination.organization_id, destination.run_event_cursor);
    let own = organization_events(destination.organization_id, destination.organization_event_cursor);
    let pending = runs.clone().count().await? + own.clone().count().await?;
    let oldest = [
        runs.first().await?.and_then(|event| event.created_at),
        own.first().await?.and_then(|event| event.created_at),
    ]
    .into_iter()
    .flatten()
    .min();
    Ok((pending, oldest))
}
