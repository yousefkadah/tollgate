//! The control plane's side: queueing a run's agent, checks and reviewers as jobs,
//! handing each to a worker allowed to take it, and taking back only what the trust core
//! can check.

use std::fs;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::model::{create, update};
use laravel::task;
use laravel::time::{Span, ToSpan};
use laravel::workflow;
use serde_json::json;
use tollgate_core::bundle::Bundle;
use tollgate_core::hash::sha256;
use tollgate_core::rules::DataClass;
use tollgate_core::verify::Report;

use crate::actions::reviewers;
use crate::actions::runs::{self, AgentRan, RunDirs};
use crate::actions::{budgets, journal, notifications, rules, teams};
use crate::models::{
    AgentRun, CheckSpec, JobKind, JobStatus, Organization, Project, ReviewerRun, RunStatus, ServiceSpec, Worker,
    WorkerJob, WorkerLocation,
};
use crate::support::artifacts::StoredReport;
use crate::workers::{Assignment, ChecksJob, JobDone, JobResult, ReviewJob, Work, finished};

/// Where an agent job's changes wait between the worker's answer and the run's next step.
const CHANGES: &str = "changes.bundle";

/// Registers a worker and returns it with its token, which is shown once and never
/// stored.
pub async fn register(
    organization: &Organization,
    name: &str,
    location: WorkerLocation,
    max_data_class: DataClass,
) -> laravel::Result<(Worker, String)> {
    let token = format!("tgk_{}", laravel::str::random(40));
    let worker = create!(Worker {
        organization_id: organization.id,
        name,
        location,
        max_data_class: max_data_class.as_str(),
        token_hash: sha256(token.as_bytes()).to_hex(),
    })
    .await?;
    Ok((worker, token))
}

/// The worker a token belongs to, if any.
pub async fn authenticate(token: &str) -> laravel::Result<Option<Worker>> {
    Worker::first_where(Worker::token_hash.eq(sha256(token.as_bytes()).to_hex())).await
}

/// Refuses a run no registered worker could ever take, before it starts.
pub async fn require_worker(project: &Project) -> laravel::Result<()> {
    let class = data_class(project);
    let workers = Worker::query()
        .filter(Worker::organization_id.eq(project.organization_id))
        .get()
        .await?;
    if !workers.iter().any(|worker| worker.may_see(class)) {
        return Err(laravel::abort_with(
            422,
            format!(
                "No worker may see {class} code, so no worker could run this. Register one with tollgate:add-worker."
            ),
        ));
    }
    Ok(())
}

/// The days a run waits for the person who started it to run its agent.
pub const PERSON_DAYS: i64 = 7;

/// How long a run waits for its job of `kind` before it stops: the time a worker may
/// take to pick it up, plus the time it may run, plus a minute to answer. A person has
/// [`PERSON_DAYS`].
pub fn patience(kind: JobKind) -> Span {
    let settings = runs::settings();
    let running = match kind {
        JobKind::Person => return (PERSON_DAYS * 24).hours(),
        JobKind::Agent => settings.agent_timeout_seconds,
        JobKind::Checks => settings.check_timeout_seconds,
        JobKind::Review => {
            let most = u64::try_from(tollgate_core::review::MAX_REVIEWERS).unwrap_or(u64::MAX);
            settings.agent_timeout_seconds.saturating_mul(most)
        }
    };
    let seconds = settings.worker_wait_seconds.saturating_add(running).saturating_add(60);
    i64::try_from(seconds).unwrap_or(i64::MAX).seconds()
}

/// Queues the run's job of `kind` and returns its ID.
pub async fn queue(run_id: u64, kind: JobKind) -> laravel::Result<u64> {
    let run = AgentRun::find_or_fail(run_id).await?;
    let existing = WorkerJob::first_where(WorkerJob::agent_run_id.eq(run_id) & WorkerJob::kind.eq(kind)).await?;
    if let Some(job) = existing {
        return Ok(job.id);
    }
    let project = Project::find_or_fail(run.project_id).await?;
    let job = create!(WorkerJob {
        agent_run_id: run_id,
        organization_id: project.organization_id,
        kind,
        status: JobStatus::Queued,
    })
    .await?;
    journal::record(&run, "job.queued", json!({ "job": job.id, "kind": kind })).await?;
    if kind == JobKind::Person
        && let Some(whole) = first_wanted(run).await?
    {
        notifications::person_wanted(&whole).await;
    }
    Ok(job.id)
}

