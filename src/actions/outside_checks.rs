//! The checks other services run on a delivered change's request: CI, a security scanner, a
//! code quality service. Tollgate finds them by asking the code host, shows them on the
//! run's page, and where the rules name some, its own status on the request passes only once
//! they did. The trust core decides how they stand (`request`).
//!
//! They come after the approval and change nothing about it. A failed one goes back to the
//! agent where the rules follow up on requests (`request_follow_ups`).

use std::collections::BTreeSet;

use laravel::db::Json;
use laravel::model::update;
use laravel::time::ToSpan;
use serde_json::json;
use tollgate_core::request::{self, CheckName, Followed, Reported, RequestRules, Standing, State};

use crate::actions::merges::DAYS;
use crate::actions::{change_sets, journal, rules, runs};
use crate::integrations::code_host::{self, answers};
use crate::integrations::{Connection, DeliveryRecord};
use crate::models::{AgentRun, OutsideCheck, OutsideChecks, Project, RunStatus};

/// For how long after the delivery the host is asked each time. Checks mostly end by then.
const FRESH_HOURS: i64 = 2;
/// How often it is asked afterwards, for one run again or a person marking a draft ready.
const LATER_MINUTES: i64 = 30;
/// The longest description every host takes.
const DESCRIPTION: usize = 140;
const STOPPED: &str = "Approved, but the change it follows stopped before it merged";

/// What one look at the open requests found.
#[derive(Debug, Default)]
pub struct Looked {
    pub asked: usize,
    /// Runs whose checks could not be read, with why. They are asked again next time.
    pub failed: Vec<(u64, String)>,
}

/// Reads the checks of every open request that is due.
pub async fn check() -> laravel::Result<Looked> {
    let since = (laravel::now() - DAYS.days()).timestamp();
    let open = AgentRun::query()
        .filter(
            AgentRun::status.eq(RunStatus::Delivered)
                & AgentRun::outcome.is_null()
                & AgentRun::delivery.is_not_null()
                & AgentRun::created_at.ge(since),
        )
        .order_by(AgentRun::id.asc())
        .get()
        .await?;
    let mut looked = Looked::default();
    for run in open {
        let id = run.id;
        let followed = change_sets::followed(&run).await?;
        if !due(run.outside.as_deref(), followed) {
            continue;
        }
        looked.asked += 1;
        if let Err(error) = Box::pin(look(run, followed)).await {
            tracing::warn!(run = id, %error, "could not read a delivered request's checks");
            looked.failed.push((id, error.to_string()));
        }
    }
    Ok(looked)
}

fn due(seen: Option<&OutsideChecks>, followed: Option<Followed>) -> bool {
    seen.is_none_or(|seen| {
        seen.followed.as_deref() != followed.map(Followed::as_str)
            || seen.since >= (laravel::now() - FRESH_HOURS.hours()).timestamp()
            || seen.read_at <= (laravel::now() - LATER_MINUTES.minutes()).timestamp()
    })
}

async fn look(mut run: AgentRun, followed: Option<Followed>) -> laravel::Result<()> {
    let Some(delivery) = run.delivery.as_ref().map(|delivery| delivery.0.clone()) else {
        return Ok(());
    };
    if delivery.number.is_none() {
        return Ok(());
    }
    let project = Project::find_or_fail(run.project_id).await?;
    let connection = Connection::for_organization(project.organization_id, delivery.provider).await?;
    let rules = rules::for_run(&run).await?.request;
    let found = Box::pin(answers::checks(&connection, &project, &delivery)).await?;

    let reported: Vec<Reported<'_>> = found
        .checks
        .iter()
        .map(|check| Reported {
            name: &check.name,
            state: check.state,
        })
        .collect();
    let complete = found.unread.is_none() && !found.cut_short;
    let standing = request::together(rules.standing(&reported, complete), followed);
    let missing = names(&rules.missing(&reported));
    let checks: Vec<OutsideCheck> = found
        .checks
        .iter()
        .map(|check| OutsideCheck {
            name: check.name.clone(),
            state: match check.state {
                State::Running => "running",
                State::Passed => "passed",
                State::Failed => "failed",
                State::NoResult => "no_result",
            }
            .into(),
            url: check.url.clone(),
            needed: rules.needs(&check.name),
        })
        .collect();

    // The delivery mostly set the status to waiting, so only a change from there is reported.
    let before = run.outside.as_ref().and_then(|seen| seen.standing.clone());
    let mut told = before
        .clone()
        .or_else(|| standing.map(|_| Standing::Waiting.as_str().into()));
    // A change that waited for another and no longer does has nothing left to wait for.
    let standing = standing.or(told.as_ref().map(|_| Standing::Passed));
    if let Some(standing) = standing
        && told.as_deref() != Some(standing.as_str())
    {
        let short: Vec<&str> = checks
            .iter()
            .filter(|check| check.needed && check.state == "failed")
            .map(|check| check.name.as_str())
            .collect();
        let said = match standing {
            Standing::Passed => "Approved, and nothing is left to wait for".to_string(),
            Standing::Waiting => waiting(&rules, &run, followed),
            Standing::Failed if short.is_empty() => STOPPED.to_string(),
            Standing::Failed => format!("Approved, but failed: {}", short.join(", ")),
        };
        report(&connection, &project, &run, &delivery, standing, &said).await?;
        journal::record(
            &run,
            "request.checks",
            json!({
                "standing": standing.as_str(),
                "commit": delivery.commit,
                "checks": checks.iter().filter(|check| check.needed).collect::<Vec<_>>(),
                "missing": missing,
                "followed": followed.map(Followed::as_str),
            }),
        )
        .await?;
        told = Some(standing.as_str().into());
    }
    let now = laravel::now().timestamp();
    let since = run.outside.as_ref().map_or(now, |seen| seen.since);
    update!(run {
        outside: Some(Json(OutsideChecks {
            checks,
            missing,
            standing: told,
            followed: followed.map(|followed| followed.as_str().into()),
            unread: found.unread,
            since,
            read_at: now,
        })),
    })
    .await?;
    Ok(())
}

