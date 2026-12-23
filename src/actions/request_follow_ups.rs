//! Following up on delivered pull and merge requests: when a check failed there, or the team
//! commented on the code, the change gets another attempt that is told so. It goes through
//! the same gate, and once people approved it, to the same request. The trust core decides
//! what starts and what the agent is told.

use std::collections::BTreeSet;

use laravel::db::Json;
use laravel::model::update;
use laravel::time::ToSpan;
use serde_json::json;
use tollgate_core::automatic::{self, HostCheck, NoFollow, Remark, Request};
use tollgate_core::ticket;

use crate::actions::merges::DAYS;
use crate::actions::{journal, rules, runs};
use crate::integrations::code_host::answers::{self, Answers, Comment};
use crate::integrations::{Connection, code_host};
use crate::models::{AgentRun, AnsweredCheck, Project, RequestAnswers, RequestComment, RunStatus};

/// How long the team's last comment is left alone, since reviews come in pieces.
const QUIET_MINUTES: i64 = 5;

/// More attempts than any rules allow, so a damaged chain can't loop.
const MAX_ATTEMPT_WALK: usize = 16;

/// What one look at the open requests found.
#[derive(Debug, Default)]
pub struct Looked {
    /// Open requests the hosts were asked about.
    pub asked: usize,
    /// Attempts started.
    pub started: usize,
    /// Runs whose request could not be read, with why. They are asked again next time.
    pub failed: Vec<(u64, String)>,
}

/// Looks at every open request whose rules let Tollgate follow up on it.
pub async fn check() -> laravel::Result<Looked> {
    let since = (laravel::now() - DAYS.days()).timestamp();
    let answered = AgentRun::query()
        .filter(AgentRun::previous_run_id.is_not_null())
        .select_column(AgentRun::previous_run_id);
    let open = AgentRun::query()
        .filter(
            AgentRun::status.eq(RunStatus::Delivered)
                & AgentRun::outcome.is_null()
                & AgentRun::delivery.is_not_null()
                & AgentRun::created_at.ge(since)
                & AgentRun::id.is_not_in(answered),
        )
        .order_by(AgentRun::id.asc())
        .get()
        .await?;

    let mut looked = Looked::default();
    for run in open {
        let id = run.id;
        match Box::pin(look(run)).await {
            Ok(None) => {}
            Ok(Some(started)) => {
                looked.asked += 1;
                looked.started += usize::from(started);
            }
            Err(error) => {
                tracing::warn!(run = id, %error, "could not follow up on a delivered request");
                looked.asked += 1;
                looked.failed.push((id, error.to_string()));
            }
        }
    }
    Ok(looked)
}