/// The run whose person hears that `run` waits for them. The parts of one task wait together,
/// so only the first of them counts, and none if there was a lead before them.
async fn first_wanted(run: AgentRun) -> laravel::Result<Option<AgentRun>> {
    let Some(team) = run.team_run_id else {
        return Ok(Some(run));
    };
    let whole = AgentRun::find_or_fail(team).await?;
    let first = !whole.team && teams::parts(team).await?.len() == 1;
    Ok(first.then_some(whole))
}

/// Hands `worker` the oldest job it may take, if there is one. It may take a job only
/// for its organization, for code no more sensitive than its limit, in a sandbox the
/// run's rules accept, and never the checks or the reviewers of a run whose agent it ran.
pub async fn claim(worker: &Worker, sandbox: &str) -> laravel::Result<Option<Assignment>> {
    let mut worker = worker.clone();
    update!(worker {
        sandbox: Some(sandbox.to_string()),
        last_seen_at: Some(laravel::now()),
    })
    .await?;
    let queued = WorkerJob::query()
        .filter(
            WorkerJob::organization_id.eq(worker.organization_id)
                & WorkerJob::status.eq(JobStatus::Queued)
                & WorkerJob::kind.ne(JobKind::Person),
        )
        .order_by(WorkerJob::id.asc())
        .limit(100)
        .get()
        .await?;

    for job in queued {
        let run = AgentRun::find_or_fail(job.agent_run_id).await?;
        if !may_take(&worker, sandbox, &job, &run).await? {
            continue;
        }
        let taken =
            update!(WorkerJob::query().filter(WorkerJob::id.eq(job.id) & WorkerJob::status.eq(JobStatus::Queued)) {
                status: JobStatus::Claimed,
                worker_id: Some(worker.id),
                sandbox: Some(sandbox.to_string()),
                claimed_at: Some(laravel::now()),
            })
            .await?;
        if taken == 0 {
            continue;
        }
        // Two workers may each have counted on the other to stay free for a team's checks.
        if many_hands(&run) && !may_take(&worker, sandbox, &job, &run).await? {
            let mine = WorkerJob::query().filter(
                WorkerJob::id.eq(job.id)
                    & WorkerJob::status.eq(JobStatus::Claimed)
                    & WorkerJob::worker_id.eq(worker.id),
            );
            update!(mine {
                status: JobStatus::Queued,
                worker_id: None,
                sandbox: None,
                claimed_at: None,
            })
            .await?;
            continue;
        }
        journal::record(
            &run,
            "job.claimed",
            json!({
                "job": job.id,
                "kind": job.kind,
                "worker": worker.name,
                "location": worker.location,
                "sandbox": sandbox,
            }),
        )
        .await?;
        return Ok(Some(assign(&job, run, sandbox).await?));
    }
    Ok(None)
}

/// Whether several agents have a hand in the change `run` works on.
fn many_hands(run: &AgentRun) -> bool {
    run.has_parts() || run.is_part() || run.carries_on
}

async fn may_take(worker: &Worker, sandbox: &str, job: &WorkerJob, run: &AgentRun) -> laravel::Result<bool> {
    // Tests are tried once whoever wrote them is done.
    let tries_tests = run.is_part() && job.kind == JobKind::Checks && run.status == RunStatus::Completed;
    if run.status != RunStatus::Running && !tries_tests {
        return Ok(false);
    }
    // A part made while its team was being stopped is ended a moment after it.
    if let Some(team) = run.team_run_id
        && AgentRun::find_or_fail(team).await?.status != RunStatus::Running
    {
        return Ok(false);
    }
    let project = Project::find_or_fail(run.project_id).await?;
    if !worker.may_see(data_class(&project)) {
        return Ok(false);
    }
    if rules::for_run(run).await?.sandbox_refusal(sandbox).is_some() {
        return Ok(false);
    }
    let checks = matches!(job.kind, JobKind::Checks | JobKind::Review);
    if !checks && !many_hands(run) {
        return Ok(true);
    }
    let agents = WorkerJob::query()
        .filter(
            WorkerJob::agent_run_id.is_in(teams::makers(run).await?)
                & WorkerJob::kind.is_in([JobKind::Agent, JobKind::Person]),
        )
        .get()
        .await?;
    let made = |worker: u64| agents.iter().any(|agent| agent.worker_id == Some(worker));
    if checks {
        return Ok(!agents.is_empty() && !made(worker.id));
    }
    // A team could use up every worker, and none would be left to check what it made.
    let class = data_class(&project);
    let others = Worker::query()
        .filter(Worker::organization_id.eq(worker.organization_id) & Worker::id.ne(worker.id))
        .get()
        .await?;
    Ok(others.iter().any(|other| other.may_see(class) && !made(other.id)))
}

