//! Starting tickets people marked with a label, with nobody pressing start.
//!
//! Nothing is read for a project until its rules let marked tickets start and someone who
//! may start runs switched it on, in their own name: they asked for every run it starts.
//! Which tickets start is the trust core's decision. Each starts at most once by itself,
//! and its run goes through the same gate and the same approval as any other. Where the
//! person chose Claude Code on their own computer, the run is prepared and waits for them.

use laravel::auth::Authorizable;
use laravel::cache;
use laravel::db::col;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;
use tollgate_core::automatic::Held;

use crate::actions::runs::{self as stages, NewRun};
use crate::actions::{journal, rules};
use crate::integrations::Connection;
use crate::integrations::marked::{self, LISTED, MarkedIssue};
use crate::models::{
    AgentRun, ByItself, MarkedTicket, MarkedTicketState, Project, ProjectPolicy, Provider, RunMode, RunStatus,
    TicketWatch, User,
};

/// How often a project's tickets are read, in seconds. Every server and worker asks, and
/// the first one reads.
const EVERY: i64 = 50;

/// The runs that haven't ended.
const UNDER_WAY: [RunStatus; 5] = [
    RunStatus::Queued,
    RunStatus::Running,
    RunStatus::AwaitingPlan,
    RunStatus::AwaitingApproval,
    RunStatus::Approved,
];

/// What one round over every watched project did.
#[derive(Debug, Default)]
pub struct Checked {
    pub started: usize,
    /// One line per project whose tickets couldn't be read, naming it. Read again next time.
    pub failed: Vec<String>,
}

/// What a person chose when they switched it on for a project.
pub struct Choice {
    pub provider: Provider,
    pub place: String,
    pub agent: String,
}

/// Has the project's marked tickets start from now on, in `user`'s name. Callers authorize.
pub async fn switch_on(project: &Project, user: &User, choice: Choice) -> laravel::Result<TicketWatch> {
    let watch = TicketWatch::update_or_create(
        TicketWatch::project_id.eq(project.id),
        create!(TicketWatch {
            project_id: project.id,
            started_by_id: user.id,
            provider: choice.provider,
            place: &choice.place,
            agent: &choice.agent,
            checked_at: None,
            problem: None,
        }),
    )
    .await?;
    journal::record_organization(
        project.organization_id,
        "marked_tickets.on",
        json!({
            "project": project.id,
            "provider": watch.provider,
            "place": watch.place,
            "agent": watch.agent,
            "by": { "id": user.id, "name": user.name },
        }),
    )
    .await?;
    Ok(watch)
}

/// Stops the project's marked tickets from starting. Runs that started go on. Callers
/// authorize. `by` is nobody where Tollgate does it itself, after it was put back from a
/// backup: what started since then is still marked, and would start again.
pub async fn switch_off(watch: TicketWatch, by: Option<&User>) -> laravel::Result<()> {
    let project = Project::find_or_fail(watch.project_id).await?;
    MarkedTicket::query()
        .filter(MarkedTicket::project_id.eq(project.id) & MarkedTicket::state.ne(MarkedTicketState::Started))
        .delete()
        .await?;
    watch.delete().await?;
    journal::record_organization(
        project.organization_id,
        "marked_tickets.off",
        json!({
            "project": project.id,
            "by": by.map(|user| json!({ "id": user.id, "name": user.name })),
        }),
    )
    .await?;
    Ok(())
}

/// Reads the tickets of every project that has them watched and wasn't read just now. One
/// that can't be read doesn't stop the others.
pub async fn check_all() -> laravel::Result<Checked> {
    let due = (laravel::now() - EVERY.seconds()).timestamp();
    let watches = TicketWatch::query()
        .filter(TicketWatch::checked_at.is_null() | TicketWatch::checked_at.le(due))
        .order_by(TicketWatch::id.asc())
        .with(TicketWatch::project)
        .get()
        .await?;
    let mut checked = Checked::default();
    for watch in watches {
        if watch.project.removed_at.is_some() {
            continue;
        }
        match check(&watch).await {
            Ok(started) => checked.started += started,
            Err(error) => checked.failed.push(format!("{}: {error}", watch.project.name)),
        }
    }
    Ok(checked)
}

/// Reads one project's marked tickets and starts the ones the rules let start. Returns how
/// many started: none while another check of the same project is still going.
pub async fn check(watch: &TicketWatch) -> laravel::Result<usize> {
    let started = cache::lock(&format!("marked-tickets:{}", watch.project_id), 10.minutes())?
        .get(async || {
            // It may have been switched off while this check waited its turn.
            let Some(watch) = TicketWatch::find(watch.id).await? else {
                return Ok(0);
            };
            // Starting a run is a deep future, and this may run inside a request.
            let read = Box::pin(start_marked(&watch)).await;
            let problem = match &read {
                Ok(read) if read.more => Some(format!(
                    "{LISTED} open tickets carry the label, and only the {LISTED} oldest are read. Close the finished ones."
                )),
                Ok(_) => None,
                Err(error) => Some(error.to_string()),
            };
            update!(TicketWatch::query().filter(TicketWatch::id.eq(watch.id)) {
                checked_at: Some(laravel::now().timestamp()),
                problem: problem,
            })
            .await?;
            read.map(|read| read.started)
        })
        .await?;
    Ok(started.unwrap_or(0))
}

#[derive(Default)]
struct Read {
    started: usize,
    /// Whether the tracker may hold more tickets than one check reads.
    more: bool,
}

