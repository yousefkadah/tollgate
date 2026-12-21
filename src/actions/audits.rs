//! Post-merge audits. Two weeks after a delivered change merges, Tollgate fetches the
//! branch it merged into and the trust core says whether the approved change is still
//! there, was reworked, or was reverted (`tollgate_core::audit`). The metrics page sets
//! that against each change's risk, so a chief engineer can see whether the review rules
//! ask for the right people and change them if not. Audits never change a rule or a
//! score themselves.

use laravel::db::Json;
use laravel::model::update;
use laravel::task;
use laravel::time::ToSpan;
use serde_json::json;
use tollgate_core::audit::Audit;

use crate::actions::{journal, runs};
use crate::integrations::repository::fetch_branch;
use crate::integrations::{Connection, OutcomeState, code_host};
use crate::models::{AgentRun, Project, RunStatus};
use crate::support::artifacts::StoredAudit;

/// How long after its merge a change is audited.
pub const AFTER_DAYS: i64 = 14;

/// Merges older than this are no longer audited: what a branch looks like months later
/// says little about the change.
pub const UNTIL_DAYS: i64 = 90;

/// What one check found.
#[derive(Debug, Default)]
pub struct Audited {
    pub audited: usize,
    pub kept: usize,
    pub reworked: usize,
    pub reverted: usize,
    /// Runs whose branch could not be read, with why. They are tried again next time.
    pub failed: Vec<(u64, String)>,
}

/// Audits every merged change whose merge is at least [`AFTER_DAYS`] old and that has
/// not been audited yet.
pub async fn check() -> laravel::Result<Audited> {
    let now = laravel::now().timestamp();
    let (due, oldest) = (
        (laravel::now() - AFTER_DAYS.days()).timestamp(),
        (laravel::now() - UNTIL_DAYS.days()).timestamp(),
    );
    let runs = AgentRun::query()
        .filter(
            AgentRun::status.eq(RunStatus::Delivered)
                & AgentRun::audit.is_null()
                & AgentRun::outcome.is_not_null()
                & AgentRun::delivery.is_not_null(),
        )
        .order_by(AgentRun::id.asc())
        .get()
        .await?;

    let mut audited = Audited::default();
    for run in runs {
        let Some(outcome) = run.outcome.as_ref().map(|outcome| outcome.0.clone()) else {
            continue;
        };
        if outcome.state != OutcomeState::Merged || outcome.at > due || outcome.at < oldest {
            continue;
        }
        let days = (now.as_second() - outcome.at.as_second()) / 86_400;
        let audit = match audit(&run, days).await {
            Ok(audit) => audit,
            Err(error) => {
                tracing::warn!(run = run.id, %error, "could not audit a merged change");
                audited.failed.push((run.id, error.to_string()));
                continue;
            }
        };
        match audit.fate.as_str() {
            "kept" => audited.kept += 1,
            "reverted" => audited.reverted += 1,
            _ => audited.reworked += 1,
        }
        audited.audited += 1;

        let mut run = run;
        update!(run {
            audit: Some(Json(audit.clone())),
            audited_at: laravel::now(),
        })
        .await?;
        journal::record(
            &run,
            "delivery.audited",
            json!({
                "fate": audit.fate,
                "branch": audit.branch,
                "tip": audit.tip,
                "days_after_merge": audit.days_after_merge,
                "not_kept": audit.not_kept(),
            }),
        )
        .await?;
    }
    Ok(audited)
}

/// Reads the branch `run`'s change merged into and audits the change against its tip.
async fn audit(run: &AgentRun, days_after_merge: i64) -> laravel::Result<StoredAudit> {
    let Some(delivery) = run.delivery.as_ref().map(|delivery| delivery.0.clone()) else {
        return Err(laravel::Error::msg("the run delivered nothing to a code host"));
    };
    let patch = runs::stored_patch(run)?;
    let project = Project::find_or_fail(run.project_id).await?;
    let connection = Connection::for_organization(project.organization_id, delivery.provider).await?;
    let remote = code_host::remote_url(&connection, &project);
    let authorization = connection.git_authorization();
    let protocols = runs::settings().git_protocols.clone();
    let branch = project.default_branch.clone();
    let dir = runs::settings().work_dir().join("audits").join(run.id.to_string());

    task::spawn_blocking(move || -> laravel::Result<StoredAudit> {
        runs::fresh(&dir)?;
        let origin = dir.join("origin.git");
        let audited = fetch_branch(&origin, &remote, &branch, authorization.as_deref(), &protocols).and_then(|tip| {
            let audit = Audit::of(&patch, &origin, &tip)?;
            Ok(StoredAudit::new(&audit, &branch, &tip, days_after_merge))
        });
        runs::remove(&dir)?;
        audited
    })
    .await?
}
