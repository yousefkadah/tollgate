//! Security lists on runs. The trust core has the lists, tells which of them a task or a
//! change touches, and reads what an agent says of each point (`security`). Here they are
//! kept with the run:
//!
//! - Its agents are told the lists their task touches, and those a person added.
//! - Once there is a change, it is looked at again: a task often says nothing of what it touches.
//! - Another agent goes through all of them. Where the rules name one, it runs in the sandbox
//!   beside the reviewers (`reviewers`) and what it leaves open needs the approvals the rules
//!   say. For a run done with Claude Code on a person's own computer, that person's Claude Code
//!   can do it instead, on their plan. That counts for no approval and the candidate doesn't
//!   bind it.
//! - Either way, whoever approves has to have looked at each point that is open.

use laravel::db::Json;
use serde_json::{Value, json};
use tollgate_core::hash::Digest;
use tollgate_core::review::Assessment;
use tollgate_core::security::{self as core, CHECKER, Check, Found, Said, Topic};

use crate::actions::agents::Agent;
use crate::actions::rules::Rules;
use crate::actions::{guides, journal, own_computer, reviewers, rules, runs};
use crate::models::{AgentRun, ReviewerRun, RunStatus, User};
use crate::support::artifacts::{FoundHow, Malformed, RunSecurity, StoredFound, StoredTopic};

/// What the agents of a new run are told: the lists `task` touches, those a person `picked`,
/// and those the attempt before it was about. Refuses a pick that is no list's.
pub fn for_a_run(task: &str, picked: &[String], earlier: Option<&RunSecurity>) -> laravel::Result<Option<RunSecurity>> {
    let mut told: Vec<StoredFound> = core::found_in_task(task)
        .into_iter()
        .map(|found| StoredFound::new(found, FoundHow::Task))
        .collect();
    let mut add = |topic: &str, how: FoundHow| {
        if !told.iter().any(|found| found.topic == topic) {
            told.push(StoredFound::plain(topic, how));
        }
    };
    for topic in picked {
        add(topic, FoundHow::Person);
    }
    for found in earlier
        .iter()
        .flat_map(|before| before.told.iter().chain(&before.touched))
    {
        // One this version no longer has says nothing to an agent.
        if core::topics(&[&found.topic]).is_ok() {
            add(
                &found.topic,
                match found.how {
                    FoundHow::Person => FoundHow::Person,
                    _ => FoundHow::Earlier,
                },
            );
        }
    }
    let lists = lists(&told)?;
    if lists.is_empty() {
        return Ok(None);
    }
    told.sort_by_key(|found| lists.iter().position(|topic| topic.key == found.topic));
    Ok(Some(RunSecurity {
        lists,
        told,
        touched: Vec::new(),
    }))
}

/// Why `keys` can't all be picked, if one is no list's.
pub fn unknown(keys: &[String]) -> Option<String> {
    core::topics(keys)
        .err()
        .map(|why| crate::actions::lessons::sentence(&why))
}

fn lists(found: &[StoredFound]) -> laravel::Result<Vec<StoredTopic>> {
    let keys: Vec<&str> = found.iter().map(|found| found.topic.as_str()).collect();
    let topics = core::topics(&keys).map_err(|why| laravel::abort_with(422, why))?;
    Ok(topics.iter().map(StoredTopic::from).collect())
}

/// What a run is about once its change is there and touches `found`. A list it was already
/// told stays word for word as it was told.
pub fn with_change(before: Option<RunSecurity>, found: Vec<Found>) -> laravel::Result<Option<RunSecurity>> {
    let touched: Vec<StoredFound> = found
        .into_iter()
        .map(|found| StoredFound::new(found, FoundHow::Change))
        .collect();
    let mut security = before.unwrap_or_default();
    for topic in lists(&touched)? {
        if !security.lists.iter().any(|known| known.key == topic.key) {
            security.lists.push(topic);
        }
    }
    security.touched = touched;
    Ok((!security.lists.is_empty()).then_some(security))
}

/// The lists that are about `run`. A part was told what its team was.
async fn of(run: &AgentRun) -> laravel::Result<RunSecurity> {
    let whole = match run.team_run_id {
        Some(id) => AgentRun::find_or_fail(id).await?.security,
        None => run.security.clone(),
    };
    Ok(whole.map(|security| security.0).unwrap_or_default())
}

fn read(lists: &[StoredTopic]) -> laravel::Result<Vec<Topic>> {
    Ok(lists.iter().map(Topic::try_from).collect::<Result<_, Malformed>>()?)
}

fn told(security: &RunSecurity) -> laravel::Result<Vec<Topic>> {
    let mut topics = read(&security.lists)?;
    topics.retain(|topic| security.told.iter().any(|found| found.topic == topic.key));
    Ok(topics)
}

