//! The worker's side: ask the control plane for a job, unpack the seal it sends, run the
//! agent, the checks or the reviewers in this machine's sandbox, and send back what came
//! of it.

use std::fs;
use std::path::Path;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client::{self, PendingRequest};
use laravel::task;
use laravel::time::ToSpan;
use tollgate_core::bundle::Bundle;
use tollgate_core::hash::Digest;
use tollgate_core::patch::Patch;
use tollgate_core::sandbox::{Image, Stop};
use tollgate_core::seal::Seal;
use tollgate_core::verify::{self, Checks, RequiredCheck};

use crate::actions::reviewers::{self, Reviewed};
use crate::actions::runs::{self, Machine};
use crate::config::tollgate::Tollgate;
use crate::support::artifacts::StoredReport;
use crate::support::awake::Awake;
use crate::workers::{Assignment, Claim, JobResult, Work};

/// Does one job in `dir`, which must not exist yet and is removed afterwards. Never
/// fails: whatever goes wrong is the job's answer, so the run stops with the reason.
pub fn execute(assignment: &Assignment, seal: &[u8], dir: &Path, machine: &Machine) -> JobResult {
    let result = run(assignment, seal, dir, machine).unwrap_or_else(|error| JobResult::Failed {
        error: error.to_string(),
    });
    let _ = runs::remove(dir);
    result
}

fn run(assignment: &Assignment, seal: &[u8], dir: &Path, machine: &Machine) -> laravel::Result<JobResult> {
    runs::fresh(dir)?;
    let bundle = Bundle::from_bytes(seal)?;
    if bundle.tree_hash().to_hex() != assignment.seal {
        return Err(laravel::Error::msg("the seal sent isn't the one the job names"));
    }
    let tree = dir.join("tree");
    let manifest = bundle.unpack(&tree)?;

    match &assignment.work {
        Work::Agent(job) => {
            if let Some(before) = &job.goes_on_from {
                let seal = Seal {
                    base_commit: assignment.base_commit.clone(),
                    included: Vec::new(),
                    manifest: manifest.clone(),
                    submodules: Vec::new(),
                    dir: tree.clone(),
                };
                let changed = dir.join("changed");
                patch(&before.patch, &before.tree)?.apply(&seal, &changed)?;
                runs::remove(&tree)?;
                fs::rename(&changed, &tree)?;
            }
            let task = job.task(&machine.gateway_url())?;
            let spec = match task.spec(&tree) {
                Ok(spec) => spec,
                Err(error) => {
                    return Ok(JobResult::Failed {
                        error: runs::not_started(&error),
                    });
                }
            };
            let ran = machine.run_agent(&task, spec)?;
            let changes = Bundle::changes(&manifest, &tree)?;
            Ok(JobResult::Agent {
                ran,
                changes: STANDARD.encode(changes.to_bytes()),
            })
        }
        Work::Checks(job) => {
            let seal = Seal {
                base_commit: assignment.base_commit.clone(),
                included: Vec::new(),
                manifest,
                // The control plane, which knows them, has checked the change against them.
                submodules: Vec::new(),
                dir: tree,
            };
            let report = verify::run(
                machine.sandbox.as_ref(),
                &Image::pinned(&job.image)?,
                &seal,
                &patch(&job.patch, &job.patch_tree)?,
                &checks(&job.checks)?,
                &runs::services(&job.services)?,
                &dir.join("verify"),
                Duration::from_secs(job.timeout_seconds),
            )?;
            Ok(JobResult::Checks {
                report: StoredReport::from(&report),
            })
        }
        Work::Review(job) => {
            let seal = Seal {
                base_commit: assignment.base_commit.clone(),
                included: Vec::new(),
                manifest,
                // The control plane, which knows them, has checked the change against them.
                submodules: Vec::new(),
                dir: tree,
            };
            let patch = patch(&job.patch, &job.patch_tree)?;
            let reviewed = job
                .reviewers
                .iter()
                .map(|reviewer| {
                    match reviewers::run_one(machine, &reviewer.agent, &seal, &patch, &dir.join("review")) {
                        Ok(ran) => Reviewed {
                            id: reviewer.id,
                            ran: Some(ran),
                            failure: None,
                        },
                        Err(error) => Reviewed {
                            id: reviewer.id,
                            ran: None,
                            failure: Some(error.to_string()),
                        },
                    }
                })
                .collect();
            Ok(JobResult::Review { reviewed })
        }
    }
}

fn patch(bytes: &str, tree: &str) -> laravel::Result<Patch> {
    let bytes = STANDARD
        .decode(bytes.as_bytes())
        .map_err(|_| laravel::Error::msg("the patch is not base64"))?;
    let tree = Digest::from_hex(tree).ok_or_else(|| laravel::Error::msg("the patch tree is malformed"))?;
    Ok(Patch::new(bytes, tree))
}

fn checks(checks: &[crate::models::CheckSpec]) -> laravel::Result<Checks> {
    let required = checks
        .iter()
        .map(|check| {
            let command: Vec<&str> = check.command.iter().map(String::as_str).collect();
            RequiredCheck::new(&check.name, &command)
        })
        .collect::<tollgate_core::Result<Vec<_>>>()?;
    Ok(Checks::resolve(&[("rules", required)])?)
}