/// The names of the checks seen on an organization's latest deliveries, for the rules editor
/// to offer.
pub async fn names_seen(organization_id: u64) -> laravel::Result<Vec<String>> {
    let projects = Project::query()
        .filter(Project::organization_id.eq(organization_id))
        .select_column(Project::id);
    let runs = AgentRun::query()
        .filter(AgentRun::project_id.is_in(projects) & AgentRun::outside.is_not_null())
        .order_by(AgentRun::id.desc())
        .limit(20)
        .get()
        .await?;
    let seen = runs.iter().filter_map(|run| run.outside.as_ref());
    // A name no rule may give, such as an unprintable one, isn't offered.
    let names: BTreeSet<String> = seen
        .flat_map(|seen| &seen.checks)
        .filter(|check| CheckName::new(&check.name).is_ok_and(|name| name.is(&check.name)))
        .map(|check| check.name.clone())
        .collect();
    Ok(names.into_iter().take(20).collect())
}

fn names(checks: &[&CheckName]) -> Vec<String> {
    checks.iter().map(|check| check.as_str().to_string()).collect()
}

fn waiting(rules: &RequestRules, run: &AgentRun, followed: Option<Followed>) -> String {
    let named: Vec<&CheckName> = rules.checks().iter().collect();
    let mut needed = names(&named);
    // By its number only: the other project may be one the people here can't see.
    if let Some(follows) = run.follows_run_id.filter(|_| followed == Some(Followed::Open)) {
        needed.insert(0, format!("the change in run #{follows} to merge"));
    }
    format!("Approved. Waiting for {}", needed.join(", "))
}

/// Sets Tollgate's status on a change just delivered: passed, or waiting for the checks its
/// rules name and the change it follows.
pub async fn delivered(
    connection: &Connection,
    project: &Project,
    run: &AgentRun,
    delivery: &DeliveryRecord,
    candidate: &str,
) -> laravel::Result<()> {
    let rules = rules::for_run(run).await?.request;
    let followed = change_sets::followed(run).await?;
    let checks = (!rules.checks().is_empty()).then_some(Standing::Waiting);
    let (standing, said) = match request::together(checks, followed) {
        None | Some(Standing::Passed) => {
            let short: String = candidate.chars().take(8).collect();
            (Standing::Passed, format!("Verified and approved (candidate {short})"))
        }
        Some(Standing::Waiting) => (Standing::Waiting, waiting(&rules, run, followed)),
        Some(Standing::Failed) => (Standing::Failed, STOPPED.to_string()),
    };
    report(connection, project, run, delivery, standing, &said).await
}

async fn report(
    connection: &Connection,
    project: &Project,
    run: &AgentRun,
    delivery: &DeliveryRecord,
    standing: Standing,
    said: &str,
) -> laravel::Result<()> {
    let mut description: String = said.chars().take(DESCRIPTION).collect();
    if description.len() < said.len() {
        description.pop();
        description.push('…');
    }
    code_host::report_status(
        connection,
        project,
        &delivery.commit,
        standing,
        &description,
        &runs::run_url(run.id),
    )
    .await
}
