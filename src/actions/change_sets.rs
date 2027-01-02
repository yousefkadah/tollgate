//! Changes to several projects that belong together. A run started from a change to a
//! project this one uses may follow that change: people approve each by itself, and
//! Tollgate's own status on the follower's request passes only once the other merged, so
//! they merge in order. The trust core decides how the followed change stands (`request`).
//!
//! A change is all its attempts. The one followed may be sent back or tried again, and the
//! follower goes on waiting for it.

use std::collections::BTreeSet;

use laravel::db::Json;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::request::{Attempt, Followed, Standing};

use crate::actions::{journal, runs, waiting};
use crate::integrations::OutcomeState;
use crate::models::{AgentRun, OutsideChecks, Project, ProjectPolicy, RunStatus, User};

/// More changes than anyone sets up by hand.
const MAX_CHANGES: usize = 50;
/// More attempts than any rules allow, so a damaged chain can't loop.
const MAX_ATTEMPTS: usize = 50;

/// Every attempt at the change `run` is one of, first to last.
pub async fn attempts(run: &AgentRun) -> laravel::Result<Vec<AgentRun>> {
    let mut chain = vec![run.clone()];
    while let Some(previous) = chain[0].previous_run_id
        && chain.len() < MAX_ATTEMPTS
        && let Some(previous) = AgentRun::find(previous).await?
    {
        chain.insert(0, previous);
    }
    while chain.len() < MAX_ATTEMPTS
        && let Some(next) = AgentRun::first_where(AgentRun::previous_run_id.eq(chain[chain.len() - 1].id)).await?
    {
        chain.push(next);
    }
    Ok(chain)
}

pub(crate) fn standing(attempts: &[AgentRun]) -> Followed {
    let attempts: Vec<Attempt> = attempts.iter().map(attempt).collect();
    Followed::by(&attempts)
}

fn attempt(run: &AgentRun) -> Attempt {
    if run.status != RunStatus::Delivered {
        return match runs::is_finished(run.status) {
            true => Attempt::Stopped,
            false => Attempt::Open,
        };
    }
    match run.outcome.as_ref().map(|outcome| outcome.state) {
        Some(OutcomeState::Merged) => Attempt::Merged,
        Some(OutcomeState::Closed | OutcomeState::Updated) => Attempt::Stopped,
        None => match run.delivery.as_ref().is_some_and(|delivery| delivery.number.is_some()) {
            true => Attempt::Open,
            // Handed over as a patch: there is no request to see merged.
            false => Attempt::Merged,
        },
    }
}

/// How the change `run` follows stands. `None` when it follows none.
pub async fn followed(run: &AgentRun) -> laravel::Result<Option<Followed>> {
    let Some(id) = run.follows_run_id else {
        return Ok(None);
    };
    // One that is gone can't be seen merged.
    Ok(Some(match AgentRun::find(id).await? {
        Some(other) => standing(&attempts(&other).await?),
        None => Followed::Stopped,
    }))
}

/// The changes that belong together with `run`'s, in the order they merge: each with the
/// step it is at, one after the change it follows. Empty when `run`'s is on its own. A
/// change in a project `user` doesn't see is there without saying what it is.
pub async fn of(run: &AgentRun, user: &User) -> laravel::Result<Vec<Value>> {
    let mut first = attempts(run).await?;
    let mut seen = BTreeSet::from([first[0].id]);
    while let Some(id) = first[first.len() - 1].follows_run_id
        && let Some(other) = AgentRun::find(id).await?
    {
        let other = attempts(&other).await?;
        if !seen.insert(other[0].id) || seen.len() > MAX_CHANGES {
            break;
        }
        first = other;
    }

    let mut seen = BTreeSet::from([first[0].id]);
    let mut set = Vec::new();
    let mut step = vec![(first, None)];
    let mut number = 1;
    while !step.is_empty() {
        let mut next = Vec::new();
        for (change, follows) in step {
            let latest = &change[change.len() - 1];
            for follower in AgentRun::query()
                .filter(AgentRun::follows_run_id.is_in(change.iter().map(|run| run.id).collect::<Vec<_>>()))
                .order_by(AgentRun::id.asc())
                .get()
                .await?
            {
                let follower = attempts(&follower).await?;
                if seen.len() < MAX_CHANGES && seen.insert(follower[0].id) {
                    next.push((follower, Some(latest.id)));
                }
            }
            set.push(told(&change, latest, number, follows, run, user).await?);
        }
        step = next;
        number += 1;
    }
    Ok(if set.len() > 1 { set } else { Vec::new() })
}

async fn told(
    change: &[AgentRun],
    latest: &AgentRun,
    step: usize,
    follows: Option<u64>,
    seen_from: &AgentRun,
    user: &User,
) -> laravel::Result<Value> {
    let project = Project::find_or_fail(latest.project_id).await?;
    if !user.can(ProjectPolicy::view, &project).await? {
        return Ok(json!({
            "id": null,
            "step": step,
            "follows": follows,
            "project": "A project you don't see",
            "code_host": project.code_host,
            "title": null,
            "status": latest.status,
            "standing": standing(change).as_str(),
            "url": null,
            "here": false,
        }));
    }
    let delivery = change.iter().rev().find_map(|run| run.delivery.as_ref());
    Ok(json!({
        "id": latest.id,
        "step": step,
        "follows": follows,
        "project": project.name,
        "code_host": project.code_host,
        "title": waiting::title(latest),
        "status": latest.status,
        "standing": standing(change).as_str(),
        "url": delivery.filter(|delivery| delivery.number.is_some()).map(|delivery| &delivery.url),
        "here": change.iter().any(|run| run.id == seen_from.id),
    }))
}

/// Has `run`'s change no longer wait for the one it follows, as `by` decided. Every attempt
/// lets go, so none that comes later waits again.
pub async fn let_go(run: &AgentRun, by: &User) -> laravel::Result<()> {
    let Some(follows) = run.follows_run_id else {
        return Err(laravel::abort_with(409, "This change doesn't wait for another."));
    };
    let change = attempts(run).await?;
    for mut attempt in change {
        // Its status says it waits even if nobody looked since, so the next look clears it.
        let now = laravel::now().timestamp();
        let outside = match (&attempt.status, &attempt.outside) {
            (RunStatus::Delivered, None) => Some(Json(OutsideChecks {
                checks: Vec::new(),
                missing: Vec::new(),
                standing: Some(Standing::Waiting.as_str().into()),
                followed: Some(Followed::Open.as_str().into()),
                unread: None,
                since: now,
                read_at: now,
            })),
            (_, seen) => seen.clone(),
        };
        update!(attempt {
            follows_run_id: None::<u64>,
            outside,
        })
        .await?;
    }
    journal::record(
        run,
        "follows.ended",
        json!({ "by": format!("user:{}", by.id), "followed": follows }),
    )
    .await?;
    Ok(())
}