/// What the agents of `run` are told below their task. Empty if it touches no list.
pub async fn brief(run: &AgentRun) -> laravel::Result<String> {
    let brief = core::brief(&told(&of(run).await?)?);
    Ok(match brief.is_empty() {
        true => brief,
        false => format!("\n\n---\n\n{brief}\n"),
    })
}

/// What a run's journal says it was told: which lists, and the hash of every word of them.
pub fn recorded(security: &RunSecurity) -> laravel::Result<Value> {
    let topics = told(security)?;
    let keys: Vec<&str> = topics.iter().map(|topic| topic.key.as_str()).collect();
    Ok(json!({ "topics": keys, "hash": core::hash(&topics).to_hex() }))
}

/// The lists a check of `run`'s change goes through: what its agents were told, and what the
/// change touches.
pub fn asked(run: &AgentRun) -> laravel::Result<Vec<Topic>> {
    read(run.security.as_ref().map_or(&[], |security| &security.lists))
}

/// Whoever checked `run`'s change, if someone did or is at it.
pub async fn checker(run: &AgentRun) -> laravel::Result<Option<ReviewerRun>> {
    ReviewerRun::first_where(ReviewerRun::agent_run_id.eq(run.id) & ReviewerRun::name.eq(CHECKER)).await
}

/// What a finished checker's answer says, as the trust core reads it.
pub fn check_of(checker: &ReviewerRun) -> laravel::Result<Check> {
    let asked = read(checker.asked.as_ref().map_or(&[], |asked| &asked[..]))?;
    let tree = Digest::from_hex(&checker.tree).ok_or(Malformed("tree of a security check"))?;
    Ok(Check::read(
        &asked,
        tree,
        checker.answer.as_deref(),
        checker.failure.as_deref(),
    ))
}

async fn given(run: &AgentRun) -> laravel::Result<Option<Check>> {
    let finished = checker(run).await?.filter(|checker| checker.finished_at.is_some());
    finished.as_ref().map(check_of).transpose()
}

/// The check that counts toward what `run`'s change needs: the one its rules ask for, or that
/// it never came. `None` where no rule asks, or the change touches no list.
pub async fn counted(run: &AgentRun, rules: &Rules, tree: Digest) -> laravel::Result<Option<Check>> {
    let wanted = rules.review.asks_for_security();
    let gave = match wanted {
        true => given(run).await?,
        false => None,
    };
    Ok(core::standing(wanted, &asked(run)?, tree, gave))
}

/// The check whoever approves `run` has to have looked at: the one that counts, or else what
/// the requester's own Claude Code said. One of those that failed is as good as none.
pub async fn to_look_at(run: &AgentRun, assessment: &Assessment) -> laravel::Result<Option<Check>> {
    match &assessment.security {
        Some(counted) => Ok(Some(counted.clone())),
        None => Ok(given(run).await?.filter(|check| check.failure().is_none())),
    }
}

/// What a journal says of a check: what it left open, or why there is none.
pub fn checked(check: &Check) -> Value {
    json!({
        "check": check.hash().to_hex(),
        "open": check.open().map(|said| &said.point.key).collect::<Vec<_>>(),
        "no_check": check.failure(),
    })
}

/// What the evidence of `run`'s delivered change says of its security lists.
pub async fn for_evidence(run: &AgentRun, assessment: &Assessment) -> laravel::Result<Value> {
    let topics = asked(run)?;
    if topics.is_empty() {
        return Ok(Value::Null);
    }
    let mut entry = json!({
        "topics": topics.iter().map(|topic| &topic.key).collect::<Vec<_>>(),
        "counts": assessment.security.is_some(),
    });
    if let Some(check) = to_look_at(run, assessment).await? {
        for (name, value) in checked(&check).as_object().into_iter().flatten() {
            entry[name] = value.clone();
        }
    }
    Ok(entry)
}

/// Why `run`'s person can't have its change checked on their computer now, if they can't.
pub async fn refusal(run: &AgentRun) -> laravel::Result<Option<String>> {
    if !run.on_own_computer() {
        return Ok(Some(
            "Only a run done with Claude Code on your computer is checked there. For others, the rules name who checks."
                .into(),
        ));
    }
    if rules::for_run(run).await?.review.asks_for_security() {
        return Ok(Some(
            "The rules name who checks this change, so your Claude Code's word wouldn't count.".into(),
        ));
    }
    if run.status != RunStatus::AwaitingApproval {
        return Ok(Some(format!("Run {}'s change isn't waiting for approval.", run.id)));
    }
    if asked(run)?.is_empty() {
        return Ok(Some(format!(
            "Run {}'s change touches none of the security lists.",
            run.id
        )));
    }
    own_computer::stopped(run.requested_by_id).await
}

/// Whether `run` has a check that can be read.
pub async fn has(run: &AgentRun) -> laravel::Result<bool> {
    Ok(given(run).await?.is_some_and(|check| check.failure().is_none()))
}

