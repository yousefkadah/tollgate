use laravel::db;
use laravel::model::create;
use tollgate_core::journal::{self, Event, Journal};

use crate::models::{AgentRun, OrganizationEvent, RunEvent};
use crate::support::artifacts::digest;

/// Appends an event to a run's journal after checking every event before it, so a
/// broken chain stops the run instead of being extended. When something else appends at
/// the same moment, as when a person stops a run at work, this one goes after it.
pub async fn record(run: &AgentRun, kind: &str, payload: serde_json::Value) -> laravel::Result<RunEvent> {
    for _ in 0..3 {
        match append(run, kind, &payload).await {
            Err(error) if db::is_unique_violation(&error) => {}
            recorded => return recorded,
        }
    }
    append(run, kind, &payload).await
}

async fn append(run: &AgentRun, kind: &str, payload: &serde_json::Value) -> laravel::Result<RunEvent> {
    let mut journal = Journal::resume(events(run.id).await?)?;
    let payload = payload.to_string();
    let event = journal.append(kind, &payload).clone();

    create!(RunEvent {
        agent_run_id: run.id,
        seq: i64::try_from(event.seq)?,
        kind: event.kind,
        payload: event.payload,
        prev_hash: event.prev.to_hex(),
        hash: event.hash.to_hex(),
        created_at: laravel::now(),
    })
    .await
}

/// Checks a run's whole journal and returns the hash of its last event.
pub async fn verify(run_id: u64) -> laravel::Result<String> {
    Ok(journal::verify(&events(run_id).await?)?.to_hex())
}

async fn events(run_id: u64) -> laravel::Result<Vec<Event>> {
    let rows = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run_id))
        .order_by(RunEvent::seq.asc())
        .get()
        .await?;

    rows.into_iter()
        .map(|row| {
            Ok(Event {
                seq: u64::try_from(row.seq)?,
                kind: row.kind,
                payload: row.payload,
                prev: digest(&row.prev_hash, "event hash")?,
                hash: digest(&row.hash, "event hash")?,
            })
        })
        .collect()
}

/// Appends an event to an organization's own journal, checked the same way: who joined, left
/// and got another role, rule versions proposed and put in force, and what else someone
/// changed that holds for more than one run. Two at the same moment go one after the other.
pub async fn record_organization(
    organization_id: u64,
    kind: &str,
    payload: serde_json::Value,
) -> laravel::Result<OrganizationEvent> {
    for _ in 0..3 {
        // On its own savepoint, so the one that came second leaves whatever it is part of
        // able to go on.
        match db::transaction(async |_tx| append_organization(organization_id, kind, &payload).await).await {
            Err(error) if db::is_unique_violation(&error) => {}
            recorded => return recorded,
        }
    }
    append_organization(organization_id, kind, &payload).await
}

async fn append_organization(
    organization_id: u64,
    kind: &str,
    payload: &serde_json::Value,
) -> laravel::Result<OrganizationEvent> {
    let mut journal = Journal::resume(organization_events(organization_id).await?)?;
    let payload = payload.to_string();
    let event = journal.append(kind, &payload).clone();

    create!(OrganizationEvent {
        organization_id: organization_id,
        seq: i64::try_from(event.seq)?,
        kind: event.kind,
        payload: event.payload,
        prev_hash: event.prev.to_hex(),
        hash: event.hash.to_hex(),
        created_at: laravel::now(),
    })
    .await
}

/// Checks an organization's whole journal and returns the hash of its last event.
pub async fn verify_organization(organization_id: u64) -> laravel::Result<String> {
    Ok(journal::verify(&organization_events(organization_id).await?)?.to_hex())
}

async fn organization_events(organization_id: u64) -> laravel::Result<Vec<Event>> {
    let rows = OrganizationEvent::query()
        .filter(OrganizationEvent::organization_id.eq(organization_id))
        .order_by(OrganizationEvent::seq.asc())
        .get()
        .await?;

    rows.into_iter()
        .map(|row| {
            Ok(Event {
                seq: u64::try_from(row.seq)?,
                kind: row.kind,
                payload: row.payload,
                prev: digest(&row.prev_hash, "event hash")?,
                hash: digest(&row.hash, "event hash")?,
            })
        })
        .collect()
}