async fn assign(job: &WorkerJob, mut run: AgentRun, sandbox: &str) -> laravel::Result<Assignment> {
    let sealed = runs::sealed(&run)?;
    let work = match job.kind {
        JobKind::Person => return Err(laravel::Error::msg("a person runs this agent, never a worker")),
        JobKind::Agent => {
            let rules = rules::for_run(&run).await?;
            let read_only = teams::read_only(&run, &rules, RunDirs::of(run.id).sealed).await?;
            let job = runs::agent_job(&mut run, read_only)
                .await?
                .ok_or_else(|| laravel::Error::msg("the run names an agent Tollgate doesn't have"))?;
            Work::Agent(job)
        }
        JobKind::Checks => {
            let project = Project::find_or_fail(run.project_id).await?;
            let rules = rules::for_run(&run).await?;
            let patch = runs::stored_patch(&run)?;
            Work::Checks(ChecksJob {
                image: run.image_in(&project).to_string(),
                checks: rules
                    .checks
                    .iter()
                    .map(|check| CheckSpec {
                        name: check.name.clone(),
                        command: check.command.clone(),
                    })
                    .collect(),
                timeout_seconds: runs::settings().check_timeout_seconds,
                patch: STANDARD.encode(patch.bytes()),
                patch_tree: patch.tree().to_hex(),
                services: ServiceSpec::of(&rules.services),
            })
        }
        JobKind::Review => {
            let rules = rules::for_run(&run).await?;
            let reviewers = reviewers::jobs(&mut run, &rules, sandbox).await?;
            let patch = runs::stored_patch(&run)?;
            Work::Review(ReviewJob {
                patch: STANDARD.encode(patch.bytes()),
                patch_tree: patch.tree().to_hex(),
                reviewers,
            })
        }
    };
    Ok(Assignment {
        job: job.id,
        run: run.id,
        base_commit: sealed.base_commit,
        seal: sealed.hash,
        work,
    })
}

/// The sealed tree for a job `worker` holds, as a bundle. Read from the control plane's
/// own seal, which must still have its recorded hash.
pub async fn seal(worker: &Worker, job: &WorkerJob) -> laravel::Result<Vec<u8>> {
    held_by(worker, job)?;
    let run = AgentRun::find_or_fail(job.agent_run_id).await?;
    let sealed = runs::sealed(&run)?;
    // A part whose tests are tried is done and left nothing here. It started from the source
    // its team still has.
    let dirs = RunDirs::of(match (job.kind, run.team_run_id) {
        (JobKind::Checks, Some(team)) => team,
        _ => run.id,
    });
    task::spawn_blocking(move || -> laravel::Result<Vec<u8>> {
        let seal = runs::load_seal(&dirs, &sealed)?;
        let bundle = Bundle::tree(&seal.dir)?;
        if bundle.tree_hash() != seal.tree_hash() {
            return Err(laravel::Error::msg("the seal changed while it was bundled"));
        }
        Ok(bundle.to_bytes())
    })
    .await?
}