/// Reads what `run`'s request was answered with and starts the next attempt if the trust
/// core lets it. `None` when the rules don't ask for it, so the host isn't either.
async fn look(mut run: AgentRun) -> laravel::Result<Option<bool>> {
    let project = Project::find_or_fail(run.project_id).await?;
    if project.removed_at.is_some() {
        return Ok(None);
    }
    // Both the rules it started with and the ones in force now must let it, so turning it
    // off stops it at once.
    let now = rules::combine_for(&rules::in_force(&project).await?, run.improvement)?;
    let both = [rules::for_run(&run).await?, now];
    if both.iter().any(|rules| !rules.automatic.follows_requests()) {
        return Ok(None);
    }
    let Some(delivery) = run.delivery.as_ref().map(|delivery| delivery.0.clone()) else {
        return Ok(None);
    };
    if delivery.number.is_none() {
        return Ok(None);
    }
    let connection = Connection::for_organization(project.organization_id, delivery.provider).await?;
    let state = Box::pin(code_host::state(&connection, &project, &delivery)).await?;
    if state.ended.is_some() {
        // The check for merges records what became of it.
        return Ok(Some(false));
    }
    let answers = Box::pin(answers::read(&connection, &project, &delivery)).await?;

    let told = already_told(&run).await?;
    let mut comments = Vec::new();
    let mut tellable: Vec<(&Comment, String)> = Vec::new();
    // Hosts list the newest first; the agent reads them in the order they were written.
    let mut written: Vec<&Comment> = answers
        .comments
        .iter()
        .filter(|comment| !told.contains(&comment.id))
        .collect();
    written.sort_by_key(|comment| comment.at);
    for comment in written {
        let inspected = ticket::inspect(&comment.text);
        let visible = inspected.visible.trim().to_string();
        let held = automatic::may_tell(comment.author, inspected.has_hidden(), visible.is_empty()).err();
        comments.push(RequestComment {
            id: comment.id.clone(),
            by: comment.by.clone(),
            place: comment.place.clone(),
            url: comment.url.clone(),
            text: held.is_none().then(|| visible.clone()),
            held: held.map(|why| why.to_string()),
        });
        if held.is_none() {
            tellable.push((comment, visible));
        }
    }
    let quiet_since = (laravel::now() - QUIET_MINUTES.minutes()).timestamp();
    let request = Request {
        number: u32::try_from(run.attempt).unwrap_or(u32::MAX),
        as_delivered: state.is_at(&delivery.commit),
        running: answers.running,
        failed: answers.failed.len(),
        remarks: tellable.len(),
        still_writing: tellable
            .iter()
            .any(|(comment, _)| comment.at.is_some_and(|at| at > quiet_since)),
    };
    let refused = both
        .iter()
        .find_map(|rules| rules.automatic.may_follow(&rules.review, &request).err());

    let mut found = RequestAnswers {
        failed: answers
            .failed
            .iter()
            .map(|check| AnsweredCheck {
                name: check.name.clone(),
                url: check.url.clone(),
            })
            .collect(),
        comments,
        running: answers.running,
        waiting: refused
            .filter(|why| *why != NoFollow::Nothing)
            .map(|why| why.to_string()),
        unread: answers.unread.clone(),
    };
    let next = match refused {
        Some(_) => None,
        None => {
            let (notes, failed) = (notes(&tellable), failed_checks(&answers));
            match Box::pin(runs::follow_up(&run, notes, failed)).await {
                Ok(next) => Some(next),
                Err(error) => {
                    found.waiting = Some(error.to_string());
                    None
                }
            }
        }
    };
    let changed = run.answers.as_ref().map(|answers| &answers.0) != Some(&found);
    let nothing = found == RequestAnswers::default() && run.answers.is_none();
    if changed && !nothing {
        let stopped = next.is_none() && refused.is_none_or(|why| !why.passes());
        let reason = found.waiting.clone();
        update!(run {
            answers: Some(Json(found.clone()))
        })
        .await?;
        if stopped {
            journal::record(&run, "not_followed_up", json!({ "reason": reason })).await?;
        }
    }
    let Some(next) = next else {
        return Ok(Some(false));
    };
    journal::record(
        &run,
        "followed_up",
        json!({
            "next": next.0.id,
            "attempt": next.0.attempt,
            "request": delivery.url,
            "failed": found.failed.iter().map(|check| &check.name).collect::<Vec<_>>(),
            "comments": tellable.iter().map(|(comment, _)| &comment.id).collect::<Vec<_>>(),
        }),
    )
    .await?;
    Box::pin(runs::launch_beside(next.0, next.1)).await?;
    Ok(Some(true))
}

/// The comments earlier attempts at `run`'s change were told, which aren't told twice.
async fn already_told(run: &AgentRun) -> laravel::Result<BTreeSet<String>> {
    let mut told = BTreeSet::new();
    let mut previous = run.previous_run_id;
    for _ in 0..MAX_ATTEMPT_WALK {
        let Some(id) = previous else { break };
        let earlier = AgentRun::find_or_fail(id).await?;
        let comments = earlier.answers.iter().flat_map(|answers| &answers.0.comments);
        told.extend(
            comments
                .filter(|comment| comment.held.is_none())
                .map(|comment| comment.id.clone()),
        );
        previous = earlier.previous_run_id;
    }
    Ok(told)
}

fn notes(comments: &[(&Comment, String)]) -> Option<String> {
    let remarks: Vec<Remark<'_>> = comments
        .iter()
        .map(|(comment, visible)| Remark {
            by: &comment.by,
            place: comment.place.as_deref(),
            text: visible,
        })
        .collect();
    automatic::remarks(&remarks)
}

fn failed_checks(answers: &Answers) -> Option<String> {
    let failed: Vec<HostCheck<'_>> = answers
        .failed
        .iter()
        .map(|check| HostCheck {
            name: &check.name,
            said: &check.said,
        })
        .collect();
    automatic::failed_on_request(&failed)
}
