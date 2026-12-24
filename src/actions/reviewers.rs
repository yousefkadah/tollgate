//! AI reviewers: each one reads a run's verified change in a sandbox, after the checks
//! pass and before anyone is asked to approve.
//!
//! A reviewer is one of Tollgate's agents, given a fresh copy of the sealed tree with the
//! patch applied, the ticket and the patch, its own gateway token and its own budget.
//! What it answers is kept as it came; the trust core reads it (`review::Verdict::read`)
//! whenever the run's approvals are counted, and nothing it says can do more than add to
//! what the change needs. A reviewer that can't run, fails or answers out of format gives
//! no verdict, which counts against the change, never for it.
//!
//! The agent that writes the review guide runs the same way, last, under a name no reviewer
//! can have. It explains the change and counts for nothing (`guides`).

use std::path::Path;

use laravel::model::{create, update};
use laravel::task;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tollgate_core::guide::{Guide, WRITER, guide_task};
use tollgate_core::hash::{Digest, sha256};
use tollgate_core::patch::Patch;
use tollgate_core::review::{MAX_ANSWER, Verdict, reviewer_task};
use tollgate_core::sandbox::{Exit, Stop};
use tollgate_core::seal::Seal;

use crate::actions::agents::Agent;
use crate::actions::rules::Rules;
use crate::actions::runs::{self, AgentJob, AgentRan, GatewayGrant, Machine, RunDirs};
use crate::actions::{budgets, journal, project_uses, rules};
use crate::models::{AgentRun, ModelRoute, Project, ReviewerRun, ReviewerSpec, RunMode, RunStatus, Worker};

/// What one reviewer is given, wherever it runs. Not `Debug`: it holds the reviewer's
/// gateway token.
#[derive(Clone, Serialize, Deserialize)]
pub struct ReviewerJob {
    /// The reviewer run it is for.
    pub id: u64,
    pub name: String,
    pub agent: AgentJob,
}

/// How one reviewer ended, as a worker reports it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reviewed {
    /// The reviewer run.
    pub id: u64,
    /// How it ran, if it started.
    pub ran: Option<AgentRan>,
    /// Why it didn't run, if it didn't.
    pub failure: Option<String>,
}

/// Whether the run's rules ask for any reviewer, or for a guide.
pub async fn needed(run_id: u64) -> laravel::Result<bool> {
    let run = AgentRun::find_or_fail(run_id).await?;
    let rules = rules::for_run(&run).await?;
    Ok(!rules.reviewers.is_empty() || rules.guide.is_some())
}

/// Runs every reviewer the rules ask for, and then the guide's writer, here, one after another. Reviewers never stop
/// a run; returns whether it is still running.
pub async fn review(run_id: u64) -> laravel::Result<bool> {
    if runs::is_over(run_id).await? {
        return Ok(false);
    }
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let rules = rules::for_run(&run).await?;
    if rules.reviewers.is_empty() && rules.guide.is_none() {
        return Ok(true);
    }
    if run.status != RunStatus::Running {
        return Ok(false);
    }
    let stop = Stop::new();
    let sandbox = Machine::here(&stop)?.sandbox.name().to_string();
    for job in jobs(&mut run, &rules, &sandbox).await? {
        let patch = runs::stored_patch(&run)?;
        let dirs = RunDirs::of(run.id);
        let sealed = runs::sealed(&run)?;
        let machine = Machine::here(&stop)?;
        let working = task::spawn_blocking(move || -> laravel::Result<AgentRan> {
            let seal = runs::load_seal(&dirs, &sealed)?;
            run_one(&machine, &job.agent, &seal, &patch, &dirs.review)
        });
        let ran = runs::until_over(run_id, &stop, working).await?;
        let ran = match runs::is_over(run_id).await? {
            true => Err("the run was stopped".to_string()),
            false => ran.map_err(|error| error.to_string()),
        };
        finish(&run, job.id, ran, None).await?;
    }
    Ok(AgentRun::find_or_fail(run_id).await?.status == RunStatus::Running)
}

