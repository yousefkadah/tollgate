//! Improvements proposed from production signals: reading the signals, and starting or
//! dismissing a proposal.
//!
//! Nothing is read for a project until its rules give a kind of proposal paths, and a
//! proposal only becomes a run when a person who may start runs starts it, after reading
//! exactly what the agent will read. The run then goes through the same gate as any other,
//! on a scope narrowed to the kind's paths.

use laravel::model::{create, update};
use tollgate_core::improvement::{self, Kind};

use crate::actions::rules;
use crate::actions::runs::{self as stages, NewRun};
use crate::integrations::{Connection, TicketSource, sentry};
use crate::models::{AgentRun, Improvement, ImprovementKind, ImprovementState, Project, Provider, RunMode, User};

/// The most proposals one check makes for one project. The rest wait for the next.
pub const PER_CHECK: usize = 10;

/// What one check of the signals did.
#[derive(Debug, Default)]
pub struct Collected {
    pub proposed: usize,
    /// One line per project that couldn't be read, naming it. Read again next time.
    pub failed: Vec<String>,
}

/// Reads the signals of every project whose rules ask for proposals, and proposes an
/// improvement for each one not proposed before.
pub async fn collect() -> laravel::Result<Collected> {
    let projects = Project::query()
        .filter(Project::sentry_project.is_not_null())
        .order_by(Project::id.asc())
        .get()
        .await?;
    let mut collected = Collected::default();
    for project in projects {
        match collect_for(&project).await {
            Ok(proposed) => collected.proposed += proposed,
            Err(error) => collected.failed.push(format!("{}: {error}", project.name)),
        }
    }
    Ok(collected)
}

async fn collect_for(project: &Project) -> laravel::Result<usize> {
    let Some(slug) = project.sentry_project.as_deref() else {
        return Ok(0);
    };
    let rules = rules::combine(&rules::in_force(project).await?)?;
    if rules.improvement_paths(ImprovementKind::Test).is_empty() {
        return Ok(0);
    }
    let connection = Connection::for_organization(project.organization_id, Provider::Sentry).await?;
    let mut proposed = 0;
    for error in sentry::resolved_errors(&connection, slug).await? {
        if proposed == PER_CHECK {
            break;
        }
        let known = Improvement::query()
            .filter(
                Improvement::project_id.eq(project.id)
                    & Improvement::provider.eq(Provider::Sentry)
                    & Improvement::external_id.eq(&error.id),
            )
            .exists()
            .await?;
        if known {
            continue;
        }
        let signal = sentry::signal(&connection, &error).await?;
        let draft = improvement::draft(Kind::Test, &signal);
        create!(Improvement {
            project_id: project.id,
            kind: ImprovementKind::Test,
            provider: Provider::Sentry,
            external_id: &error.id,
            reference: cut(&error.reference, 64),
            url: if error.url.starts_with("https://") {
                cut(&error.url, 2048)
            } else {
                String::new()
            },
            title: cut(&error.title, 255),
            task: &draft.text,
            hidden: draft.hidden.iter().map(|hidden| hidden.describe()).collect::<Vec<_>>(),
            digest: draft.digest.to_hex(),
            state: ImprovementState::Proposed,
        })
        .await?;
        proposed += 1;
    }
    Ok(proposed)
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
        title: format!(
            "Add a regression test for {} issue {}",
            improvement.provider.label(),
            improvement.reference
        ),
        author: None,
        hidden: improvement.hidden.0.clone(),
        acceptance_criteria: Vec::new(),
        digest: improvement.digest.clone(),
        internal_id: Some(improvement.external_id.clone()),
    };
    let submitted = stages::submit(
        &project,
        user,
        NewRun {
            ticket: improvement.task.clone(),
            mode: RunMode::Build,
            agent,
            base_ref: None,
            ticket_source: Some(source),
            improvement: Some(improvement.kind),
        },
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

fn cut(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}
