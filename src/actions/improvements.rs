//! Improvements proposed from production signals: reading the signals, starting or
//! dismissing a proposal, and following up whether its signal came back once the change
//! merged.
//!
//! Nothing is read for a project until its rules give a kind of proposal paths, and a
//! proposal only becomes a run when a person who may start runs starts it, after reading
//! exactly what the agent will read. The run then goes through the same gate as any other,
//! on a scope narrowed to the kind's paths.

use laravel::cache;
use laravel::http::client;
use laravel::model::{create, update};
use laravel::time::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tollgate_core::improvement::{self, Signal};

use crate::actions::projects::Signals;
use crate::actions::rules::{self, Rules};
use crate::actions::runs::{self as stages, NewRun};
use crate::actions::{journal, notifications};
use crate::integrations::signals::SOURCES;
use crate::integrations::{Connection, OutcomeState, TicketSource, datadog, pagerduty, sentry};
use crate::models::{
    AgentRun, Improvement, ImprovementKind, ImprovementOutcome, ImprovementState, Project, Provider, RunMode, User,
};

/// The most proposals one check makes for one project from one source. The rest wait for
/// the next.
pub const PER_CHECK: usize = 10;

/// What one check of the signals did.
#[derive(Debug, Default)]
pub struct Collected {
    pub proposed: usize,
    /// One line per project and source where something couldn't be read, naming both. Read
    /// again next time.
    pub failed: Vec<String>,
}

/// Reads the signals of every project whose rules ask for proposals, and proposes an
/// improvement for each one not proposed before. A source that can't be read doesn't
/// stop the others.
pub async fn collect() -> laravel::Result<Collected> {
    let projects = Project::kept()
        .filter(
            Project::sentry_project.is_not_null()
                | Project::pagerduty_service.is_not_null()
                | Project::datadog_monitor_tag.is_not_null(),
        )
        .order_by(Project::id.asc())
        .get()
        .await?;
    let mut collected = Collected::default();
    for project in projects {
        let mut failed = |error: laravel::Error| collected.failed.push(format!("{}: {error}", project.name));
        match look(&project).await {
            Ok(reads) => {
                for read in reads.unwrap_or_default() {
                    collected.proposed += read.proposed;
                    read.problem.map(&mut failed);
                }
            }
            Err(error) => failed(error),
        }
    }
    Ok(collected)
}

/// What one look at one source came to.
#[derive(Debug)]
pub struct Read {
    pub source: Provider,
    pub proposed: usize,
    /// Why something there couldn't be read, if something couldn't.
    pub problem: Option<laravel::Error>,
}

/// Reads each source `project` hears from whose signals the rules ask for, and proposes an
/// improvement for each one not proposed before. `None` when somebody else is looking there:
/// two at once would propose the same.
pub async fn look(project: &Project) -> laravel::Result<Option<Vec<Read>>> {
    cache::lock(&format!("signals:{}", project.id), 5.minutes())?
        .get(async || {
            // Somebody may have changed what it hears from, or removed it, since it was asked for.
            let project = Project::find_or_fail(project.id).await?;
            let hears = |source: &Provider| project.hears_from(*source).is_some();
            if project.removed_at.is_some() || !SOURCES.iter().any(hears) {
                return Ok(Vec::new());
            }
            let rules = rules::combine(&rules::in_force(&project).await?)?;
            let mut reads = Vec::new();
            for source in SOURCES.into_iter().filter(|source| asked(&rules, *source)) {
                if let Some(place) = project.hears_from(source) {
                    reads.push(read(&project, source, place, &rules).await);
                }
            }
            remember(&project, &reads).await;
            Ok(reads)
        })
        .await
}