/// Takes a worker's answer for a job it holds and wakes the run. Only stores it: the
/// run's next step decides what it is worth.
pub async fn accept(worker: &Worker, job: &WorkerJob, result: JobResult) -> laravel::Result<()> {
    held_by(worker, job)?;
    let run = AgentRun::find_or_fail(job.agent_run_id).await?;
    let stored = match (job.kind, result) {
        (JobKind::Agent, JobResult::Agent { ran, changes }) => {
            let bytes = STANDARD
                .decode(changes.as_bytes())
                .map_err(|_| laravel::abort_with(422, "The changes are not base64."))?;
            let path = RunDirs::of(run.id).root.join(CHANGES);
            task::spawn_blocking(move || fs::write(path, bytes)).await??;
            json!({ "ran": ran })
        }
        (JobKind::Checks, JobResult::Checks { report }) => json!({ "report": report }),
        (JobKind::Review, JobResult::Review { reviewed }) => json!({ "reviewed": reviewed }),
        (_, JobResult::Failed { error }) => json!({ "error": error.chars().take(500).collect::<String>() }),
        _ => return Err(laravel::abort_with(422, "That is not an answer to this kind of job.")),
    };
    let answered = update!(WorkerJob::query().filter(
        WorkerJob::id.eq(job.id) & WorkerJob::status.eq(JobStatus::Claimed) & WorkerJob::worker_id.eq(worker.id)
    ) {
        status: JobStatus::Done,
        result: Some(laravel::db::Json(stored)),
        finished_at: Some(laravel::now()),
    })
    .await?;
    if answered == 0 {
        return Err(not_held());
    }
    match job.kind {
        // The agent or reviewers are done, so their gateway tokens stop working now.
        JobKind::Agent => budgets::settle(&run).await?,
        JobKind::Review => budgets::settle_reviewers(&run).await?,
        JobKind::Checks | JobKind::Person => {}
    }
    wake(&run, job).await
}

/// Tells the workflow that waits for `job`, which is done. The parts of a team have none of
/// their own: the team's waits for all of them.
async fn wake(run: &AgentRun, job: &WorkerJob) -> laravel::Result<()> {
    let token = match run.team_run_id {
        Some(team) => teams::parts_token(team),
        None => finished(run.id, job.kind),
    };
    workflow::resume(token, JobDone { job: job.id }).await.map(drop)
}

/// The job that waits for the person who started `run` to run its agent, if it still does.
pub async fn persons_job(run: &AgentRun) -> laravel::Result<Option<WorkerJob>> {
    if run.status != RunStatus::Running {
        return Ok(None);
    }
    WorkerJob::first_where(
        WorkerJob::agent_run_id.eq(run.id)
            & WorkerJob::kind.eq(JobKind::Person)
            & WorkerJob::status.is_in([JobStatus::Queued, JobStatus::Claimed]),
    )
    .await
}

/// Takes what a person made of a run on their own computer. Like [`accept`], it only stores
/// it. The run waits until [`go_on`].
pub async fn accept_from_person(
    run: &AgentRun,
    job: &WorkerJob,
    ran: AgentRan,
    changes: Vec<u8>,
) -> laravel::Result<()> {
    let path = RunDirs::of(run.id).root.join(CHANGES);
    task::spawn_blocking(move || fs::write(path, changes)).await??;
    let answered = update!(WorkerJob::query().filter(
        WorkerJob::id.eq(job.id)
            & WorkerJob::kind.eq(JobKind::Person)
            & WorkerJob::status.is_in([JobStatus::Queued, JobStatus::Claimed])
    ) {
        status: JobStatus::Done,
        result: Some(laravel::db::Json(json!({ "ran": ran }))),
        finished_at: Some(laravel::now()),
    })
    .await?;
    if answered == 0 {
        return Err(laravel::abort_with(409, "This run is no longer waiting for you."));
    }
    Ok(())
}

/// Goes on with the run of the job `job_id`, whose person handed their change over.
pub async fn go_on(job_id: u64) -> laravel::Result<()> {
    let job = WorkerJob::find_or_fail(job_id).await?;
    if job.kind != JobKind::Person || job.status != JobStatus::Done {
        return Err(laravel::abort_with(409, "Nobody handed a change over for this job."));
    }
    wake(&AgentRun::find_or_fail(job.agent_run_id).await?, &job).await
}