/// Asks for jobs and does them until stopped, or until there is no job when `once` is
/// set. Returns how many jobs it did. A job that goes wrong is logged and the worker asks
/// again; it stops only when the control plane no longer knows its token.
pub async fn work(once: bool) -> laravel::Result<usize> {
    let settings = runs::settings();
    let coordinator = coordinator(&settings)?;
    let pause = i64::try_from(settings.worker_poll_seconds.max(1))
        .unwrap_or(60)
        .seconds();
    let mut done = 0;
    loop {
        match next(&coordinator, &settings).await {
            Ok(Turn::Did) if once => return Ok(done + 1),
            Ok(Turn::Did) => done += 1,
            Ok(Turn::Idle) if once => return Ok(done),
            Ok(Turn::Idle) => task::sleep(pause).await,
            Ok(Turn::Unknown) => {
                return Err(laravel::Error::msg(
                    "the control plane doesn't know this worker's token: register it again with tollgate:add-worker",
                ));
            }
            Err(error) if once => return Err(error),
            Err(error) => {
                tracing::warn!(%error, "a worker job went wrong; asking again");
                task::sleep(pause).await;
            }
        }
    }
}

enum Turn {
    Did,
    Idle,
    Unknown,
}

async fn next(coordinator: &PendingRequest, settings: &Tollgate) -> laravel::Result<Turn> {
    // A job taken now could only fail, so it is left for a worker that can do it.
    if let Some(problem) = runs::docker_missing().await {
        return Err(laravel::Error::msg(format!(
            "{problem} This worker takes no job until it is there."
        )));
    }
    let stop = Stop::new();
    let machine = Machine::here(&stop)?;
    let claim = Claim {
        sandbox: machine.sandbox.name().to_string(),
    };
    let response = coordinator.post("/api/worker/claims").json(&claim).await?;
    match response.status().as_u16() {
        204 => return Ok(Turn::Idle),
        401 => return Ok(Turn::Unknown),
        _ if !response.successful() => {
            return Err(laravel::Error::msg(format!(
                "the control plane refused to hand out work: HTTP {}",
                response.status()
            )));
        }
        _ => {}
    }
    let assignment: Assignment = response.json()?;
    let job = assignment.job;
    let seal = coordinator
        .get(format!("/api/worker/jobs/{job}/seal"))
        .timeout(10.minutes())
        .await?;
    if !seal.successful() {
        return Err(laravel::Error::msg(format!(
            "the control plane refused the seal for job {job}: HTTP {}",
            seal.status()
        )));
    }
    let seal = seal.bytes().to_vec();
    let dir = settings.work_dir().join("worker").join(job.to_string());
    let working = task::spawn_blocking(move || execute(&assignment, &seal, &dir, &machine));
    let result = until_called_off(coordinator, job, &stop, working).await?;
    if stop.asked() {
        tracing::info!(job, "a person stopped the run, so this job was called off");
        return Ok(Turn::Did);
    }
    let answered = coordinator
        .post(format!("/api/worker/jobs/{job}/result"))
        .json(&result)
        .timeout(10.minutes())
        .await?;
    if !answered.successful() {
        return Err(laravel::Error::msg(format!(
            "the control plane refused the answer for job {job}: HTTP {}",
            answered.status()
        )));
    }
    Ok(Turn::Did)
}

/// How often a worker at work asks whether its job is still wanted.
const LOOK_AGAIN_SECONDS: i64 = 3;

/// Waits for `working`, and asks `stop` once the control plane says this worker no longer
/// holds `job`. Any other answer, or none, stops nothing: the job's own time limit holds.
async fn until_called_off<T>(
    coordinator: &PendingRequest,
    job: u64,
    stop: &Stop,
    working: impl Future<Output = T>,
) -> T {
    let _awake = Awake::hold();
    let mut working = std::pin::pin!(working);
    loop {
        task::select! {
            done = &mut working => return done,
            () = task::sleep(LOOK_AGAIN_SECONDS.seconds()) => {
                let asked = coordinator.get(format!("/api/worker/jobs/{job}")).await;
                if asked.is_ok_and(|answer| answer.status().as_u16() == 409) {
                    stop.ask();
                }
            }
        }
    }
}

/// The control plane, as this worker reaches it: over HTTPS, or plain HTTP to this
/// machine only, with the worker's token.
fn coordinator(settings: &Tollgate) -> laravel::Result<PendingRequest> {
    let url = settings.coordinator_url.as_deref().map(str::trim).unwrap_or_default();
    if !url.starts_with("https://") && !on_this_machine(url) {
        return Err(laravel::Error::msg(
            "TOLLGATE_COORDINATOR_URL must be the control plane's https:// address",
        ));
    }
    let token = settings
        .worker_token
        .as_ref()
        .map(|token| token.expose().trim().to_string())
        .filter(|token| !token.is_empty())
        .ok_or_else(|| laravel::Error::msg("TOLLGATE_WORKER_TOKEN is not set"))?;
    Ok(client::base_url(url.trim_end_matches('/'))
        .accept_json()
        .token(token)
        .timeout(60.seconds()))
}

/// Whether `url` is plain HTTP to this machine. The whole authority is read, so a
/// user name such as `http://127.0.0.1:80@elsewhere` doesn't pass for it.
fn on_this_machine(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()) => host,
        _ => authority,
    };
    ["127.0.0.1", "localhost", "[::1]"].contains(&host)
}
