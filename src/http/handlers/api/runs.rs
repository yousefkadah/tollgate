use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

use crate::actions::runs::{self as stages, NewRun};
use crate::actions::teams::Wanted;
use crate::integrations::{Connection, tickets};
use crate::models::{
    AgentRun, AgentRunPolicy, Project, ProjectPolicy, Provider, RunMode, RunStatus, Scope, TokenScopes, User,
};

#[laravel::input]
#[validate(authenticated)]
pub struct SubmitRun {
    #[validate(required)]
    project_id: u64,
    /// The task, written out. Give this or a tracker ticket.
    #[validate(max_length(20000))]
    ticket: Option<String>,
    ticket_provider: Option<Provider>,
    #[validate(max_length(255))]
    ticket_reference: Option<String>,
    #[validate(required)]
    mode: RunMode,
    #[validate(required, max_length(64))]
    agent: String,
    #[validate(max_length(255))]
    base_ref: Option<String>,
    /// Whether a team of agents shares the task.
    #[serde(default)]
    team: bool,
    /// Whether the team starts without a person having read its plan. A plan that waits is
    /// started on the run's page.
    #[serde(default)]
    start_at_once: bool,
    /// Whether another agent writes the tests first, and whoever writes the code can't touch
    /// them.
    #[serde(default)]
    tests_first: bool,
}

/// What an API client may read about a run: its progress and hashes, never the patch,
/// the approval controls or any secret.
#[derive(Serialize)]
pub struct RunStatusView {
    id: u64,
    project_id: u64,
    mode: RunMode,
    status: RunStatus,
    agent: String,
    base_commit: Option<String>,
    seal_hash: Option<String>,
    patch_hash: Option<String>,
    report_hash: Option<String>,
    candidate_hash: Option<String>,
    failure: Option<String>,
}

impl From<&AgentRun> for RunStatusView {
    fn from(run: &AgentRun) -> Self {
        RunStatusView {
            id: run.id,
            project_id: run.project_id,
            mode: run.mode,
            status: run.status,
            agent: run.agent.clone(),
            base_commit: run.base_commit.clone(),
            seal_hash: run.seal_hash.clone(),
            patch_hash: run.patch_hash.clone(),
            report_hash: run.report_hash.clone(),
            candidate_hash: run.candidate_hash.clone(),
            failure: run.failure.clone(),
        }
    }
}

pub async fn store(input: ValidRequest<SubmitRun>) -> laravel::Result<(StatusCode, Json<RunStatusView>)> {
    let (form, request) = input.into_parts();
    require_scope(&request, Scope::SubmitRuns)?;
    let user: User = request.user().await?.or_abort(401)?;

    let project = Project::find_or_fail(form.project_id).await?;
    user.authorize(ProjectPolicy::start_run, &project).await?;

    let (ticket, ticket_source) = match (form.ticket, form.ticket_provider, form.ticket_reference) {
        (Some(text), None, None) if !text.trim().is_empty() => {
            let inspected = tollgate_core::ticket::inspect(&text);
            if inspected.has_hidden() {
                return Err(hidden_text());
            }
            (inspected.visible, None)
        }
        (None, Some(provider), Some(reference)) => {
            let connection = Connection::for_ticket(&project, provider, &reference).await?;
            let imported = tickets::fetch(&connection, &reference).await?;
            let source = imported.source();
            // No person reviews an API submission, so hidden text stops it here. Someone
            // can read the ticket and start the run from the console instead.
            if !source.hidden.is_empty() {
                return Err(hidden_text());
            }
            (imported.agent_text(), Some(source))
        }
        _ => {
            return Err(laravel::abort_with(
                422,
                "Give either `ticket`, or both `ticket_provider` and `ticket_reference`.",
            ));
        }
    };

    let run = stages::submit_beside(
        &project,
        &user,
        NewRun {
            ticket,
            mode: form.mode,
            agent: form.agent,
            base_ref: form.base_ref,
            ticket_source,
            improvement: None,
            by_itself: None,
            team: form.team.then_some(Wanted {
                see_first: !form.start_at_once,
            }),
            tests_first: form.tests_first,
            security: Vec::new(),
        },
        None,
    )
    .await?;

    Ok((StatusCode::CREATED, Json(RunStatusView::from(&run))))
}

pub async fn show(request: Request) -> laravel::Result<Json<RunStatusView>> {
    require_scope(&request, Scope::ReadRuns)?;
    let user: User = request.user().await?.or_abort(401)?;
    let run: AgentRun = request.bound().await?;
    user.authorize(AgentRunPolicy::view, &run).await?;

    Ok(Json(RunStatusView::from(&run)))
}

fn hidden_text() -> laravel::Error {
    laravel::abort_with(
        422,
        "The ticket contains text a reader would not see (comments or invisible characters). Start this run from the console so a person can review it.",
    )
}

/// A delivered run's signed evidence. Evidence holds no secrets.
pub async fn evidence(request: Request) -> laravel::Result<Response> {
    require_scope(&request, Scope::ReadRuns)?;
    let user: User = request.user().await?.or_abort(401)?;
    let run: AgentRun = request.bound().await?;
    user.authorize(AgentRunPolicy::view, &run).await?;
    crate::http::handlers::run_evidence::download(&run)
}

fn require_scope(request: &Request, scope: Scope) -> laravel::Result<()> {
    let granted = request
        .extension::<TokenScopes>()
        .is_some_and(|scopes| scopes.0.contains(&scope));
    if !granted {
        return Err(laravel::abort_with(
            403,
            "This token does not have the scope for this request.",
        ));
    }
    Ok(())
}