async fn read(project: &Project, source: Provider, place: &str, rules: &Rules) -> Read {
    let mut read = Read {
        source,
        proposed: 0,
        problem: None,
    };
    let looked = match source {
        Provider::Sentry => from_sentry(project, place, &mut read).await,
        Provider::Pagerduty => from_pagerduty(project, place, rules, &mut read).await,
        _ => from_datadog(project, place, &mut read).await,
    };
    if let Err(error) = looked {
        read.problem.get_or_insert(error);
    }
    read
}

/// When what a project hears from was last read, and where that went well. Most looks happen
/// with nobody there, so a failed one would otherwise look like a quiet week.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Looked {
    pub at: Timestamp,
    pub read: Vec<Provider>,
    /// The sources where something couldn't be read.
    pub unread: Vec<Provider>,
}

/// Keeps how a look went, beside what `project` heard from then.
async fn remember(project: &Project, reads: &[Read]) {
    if reads.is_empty() {
        return;
    }
    let (unread, read): (Vec<&Read>, Vec<&Read>) = reads.iter().partition(|read| read.problem.is_some());
    let sources = |reads: Vec<&Read>| reads.into_iter().map(|read| read.source).collect();
    let looked = Looked {
        at: laravel::now().timestamp(),
        read: sources(read),
        unread: sources(unread),
    };
    // Whoever opens the page sees less without it. What was proposed stands.
    if let Err(error) = cache::put(&looked_key(project), &(Signals::of(project), looked), 30.days()).await {
        tracing::warn!(%error, project = project.id, "could not tell how the look went");
    }
}

/// How the last look went at what `project` hears from now, if there was one.
pub async fn looked(project: &Project) -> Option<Looked> {
    let kept: laravel::Result<Option<(Signals, Looked)>> = cache::get(&looked_key(project)).await;
    let (heard, looked) = kept
        .inspect_err(|error| tracing::warn!(%error, project = project.id, "could not say how the last look went"))
        .ok()??;
    (heard == Signals::of(project)).then_some(looked)
}

fn looked_key(project: &Project) -> String {
    format!("signals:{}:looked", project.id)
}

/// What the signals of `source` lead to.
pub fn leads_to(source: Provider) -> &'static [ImprovementKind] {
    match source {
        Provider::Sentry => &[ImprovementKind::Test],
        Provider::Pagerduty => &[ImprovementKind::Alert, ImprovementKind::Doc],
        Provider::Datadog => &[ImprovementKind::Doc],
        _ => &[],
    }
}

/// Whether `rules` ask for anything that `source`'s signals lead to.
pub fn asked(rules: &Rules, source: Provider) -> bool {
    leads_to(source)
        .iter()
        .any(|kind| !rules.improvement_paths(*kind).is_empty())
}

/// A regression test for each error the Sentry project `slug` resolved.
async fn from_sentry(project: &Project, slug: &str, read: &mut Read) -> laravel::Result<()> {
    let connection = Connection::for_organization(project.organization_id, Provider::Sentry).await?;
    for error in sentry::resolved_errors(&connection, slug).await? {
        if read.proposed == PER_CHECK {
            break;
        }
        if known(project, Provider::Sentry, &error.id).await? {
            continue;
        }
        let signal = match sentry::signal(&connection, &error).await {
            Ok(signal) => Signal::Error(signal),
            // Whoever doesn't answer now won't for the next one either.
            Err(problem) if problem.is::<client::Error>() => return Err(problem),
            Err(problem) => {
                read.problem.get_or_insert(problem);
                continue;
            }
        };
        let found = Found {
            provider: Provider::Sentry,
            id: &error.id,
            url: &error.url,
            title: &error.title,
        };
        propose(project, found, &signal).await?;
        read.proposed += 1;
    }
    Ok(())
}