/// Opens a reviewer run for each reviewer not reviewed yet, with its budget and gateway,
/// and returns what each is given. A reviewer that can't be given what it needs is
/// finished at once, with no verdict and the reason.
pub async fn jobs(run: &mut AgentRun, rules: &Rules, sandbox: &str) -> laravel::Result<Vec<ReviewerJob>> {
    let project = Project::find_or_fail(run.project_id).await?;
    let patch = runs::stored_patch(run)?;
    let changes = rules::stored_changes(run)?;
    let ticket = runs::task_with_notes(run);
    let related = project_uses::related(run).await?;
    let writer = rules.guide.as_ref().map(|guide| ReviewerSpec {
        name: WRITER.into(),
        agent: guide.agent.clone(),
        image: guide.image.clone(),
        command: guide.command.clone(),
        on: None,
        approvals: 1,
        role: None,
    });
    let mut jobs = Vec::new();
    for spec in rules.reviewers.iter().chain(&writer) {
        let task = match spec.name.as_str() {
            WRITER => guide_task(&ticket, &patch, &changes, &related),
            name => reviewer_task(name, &ticket, &patch, &changes),
        };
        let existing =
            ReviewerRun::first_where(ReviewerRun::agent_run_id.eq(run.id) & ReviewerRun::name.eq(&spec.name)).await?;
        let reviewer = match existing {
            Some(reviewer) if reviewer.finished_at.is_some() => continue,
            // A step cut short leaves a reviewer started and never finished.
            Some(reviewer) => {
                finish(run, reviewer.id, Err("it was interrupted".into()), None).await?;
                continue;
            }
            None => {
                create!(ReviewerRun {
                    agent_run_id: run.id,
                    name: &spec.name,
                    agent: &spec.agent,
                    tree: patch.tree().to_hex(),
                })
                .await?
            }
        };
        if let Some(refusal) = rules.sandbox_refusal(sandbox) {
            finish(run, reviewer.id, Err(refusal), None).await?;
            continue;
        }
        let Some(agent) = Agent::sandboxed(&spec.agent) else {
            finish(
                run,
                reviewer.id,
                Err(format!("Tollgate has no agent named {:?}", spec.agent)),
                None,
            )
            .await?;
            continue;
        };
        let gateway = match budgets::route_and_reserve(&project, run.requested_by_id, rules, agent.provider()).await {
            Ok(Some(reservation)) => {
                let mut reviewer = reviewer.clone();
                update!(reviewer {
                    route: Some(reservation.route.clone()),
                    budget_month: reservation.month.clone(),
                    plan_token_limit: reservation
                        .plan_tokens
                        .map(|limit| i64::try_from(limit).unwrap_or(i64::MAX)),
                    budget_reserved_cents: i64::try_from(reservation.cents).unwrap_or(i64::MAX),
                })
                .await?;
                Some(open_gateway(run, &mut reviewer, &project, &reservation.route).await?)
            }
            Ok(None) => None,
            Err(error) => {
                finish(run, reviewer.id, Err(error.to_string()), None).await?;
                continue;
            }
        };
        jobs.push(ReviewerJob {
            id: reviewer.id,
            name: spec.name.clone(),
            agent: AgentJob {
                agent: spec.agent.clone(),
                image: spec.image.clone().unwrap_or_else(|| run.image_in(&project).to_string()),
                command: spec.command.clone(),
                ticket: task,
                mode: RunMode::Analyze,
                read_only: Vec::new(),
                timeout_seconds: runs::settings().agent_timeout_seconds,
                gateway,
                services: Vec::new(),
                goes_on_from: None,
            },
        });
    }
    Ok(jobs)
}

/// Runs one reviewer on a fresh copy of `seal` with `patch` applied, in `dir`, which is
/// removed afterwards. Nothing it changes is kept.
pub fn run_one(machine: &Machine, job: &AgentJob, seal: &Seal, patch: &Patch, dir: &Path) -> laravel::Result<AgentRan> {
    runs::remove(dir)?;
    patch.apply(seal, dir)?;
    let ran = (|| {
        let task = job.task(&machine.gateway_url())?;
        let mut spec = task
            .spec(dir)
            .map_err(|error| laravel::Error::msg(runs::not_started(&error)))?;
        spec.discard_changes = true;
        machine.run_agent(&task, spec)
    })();
    runs::remove(dir)?;
    ran
}