/// Has Claude Code on this computer check `run`'s change, in place of an earlier check.
/// Returns why there is none, if there is none.
pub async fn check_here(run: &AgentRun, claude_version: &str) -> laravel::Result<Result<Check, String>> {
    if let Some(why) = refusal(run).await? {
        return Err(laravel::abort_with(409, why));
    }
    let patch = runs::stored_patch(run)?;
    let topics = asked(run)?;
    let task = core::check_task(
        &topics,
        &runs::task_with_notes(run),
        &patch,
        &rules::stored_changes(run)?,
    );
    let tree = patch.tree();
    let root = own_computer::reading_folder(run, own_computer::CHECK)?;
    let answered = guides::read_change(run, patch, &root, task).await?;
    let (answer, failure) = match &answered.answer {
        Ok(answer) => (Some(answer.as_str()), None),
        Err(failure) => (None, Some(failure.as_str())),
    };
    let check = Check::read(&topics, tree, answer, failure);
    let read = match check.failure() {
        Some(why) => Err(why.to_string()),
        None => Ok(check.clone()),
    };
    // A check that can be read is worth more than a failed try at a new one.
    if read.is_err() && has(run).await? {
        return Ok(read);
    }
    let pinned: Vec<StoredTopic> = topics.iter().map(StoredTopic::from).collect();
    reviewers::keep_own(run, CHECKER, tree, Some(Json(pinned)), &answered).await?;
    let mut entry = checked(&check);
    entry["agent"] = json!(Agent::OWN_COMPUTER);
    entry["claude_code"] = json!(claude_version);
    entry["answer"] = json!(answered.hash());
    journal::record(run, "security.checked", entry).await?;
    Ok(read)
}

/// The lists that are about `run` for its page, with what was said of each point, or how
/// `user` can have them checked. `None` if it touches no list. `assessment` is of a change
/// that waits for approval.
pub async fn shown(run: &AgentRun, user: &User, assessment: Option<&Assessment>) -> laravel::Result<Option<Value>> {
    let security = of(run).await?;
    let checker = checker(run).await?.filter(|checker| checker.finished_at.is_some());
    let mut lists = security.lists.clone();
    for topic in checker
        .iter()
        .flat_map(|checker| &checker.asked)
        .flat_map(|asked| &asked.0)
    {
        if !lists.iter().any(|known| known.key == topic.key) {
            lists.push(topic.clone());
        }
    }
    if lists.is_empty() {
        return Ok(None);
    }
    let counted = assessment.and_then(|assessment| assessment.security.clone());
    let counts = counted.is_some()
        || rules::for_run(run)
            .await
            .is_ok_and(|rules| rules.review.asks_for_security());
    let check = match counted {
        Some(counted) => Some(counted),
        None => checker.as_ref().map(check_of).transpose()?,
    };
    let look_at: Vec<&str> = match &check {
        Some(check) if counts || check.failure().is_none() => check.to_look_at(),
        _ => Vec::new(),
    };
    // The command names folders on this machine, so only whoever runs it sees it.
    let command = match run.requested_by_id == user.id && refusal(run).await?.is_none() {
        true => Some(own_computer::typed("tollgate:security", run)?),
        false => None,
    };
    let said = |key: &str| check.iter().flat_map(Check::points).find(|said| said.point.key == key);
    let topics: Vec<Value> = lists
        .iter()
        .map(|topic| {
            let about = |found: &&StoredFound| found.topic == topic.key;
            json!({
                "key": topic.key,
                "name": topic.name,
                "about": topic.about,
                "told": security.told.iter().any(|found| found.topic == topic.key),
                "found": security.told.iter().chain(&security.touched).filter(about).collect::<Vec<_>>(),
                "points": topic.points.iter().map(|point| drawn(point, said(&point.key))).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(Some(json!({
        "topics": topics,
        "check": check.as_ref().map(|check| json!({
            "by": checker.as_ref().map(|checker| &checker.agent),
            "at": checker.as_ref().and_then(|checker| checker.finished_at.as_ref()),
            "summary": check.summary(),
            "why_not": check.failure(),
            "counts": counts,
        })),
        "wanted": counts,
        "look_at": look_at,
        "command": command,
    })))
}

/// A point as pages draw it, with what was said of it.
pub fn drawn(point: &crate::support::artifacts::StoredPoint, said: Option<&Said>) -> Value {
    json!({
        "key": point.key,
        "title": point.title,
        "detail": point.detail,
        "weight": point.weight,
        "state": said.map(|said| said.state.as_str()),
        "why": said.map(|said| &said.why),
        "fix": said.and_then(|said| said.fix.as_ref()),
        "places": said.map(|said| {
            said.places.iter().map(|place| json!({ "path": place.path, "line": place.line })).collect::<Vec<_>>()
        }),
    })
}