/// After the agent job: stops the run if no worker finished it in time or the worker
/// failed, and otherwise rebuilds the agent's work tree from the control plane's own
/// seal and the worker's changes, for the scope check. Returns whether the run goes on.
pub async fn finish_agent(run_id: u64, job_id: u64) -> laravel::Result<bool> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let job = close(job_id).await?;
    budgets::settle(&run).await?;
    if run.status != RunStatus::Running {
        return Ok(false);
    }
    let worker = match job.worker_id {
        Some(id) => Worker::find(id).await?,
        None => None,
    };
    let answer = match answer(&mut run, &job, "run this run's agent").await? {
        Some(answer) => answer,
        None => return Ok(false),
    };
    let Some(ran) = answer
        .get("ran")
        .and_then(|ran| serde_json::from_value::<AgentRan>(ran.clone()).ok())
    else {
        return refuse(&mut run, "The worker's answer about the agent is malformed.").await;
    };
    if ran.exit().is_none() {
        return refuse(&mut run, "The worker's answer about the agent is malformed.").await;
    }
    if Some(&ran.sandbox) != job.sandbox.as_ref() {
        return refuse(
            &mut run,
            "The worker ran the agent in another sandbox than it said it had.",
        )
        .await;
    }

    let dirs = RunDirs::of(run_id);
    let sealed = runs::sealed(&run)?;
    let applied = task::spawn_blocking(move || -> laravel::Result<Result<(), String>> {
        let seal = runs::load_seal(&dirs, &sealed)?;
        let path = dirs.root.join(CHANGES);
        let bytes = fs::read(&path).unwrap_or_default();
        let _ = fs::remove_file(&path);
        runs::remove(&dirs.work)?;
        Ok(Bundle::from_bytes(&bytes)
            .and_then(|bundle| bundle.apply(&seal, &dirs.work))
            .map(|_| ())
            .map_err(|error| error.to_string()))
    })
    .await??;
    if let Err(error) = applied {
        let whose = if job.kind == JobKind::Person {
            "The changes"
        } else {
            "The worker's changes"
        };
        return refuse(&mut run, &format!("{whose} were refused: {error}.")).await;
    }
    runs::agent_finished(&mut run, &ran, worker.as_ref()).await
}

/// After the checks job: stops the run if no worker finished it in time or the worker
/// failed, and otherwise records the worker's report, which counts only if it answers
/// the run's required checks. Returns whether the run goes on.
pub async fn finish_checks(run_id: u64, job_id: u64) -> laravel::Result<bool> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let job = close(job_id).await?;
    if run.status != RunStatus::Running {
        return Ok(false);
    }
    let answer = match answer(&mut run, &job, "run this run's checks").await? {
        Some(answer) => answer,
        None => return Ok(false),
    };
    match report_in(&answer, &job) {
        Ok(report) => runs::record_report(run_id, &report).await,
        Err(why) => refuse(&mut run, why).await,
    }
}

fn report_in(answer: &serde_json::Value, job: &WorkerJob) -> Result<Report, &'static str> {
    let report = answer
        .get("report")
        .and_then(|report| serde_json::from_value::<StoredReport>(report.clone()).ok())
        .and_then(|stored| Report::try_from(&stored).ok())
        .ok_or("The worker's verification report is malformed.")?;
    match Some(&report.sandbox) == job.sandbox.as_ref() {
        true => Ok(report),
        false => Err("The worker ran the checks in another sandbox than it said it had."),
    }
}

/// After the job that tries a team's tests without their code: the worker's report, or why
/// there is none to use. It stops nothing.
pub async fn finish_trial(job_id: u64) -> laravel::Result<Result<Report, String>> {
    let job = close(job_id).await?;
    if job.status == JobStatus::Expired {
        return Ok(Err("no worker was free to try them in time".into()));
    }
    let answer = job.result.as_ref().map(|result| result.0.clone()).unwrap_or_default();
    if let Some(error) = answer.get("error").and_then(|error| error.as_str()) {
        return Ok(Err(format!("the worker could not run the checks: {error}")));
    }
    Ok(report_in(&answer, &job).map_err(Into::into))
}

/// After the review job: records each reviewer the worker ran, in the sandbox it said it
/// had. A reviewer it didn't run, or that nobody ran in time, gives no verdict, which
/// counts against the change; reviewers never stop the run. Returns whether it is still
/// running.
pub async fn finish_review(run_id: u64, job_id: u64) -> laravel::Result<bool> {
    let run = AgentRun::find_or_fail(run_id).await?;
    let job = close(job_id).await?;
    if run.status != RunStatus::Running {
        budgets::settle_reviewers(&run).await?;
        return Ok(false);
    }
    let worker = match job.worker_id {
        Some(id) => Worker::find(id).await?,
        None => None,
    };
    let answer = job.result.as_ref().map(|result| result.0.clone()).unwrap_or_default();
    let reviewed: Vec<reviewers::Reviewed> = answer
        .get("reviewed")
        .and_then(|reviewed| serde_json::from_value(reviewed.clone()).ok())
        .unwrap_or_default();
    let missing = if job.status == JobStatus::Expired {
        journal::record(&run, "job.expired", json!({ "job": job.id, "kind": job.kind })).await?;
        "no worker reviewed the change in time".to_string()
    } else if let Some(error) = answer.get("error").and_then(|error| error.as_str()) {
        format!("the worker could not run it: {error}")
    } else {
        "the worker didn't say how it went".to_string()
    };

    let open = ReviewerRun::query()
        .filter(ReviewerRun::agent_run_id.eq(run.id) & ReviewerRun::finished_at.is_null())
        .order_by(ReviewerRun::id.asc())
        .get()
        .await?;
    for reviewer in open {
        let ran = match reviewed.iter().find(|r| r.id == reviewer.id) {
            Some(reviewers::Reviewed { ran: Some(ran), .. }) if Some(&ran.sandbox) != job.sandbox.as_ref() => {
                Err("the worker ran it in another sandbox than it said it had".to_string())
            }
            Some(reviewers::Reviewed { ran: Some(ran), .. }) => Ok(ran.clone()),
            Some(reviewers::Reviewed {
                failure: Some(failure), ..
            }) => Err(failure.clone()),
            _ => Err(missing.clone()),
        };
        reviewers::finish(&run, reviewer.id, ran, worker.as_ref()).await?;
    }
    Ok(true)
}

