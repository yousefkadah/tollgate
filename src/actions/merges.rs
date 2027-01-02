//! What became of delivered changes. Tollgate opens a draft pull or merge request and
//! people merge it on the code host, so a scheduled check asks the host about each one
//! still open. A merge whose head is not the delivered commit carries commits no one
//! approved in Tollgate, and the journal says so.

use laravel::db::Json;
use laravel::model::update;
use laravel::time::ToSpan;
use serde_json::json;

use crate::actions::journal;
use crate::integrations::{Connection, OutcomeState, code_host};
use crate::models::{AgentRun, Project, RunStatus};

/// Requests delivered longer ago than this are no longer asked about.
pub(crate) const DAYS: i64 = 90;

/// What one check found.
#[derive(Debug, Default)]
pub struct Checked {
    /// Delivered requests the host was asked about.
    pub asked: usize,
    pub merged: usize,
    pub closed: usize,
    /// Runs the host could not answer for, with why. They are asked again next time.
    pub failed: Vec<(u64, String)>,
}

/// Asks the code host about every delivered request that is still open.
pub async fn check() -> laravel::Result<Checked> {
    let since = (laravel::now() - DAYS.days()).timestamp();
    let runs = AgentRun::query()
        .filter(
            AgentRun::status.eq(RunStatus::Delivered)
                & AgentRun::outcome.is_null()
                & AgentRun::delivery.is_not_null()
                & AgentRun::created_at.ge(since),
        )
        .order_by(AgentRun::id.asc())
        .get()
        .await?;

    let mut checked = Checked::default();
    for run in runs {
        if !is_open(&run) {
            continue;
        }
        checked.asked += 1;
        match ask(run.clone()).await {
            Ok(Some(OutcomeState::Merged)) => checked.merged += 1,
            Ok(Some(_)) => checked.closed += 1,
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(run = run.id, %error, "could not ask the code host about a delivered request");
                checked.failed.push((run.id, error.to_string()));
            }
        }
    }
    Ok(checked)
}

/// Whether `run` has a request on a code host that nobody merged or closed, as far as Tollgate
/// knows.
pub fn is_open(run: &AgentRun) -> bool {
    let has_request = run.delivery.as_ref().is_some_and(|delivery| delivery.number.is_some());
    run.status == RunStatus::Delivered && run.outcome.is_none() && has_request
}

/// Asks the code host what became of the request of `run`, and notes it once there is an end.
pub async fn ask(mut run: AgentRun) -> laravel::Result<Option<OutcomeState>> {
    let Some(delivery) = run.delivery.as_ref().map(|delivery| delivery.0.clone()) else {
        return Ok(None);
    };
    let project = Project::find_or_fail(run.project_id).await?;
    let connection = Connection::for_project(&project).await?;
    let Some(outcome) = code_host::outcome(&connection, &project, &delivery).await? else {
        return Ok(None);
    };
    let state = outcome.state;
    let (kind, payload) = match state {
        OutcomeState::Merged => {
            let as_delivered = outcome.head.as_deref() == Some(delivery.commit.as_str());
            (
                "delivery.merged",
                json!({ "at": outcome.at, "head": outcome.head, "as_delivered": as_delivered }),
            )
        }
        _ => ("delivery.closed", json!({ "at": outcome.at, "head": outcome.head })),
    };
    // Another look may have come first.
    let open = AgentRun::query().filter(AgentRun::id.eq(run.id) & AgentRun::outcome.is_null());
    if update!(open {
        outcome: Some(Json(outcome.clone())),
    })
    .await?
        > 0
    {
        run.outcome = Some(Json(outcome));
        journal::record(&run, kind, payload).await?;
    }
    Ok(Some(state))
}
