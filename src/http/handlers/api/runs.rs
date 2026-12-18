use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

use crate::actions::runs::{self as stages, NewRun};
use crate::models::{AgentRun, AgentRunPolicy, Project, ProjectPolicy, RunMode, RunStatus, Scope, TokenScopes, User};

#[laravel::input]
#[validate(authenticated)]
pub struct SubmitRun {
    #[validate(required)]
    project_id: u64,
    #[validate(required, max_length(20000))]
    ticket: String,
    #[validate(required)]
    mode: RunMode,
    #[validate(required, max_length(64))]
    agent: String,
    #[validate(max_length(255))]
    base_ref: Option<String>,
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

    let run = stages::submit(
        &project,
        &user,
        NewRun {
            ticket: form.ticket,
            mode: form.mode,
            agent: form.agent,
            base_ref: form.base_ref,
        },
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