async fn start_marked(watch: &TicketWatch) -> laravel::Result<Read> {
    let project = Project::find_or_fail(watch.project_id).await?;
    let rules = rules::combine(&rules::in_force(&project).await?)?;
    let Some(marked) = rules.automatic.marked() else {
        return Ok(Read::default());
    };
    let person = User::find_or_fail(watch.started_by_id).await?;
    if !person.can(ProjectPolicy::start_run, &project).await? {
        return Err(laravel::abort_with(
            403,
            format!(
                "{} switched this on and may no longer start runs here. Someone who may has to switch it on again.",
                person.name
            ),
        ));
    }
    let connection = Connection::for_ticket(&project, watch.provider, &watch.place).await?;
    let found = marked::list(&connection, &watch.place, &marked.labels()).await?;
    forget_others(&project, &found).await?;

    let mut under_way = under_way(&project).await?;
    let mut read = Read {
        started: 0,
        more: found.len() >= LISTED,
    };
    for issue in &found {
        if started_before(&project, issue).await? {
            continue;
        }
        match marked.may_start(&issue.seen(), under_way) {
            Ok(()) => match Box::pin(start(&project, &person, watch, issue)).await {
                Ok(run) => {
                    remember(&project, issue, MarkedTicketState::Started, None, Some(run.id)).await?;
                    under_way += 1;
                    read.started += 1;
                }
                Err(error) => {
                    let reason = Some(error.to_string());
                    remember(&project, issue, MarkedTicketState::Waiting, reason, None).await?;
                }
            },
            // The tracker listed something it wasn't asked for.
            Err(Held::NotMarked | Held::Closed) => {}
            Err(held) => {
                let state = if held.passes() {
                    MarkedTicketState::Waiting
                } else {
                    MarkedTicketState::Held
                };
                remember(&project, issue, state, Some(held.to_string()), None).await?;
            }
        }
    }
    Ok(read)
}

/// Starts `issue` as a build run that `person` asked for, on exactly the text the trust core
/// judged.
async fn start(
    project: &Project,
    person: &User,
    watch: &TicketWatch,
    issue: &MarkedIssue,
) -> laravel::Result<AgentRun> {
    stages::submit_beside(
        project,
        person,
        NewRun {
            ticket: issue.ticket.agent_text(),
            mode: RunMode::Build,
            agent: watch.agent.clone(),
            base_ref: None,
            ticket_source: Some(issue.ticket.source()),
            improvement: None,
            by_itself: Some(ByItself::MarkedTicket),
            team: None,
            tests_first: false,
            security: Vec::new(),
        },
        None,
    )
    .await
}

/// How many of the project's changes that began with a marked ticket haven't ended,
/// whichever attempt each is at.
async fn under_way(project: &Project) -> laravel::Result<u32> {
    let runs = AgentRun::whole()
        .filter(AgentRun::project_id.eq(project.id) & AgentRun::status.is_in(UNDER_WAY))
        .get()
        .await?;
    let mut count = 0;
    for run in runs {
        if first_attempt(run).await?.by_itself == Some(ByItself::MarkedTicket) {
            count += 1;
        }
    }
    Ok(count)
}

async fn first_attempt(mut run: AgentRun) -> laravel::Result<AgentRun> {
    while let Some(previous) = run.previous_run_id {
        run = AgentRun::find_or_fail(previous).await?;
    }
    Ok(run)
}

/// Whether the project has a run for this ticket, whoever started it. The ticket is
/// remembered with it, so the list shows what became of it.
async fn started_before(project: &Project, issue: &MarkedIssue) -> laravel::Result<bool> {
    let known = MarkedTicket::first_where(of(project, issue)).await?;
    if known.is_some_and(|ticket| ticket.state == MarkedTicketState::Started) {
        return Ok(true);
    }
    // People may type a reference in other capitals; the address is the tracker's own.
    let run = AgentRun::query()
        .filter(
            AgentRun::project_id.eq(project.id)
                & (col("ticket_source->reference").eq(issue.ticket.reference.as_str())
                    | col("ticket_source->url").eq(issue.ticket.url.as_str())),
        )
        .order_by(AgentRun::id.asc())
        .first()
        .await?;
    let Some(run) = run else { return Ok(false) };
    remember(project, issue, MarkedTicketState::Started, None, Some(run.id)).await?;
    Ok(true)
}

fn of(project: &Project, issue: &MarkedIssue) -> laravel::db::Condition {
    MarkedTicket::project_id.eq(project.id)
        & MarkedTicket::provider.eq(issue.ticket.provider)
        & MarkedTicket::reference.eq(issue.ticket.reference.as_str())
}

async fn remember(
    project: &Project,
    issue: &MarkedIssue,
    state: MarkedTicketState,
    reason: Option<String>,
    agent_run_id: Option<u64>,
) -> laravel::Result<()> {
    let url = &issue.ticket.url;
    MarkedTicket::update_or_create(
        of(project, issue),
        create!(MarkedTicket {
            project_id: project.id,
            provider: issue.ticket.provider,
            reference: &issue.ticket.reference,
            url: if url.starts_with("https://") || url.starts_with("http://") {
                url.as_str()
            } else {
                ""
            },
            title: &issue.ticket.title,
            state: state,
            reason: reason,
            agent_run_id: agent_run_id,
        }),
    )
    .await?;
    Ok(())
}

/// Forgets the tickets that never started and are no longer marked, or are closed.
async fn forget_others(project: &Project, found: &[MarkedIssue]) -> laravel::Result<()> {
    let left = MarkedTicket::query()
        .filter(MarkedTicket::project_id.eq(project.id) & MarkedTicket::state.ne(MarkedTicketState::Started))
        .get()
        .await?;
    for ticket in left {
        let listed = found
            .iter()
            .any(|issue| issue.ticket.provider == ticket.provider && issue.ticket.reference == ticket.reference);
        if !listed {
            ticket.delete().await?;
        }
    }
    Ok(())
}