/// An alert for each incident a person opened on the PagerDuty service, and a runbook for
/// each one an integration opened, where the rules give that kind paths.
async fn from_pagerduty(project: &Project, service: &str, rules: &Rules, read: &mut Read) -> laravel::Result<()> {
    let wanted = |kind| !rules.improvement_paths(kind).is_empty();
    let connection = Connection::for_organization(project.organization_id, Provider::Pagerduty).await?;
    for incident in pagerduty::resolved_incidents(&connection, service).await? {
        if read.proposed == PER_CHECK {
            break;
        }
        let signal = Signal::Incident(incident.incident);
        if !wanted(ImprovementKind::from_core(signal.kind()))
            || known(project, Provider::Pagerduty, &incident.id).await?
        {
            continue;
        }
        let found = Found {
            provider: Provider::Pagerduty,
            id: &incident.id,
            url: &incident.url,
            title: &incident.title,
        };
        propose(project, found, &signal).await?;
        read.proposed += 1;
    }
    Ok(())
}

/// A runbook for each Datadog monitor with `tag` that fired and recovered.
async fn from_datadog(project: &Project, tag: &str, read: &mut Read) -> laravel::Result<()> {
    let connection = Connection::for_organization(project.organization_id, Provider::Datadog).await?;
    for monitor in datadog::recovered_monitors(&connection, tag).await?.found {
        if read.proposed == PER_CHECK {
            break;
        }
        if known(project, Provider::Datadog, &monitor.id).await? {
            continue;
        }
        let found = Found {
            provider: Provider::Datadog,
            id: &monitor.id,
            url: &monitor.url,
            title: &monitor.name,
        };
        propose(project, found, &Signal::Monitor(monitor.monitor.clone())).await?;
        read.proposed += 1;
    }
    Ok(())
}

/// Where a signal was found, as the proposal list shows it.
struct Found<'a> {
    provider: Provider,
    id: &'a str,
    url: &'a str,
    title: &'a str,
}

async fn known(project: &Project, provider: Provider, id: &str) -> laravel::Result<bool> {
    Improvement::query()
        .filter(
            Improvement::project_id.eq(project.id)
                & Improvement::provider.eq(provider)
                & Improvement::external_id.eq(id),
        )
        .exists()
        .await
}

async fn propose(project: &Project, found: Found<'_>, signal: &Signal) -> laravel::Result<()> {
    let draft = improvement::draft(signal);
    let reference = match signal {
        Signal::Error(error) => &error.reference,
        Signal::Incident(incident) => &incident.reference,
        Signal::Monitor(monitor) => &monitor.reference,
    };
    let improvement = create!(Improvement {
        project_id: project.id,
        kind: ImprovementKind::from_core(draft.kind),
        provider: found.provider,
        external_id: cut(found.id, 64),
        place: project.hears_from(found.provider),
        reference: cut(reference, 64),
        url: if found.url.starts_with("https://") {
            cut(found.url, 2048)
        } else {
            String::new()
        },
        title: cut(found.title, 255),
        task: &draft.text,
        hidden: draft.hidden.iter().map(|hidden| hidden.describe()).collect::<Vec<_>>(),
        digest: draft.digest.to_hex(),
        state: ImprovementState::Proposed,
    })
    .await?;
    notifications::proposal_waiting(project, &improvement).await;
    Ok(())
}