/// Marks a job that never got an answer as expired, and returns it as it now stands.
async fn close(job_id: u64) -> laravel::Result<WorkerJob> {
    update!(WorkerJob::query().filter(
        WorkerJob::id.eq(job_id) & WorkerJob::status.is_in([JobStatus::Queued, JobStatus::Claimed])
    ) {
        status: JobStatus::Expired,
        finished_at: Some(laravel::now()),
    })
    .await?;
    WorkerJob::find_or_fail(job_id).await
}

/// Calls off the jobs of a run that a person stopped, so no worker takes one, and one at
/// work is told so when it asks.
pub async fn call_off(run: &AgentRun) -> laravel::Result<()> {
    update!(WorkerJob::query().filter(
        WorkerJob::agent_run_id.eq(run.id) & WorkerJob::status.is_in([JobStatus::Queued, JobStatus::Claimed])
    ) {
        status: JobStatus::Expired,
        finished_at: Some(laravel::now()),
    })
    .await?;
    Ok(())
}

/// Refuses unless `worker` still holds `job`: it was called off, or someone else's.
pub fn still_held(worker: &Worker, job: &WorkerJob) -> laravel::Result<()> {
    held_by(worker, job)
}

/// The worker's stored answer, or `None` with the run stopped if there is none to use.
async fn answer(run: &mut AgentRun, job: &WorkerJob, task: &str) -> laravel::Result<Option<serde_json::Value>> {
    if job.status == JobStatus::Expired {
        journal::record(run, "job.expired", json!({ "job": job.id, "kind": job.kind })).await?;
        if job.kind == JobKind::Person {
            let failure = format!("Claude Code handed nothing back within {PERSON_DAYS} days.");
            runs::end(run, RunStatus::Failed, &failure).await?;
            return Ok(None);
        }
        let failure = format!(
            "No worker could {task} in time. A worker takes a job only for code no more sensitive than its limit, in a sandbox the rules accept, and never the checks of a run whose agent it ran.{}",
            match many_hands(run) {
                true => " For a team, one worker is kept free for the checks, so it takes at least two.",
                false => "",
            }
        );
        runs::end(run, RunStatus::Failed, &failure).await?;
        return Ok(None);
    }
    let answer = job.result.as_ref().map(|result| result.0.clone()).unwrap_or_default();
    if let Some(error) = answer.get("error").and_then(|error| error.as_str()) {
        let failure = format!("The worker could not {task}: {error}");
        runs::end(run, RunStatus::Failed, &failure).await?;
        return Ok(None);
    }
    Ok(Some(answer))
}

async fn refuse(run: &mut AgentRun, failure: &str) -> laravel::Result<bool> {
    runs::end(run, RunStatus::Failed, failure).await?;
    Ok(false)
}

fn held_by(worker: &Worker, job: &WorkerJob) -> laravel::Result<()> {
    if job.worker_id != Some(worker.id) || job.status != JobStatus::Claimed {
        return Err(not_held());
    }
    Ok(())
}

fn not_held() -> laravel::Error {
    laravel::abort_with(
        409,
        "This worker doesn't hold this job, or it is no longer waiting for an answer.",
    )
}

/// A project's data class. An unreadable one counts as the most sensitive.
fn data_class(project: &Project) -> DataClass {
    DataClass::parse(&project.data_class).unwrap_or(DataClass::Restricted)
}
