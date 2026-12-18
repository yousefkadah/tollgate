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
const DAYS: i64 = 90;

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
        let Some(delivery) = run.delivery.as_ref().map(|delivery| delivery.0.clone()) else {
            continue;
        };
        if delivery.number.is_none() {
            continue;
        }
        checked.asked += 1;
        let found = async {
            let project = Project::find_or_fail(run.project_id).await?;
            let connection = Connection::for_organization(project.organization_id, delivery.provider).await?;
            code_host::outcome(&connection, &project, &delivery).await
        }
        .await;
        let outcome = match found {
            Ok(Some(outcome)) => outcome,
            Ok(None) => continue,
            Err(error) => {
                tracing::warn!(run = run.id, %error, "could not ask the code host about a delivered request");
                checked.failed.push((run.id, error.to_string()));
                continue;
            }
        };

        let (kind, payload) = match outcome.state {
            OutcomeState::Merged => {
                checked.merged += 1;
                let as_delivered = outcome.head.as_deref() == Some(delivery.commit.as_str());
                (
                    "delivery.merged",
                    json!({ "at": outcome.at, "head": outcome.head, "as_delivered": as_delivered }),
                )
            }
            OutcomeState::Closed => {
                checked.closed += 1;
                ("delivery.closed", json!({ "at": outcome.at, "head": outcome.head }))
            }
        };
        let mut run = run;
        update!(run {
            outcome: Some(Json(outcome)),
        })
        .await?;
        journal::record(&run, kind, payload).await?;
    }
    Ok(checked)
}