/// Starts `improvement` as a build run requested by `user`, once. Callers authorize and
/// check that the person read this proposal's text.
pub async fn start(improvement: &Improvement, user: &User, agent: String) -> laravel::Result<AgentRun> {
    let claimed = update!(Improvement::query().filter(
        Improvement::id.eq(improvement.id) & Improvement::state.eq(ImprovementState::Proposed)
    ) {
        state: ImprovementState::Started,
        decided_by_id: Some(user.id),
        decided_at: Some(laravel::now().timestamp()),
    })
    .await?;
    if claimed != 1 {
        return Err(already_decided());
    }

    let project = Project::find_or_fail(improvement.project_id).await?;
    let source = TicketSource {
        provider: improvement.provider,
        reference: improvement.reference.clone(),
        url: improvement.url.clone(),
        title: title(improvement),
        author: None,
        hidden: improvement.hidden.0.clone(),
        acceptance_criteria: Vec::new(),
        digest: improvement.digest.clone(),
        internal_id: Some(improvement.external_id.clone()),
    };
    let submitted = stages::submit_beside(
        &project,
        user,
        NewRun {
            ticket: improvement.task.clone(),
            mode: RunMode::Build,
            agent,
            base_ref: None,
            ticket_source: Some(source),
            improvement: Some(improvement.kind),
            by_itself: None,
            team: None,
            tests_first: false,
            security: Vec::new(),
        },
        None,
    )
    .await;
    let run = match submitted {
        Ok(run) => run,
        Err(error) => {
            let mut released = Improvement::find_or_fail(improvement.id).await?;
            update!(released {
                state: ImprovementState::Proposed,
                decided_by_id: None,
                decided_at: None,
            })
            .await?;
            return Err(error);
        }
    };
    let mut started = Improvement::find_or_fail(improvement.id).await?;
    update!(started {
        agent_run_id: Some(run.id)
    })
    .await?;
    Ok(run)
}

/// How long after its change merged a proposal is followed up.
pub const FOLLOW_UP_DAYS: i64 = 14;

/// Merges older than this aren't followed up: by then too much else has changed to say
/// what kept a signal away.
const FOLLOW_UP_UNTIL_DAYS: i64 = 90;

/// What one follow-up did.
#[derive(Debug, Default)]
pub struct FollowedUp {
    pub followed_up: usize,
    pub came_back: usize,
    /// One line per proposal whose source couldn't be read, naming it. Asked again next
    /// time.
    pub failed: Vec<String>,
}

/// What a source said about a signal after its change merged.
#[derive(Default)]
struct Since {
    came_back_at: Option<Timestamp>,
    resolve_minutes_before: Option<i64>,
    resolve_minutes_after: Option<i64>,
}

/// Asks the source of every started proposal whose change merged at least
/// [`FOLLOW_UP_DAYS`] ago, once, whether its signal came back after the merge.
pub async fn follow_up() -> laravel::Result<FollowedUp> {
    let due = (laravel::now() - FOLLOW_UP_DAYS.days()).timestamp();
    let oldest = (laravel::now() - FOLLOW_UP_UNTIL_DAYS.days()).timestamp();
    let started = Improvement::query()
        .filter(
            Improvement::state.eq(ImprovementState::Started)
                & Improvement::outcome.is_null()
                & Improvement::agent_run_id.is_not_null(),
        )
        .order_by(Improvement::id.asc())
        .get()
        .await?;

    let mut followed = FollowedUp::default();
    for improvement in started {
        let Some(run) = AgentRun::find(improvement.agent_run_id.unwrap_or_default()).await? else {
            continue;
        };
        let merged = match run.outcome.as_ref().map(|outcome| &outcome.0) {
            Some(outcome) if outcome.state == OutcomeState::Merged => outcome.at,
            _ => continue,
        };
        if merged > due || merged < oldest {
            continue;
        }
        let project = Project::find_or_fail(improvement.project_id).await?;
        let since = match since_merge(&project, &improvement, merged).await {
            Ok(since) => since,
            Err(error) => {
                tracing::warn!(improvement = improvement.id, %error, "could not follow up a proposal");
                followed
                    .failed
                    .push(format!("{}: {}: {error}", project.name, title(&improvement)));
                continue;
            }
        };
        let outcome = if since.came_back_at.is_some() {
            ImprovementOutcome::CameBack
        } else {
            ImprovementOutcome::StayedAway
        };
        let recorded = update!(Improvement::query().filter(
            Improvement::id.eq(improvement.id) & Improvement::outcome.is_null()
        ) {
            outcome: Some(outcome),
            followed_up_at: Some(laravel::now().timestamp()),
            came_back_at: since.came_back_at,
            resolve_minutes_before: since.resolve_minutes_before,
            resolve_minutes_after: since.resolve_minutes_after,
        })
        .await?;
        if recorded != 1 {
            continue;
        }
        followed.followed_up += 1;
        followed.came_back += usize::from(outcome == ImprovementOutcome::CameBack);
        journal::record(
            &run,
            "improvement.followed_up",
            json!({
                "improvement": improvement.id,
                "provider": improvement.provider,
                "reference": improvement.reference,
                "outcome": outcome,
                "merged_at": merged,
                "came_back_at": since.came_back_at,
                "resolve_minutes_before": since.resolve_minutes_before,
                "resolve_minutes_after": since.resolve_minutes_after,
            }),
        )
        .await?;
    }
    Ok(followed)
}