/// Records how a reviewer ended and settles its budget, so its token stops working.
/// `worker` is where it ran, if not here.
pub async fn finish(
    run: &AgentRun,
    reviewer_id: u64,
    ran: Result<AgentRan, String>,
    worker: Option<&Worker>,
) -> laravel::Result<()> {
    let mut reviewer = ReviewerRun::find_or_fail(reviewer_id).await?;
    budgets::settle_reviewer(run, &reviewer).await?;
    let (answer, failure, ran) = match ran {
        Ok(ran) => {
            let failure = match ran.exit() {
                Some(Exit::Code(0)) => ran.failure.as_deref().map(|failure| {
                    let why = failure.strip_prefix("The agent failed: ").unwrap_or(failure);
                    format!("it failed: {why}")
                }),
                Some(exit) => Some(format!("it {}", runs::exit_text(exit))),
                None => Some("its exit status is malformed".into()),
            };
            (ran.answer.clone(), failure, Some(ran))
        }
        Err(failure) => (None, Some(failure), None),
    };
    let (answer, failure) = match answer {
        Some(answer) if answer.len() > MAX_ANSWER => (
            None,
            Some(failure.unwrap_or_else(|| format!("its answer is longer than {} KiB", MAX_ANSWER / 1024))),
        ),
        answer => (answer, failure),
    };
    let failure = failure.map(|failure| failure.chars().take(500).collect::<String>());
    update!(reviewer {
        answer: answer.clone(),
        failure: failure.clone(),
        sandbox: ran.as_ref().map(|ran| ran.sandbox.clone()),
        exit: ran.as_ref().map(|ran| ran.exit.clone()),
        duration_ms: ran
            .as_ref()
            .map(|ran| i64::try_from(ran.duration_ms).unwrap_or(i64::MAX)),
        finished_at: Some(laravel::now()),
    })
    .await?;

    let hash = answer.as_deref().map(|answer| sha256(answer.as_bytes()).to_hex());
    let (kind, mut entry) = if reviewer.name == WRITER {
        let read = guide_of(&reviewer);
        let entry = json!({ "agent": reviewer.agent, "no_guide": read.err(), "answer": hash });
        ("guided", entry)
    } else {
        let verdict = Verdict::read(
            &reviewer.name,
            tree_of(&reviewer)?,
            answer.as_deref(),
            failure.as_deref(),
        );
        let entry = json!({
            "reviewer": reviewer.name,
            "agent": reviewer.agent,
            "verdict": verdict.hash().to_hex(),
            "findings": verdict.findings().len(),
            "no_verdict": verdict.failure(),
            "answer": hash,
        });
        ("reviewed", entry)
    };
    if let Some(ran) = &ran {
        entry["sandbox"] = json!(ran.sandbox);
        entry["exit"] = json!(ran.exit);
        entry["duration_ms"] = json!(ran.duration_ms);
    }
    if let Some(worker) = worker {
        entry["worker"] = json!(worker.name);
        entry["location"] = json!(worker.location);
    }
    journal::record(run, kind, entry).await?;
    Ok(())
}

/// The guide a finished writer's answer holds, or why there is none.
pub fn guide_of(writer: &ReviewerRun) -> Result<Guide, String> {
    match (&writer.failure, &writer.answer) {
        (Some(failure), _) => Err(failure.clone()),
        (None, None) => Err("it gave no answer".into()),
        (None, Some(answer)) => Guide::read(answer),
    }
}

/// The verdict of every reviewer of `run` that finished, as the trust core reads the
/// answers kept for them. One that never finished has none: the core counts it as no
/// verdict.
pub async fn verdicts(run: &AgentRun) -> laravel::Result<Vec<Verdict>> {
    let finished = ReviewerRun::query()
        .filter(
            ReviewerRun::agent_run_id.eq(run.id)
                & ReviewerRun::name.ne(WRITER)
                & ReviewerRun::finished_at.is_not_null(),
        )
        .order_by(ReviewerRun::id.asc())
        .get()
        .await?;
    finished
        .iter()
        .map(|reviewer| {
            Ok(Verdict::read(
                &reviewer.name,
                tree_of(reviewer)?,
                reviewer.answer.as_deref(),
                reviewer.failure.as_deref(),
            ))
        })
        .collect()
}

fn tree_of(reviewer: &ReviewerRun) -> laravel::Result<Digest> {
    Digest::from_hex(&reviewer.tree).ok_or_else(|| laravel::Error::msg("a reviewer's tree hash is malformed"))
}

/// Opens the model gateway for one reviewer: a token that works only until it is
/// settled, and only for its route.
async fn open_gateway(
    run: &AgentRun,
    reviewer: &mut ReviewerRun,
    project: &Project,
    route_name: &str,
) -> laravel::Result<GatewayGrant> {
    let route = ModelRoute::first_where(
        ModelRoute::organization_id.eq(project.organization_id)
            & ModelRoute::name.eq(route_name)
            & ModelRoute::in_force.eq(true),
    )
    .await?
    .ok_or_else(|| laravel::Error::msg(format!("the model route {route_name:?} no longer exists")))?;
    let token = format!("tgw_{}", laravel::str::random(40));
    update!(reviewer {
        gateway_token_hash: Some(sha256(token.as_bytes()).to_hex())
    })
    .await?;
    journal::record(
        run,
        "gateway.opened",
        json!({ "reviewer": reviewer.name, "route": route.name, "model": route.model }),
    )
    .await?;
    Ok(GatewayGrant {
        provider: route.provider,
        model: route.model,
        token,
    })
}