/// Whether `improvement`'s signal came back after `merged`, by its kind: the error seen
/// again, another incident a person reported on the service, or the same incident or
/// monitor firing again. The project may hear from somewhere else by now.
async fn since_merge(project: &Project, improvement: &Improvement, merged: Timestamp) -> laravel::Result<Since> {
    let connection = Connection::for_organization(project.organization_id, improvement.provider).await?;
    let place = |what: &str| {
        let unknown = || laravel::Error::msg(format!("nobody wrote down {what} it came from"));
        improvement.place.as_deref().ok_or_else(unknown)
    };
    let came_back_at = |at: Option<Timestamp>| Since {
        came_back_at: at.filter(|at| *at > merged),
        ..Since::default()
    };
    match improvement.provider {
        Provider::Sentry => {
            let seen = sentry::last_seen(&connection, &improvement.external_id).await?;
            Ok(came_back_at(Some(seen)))
        }
        Provider::Pagerduty => {
            let later = pagerduty::opened_since(&connection, place("which PagerDuty service")?, merged).await?;
            if improvement.kind == ImprovementKind::Alert {
                let reported = later.iter().find(|incident| incident.by_person);
                return Ok(came_back_at(reported.map(|incident| incident.opened)));
            }
            let original = pagerduty::incident(&connection, &improvement.external_id).await?;
            let again = later.iter().find(|incident| original.recurs_as(incident));
            Ok(Since {
                came_back_at: again.map(|incident| incident.opened),
                resolve_minutes_before: original.resolve_minutes(),
                resolve_minutes_after: again.and_then(pagerduty::Opened::resolve_minutes),
            })
        }
        Provider::Datadog => {
            let tag = place("which Datadog tag")?;
            Ok(came_back_at(
                datadog::last_triggered(&connection, tag, &improvement.external_id).await?,
            ))
        }
        provider => Err(laravel::Error::msg(format!(
            "{} signals aren't followed up",
            provider.label()
        ))),
    }
}

/// Dismisses `improvement`, once. Callers authorize.
pub async fn dismiss(improvement: &Improvement, user: &User) -> laravel::Result<()> {
    let dismissed = update!(Improvement::query().filter(
        Improvement::id.eq(improvement.id) & Improvement::state.eq(ImprovementState::Proposed)
    ) {
        state: ImprovementState::Dismissed,
        decided_by_id: Some(user.id),
        decided_at: Some(laravel::now().timestamp()),
    })
    .await?;
    if dismissed != 1 {
        return Err(already_decided());
    }
    Ok(())
}

fn already_decided() -> laravel::Error {
    laravel::abort_with(409, "This proposal was already started or dismissed.")
}

/// What a run started from `improvement` is called, such as `Add an alert for PagerDuty
/// incident #101`.
fn title(improvement: &Improvement) -> String {
    let task = match improvement.kind {
        ImprovementKind::Test => "Add a regression test",
        ImprovementKind::Alert => "Add an alert",
        ImprovementKind::Doc => "Write a runbook",
    };
    let signal = match improvement.provider {
        Provider::Sentry => "issue",
        Provider::Pagerduty => "incident",
        Provider::Datadog => "monitor",
        _ => "signal",
    };
    format!(
        "{task} for {} {signal} {}",
        improvement.provider.label(),
        improvement.reference
    )
}

fn cut(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}
