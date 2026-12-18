//! The stages of an agent run. The run workflow calls one per step; each reloads the
//! run from the database and every artifact from disk, because steps may run on
//! different workers, and every trust decision is the core's.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel::model::{create, update};
use laravel::task;
use laravel::validation::invalid;
use laravel::workflow::{self, Token};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tollgate_core::candidate::{Approval as Grant, ApprovalPolicy, Candidate};
use tollgate_core::hash::sha256;
use tollgate_core::patch::Patch;
use tollgate_core::sandbox::{DockerSandbox, Exit, Image, LocalSandbox, Outcome, RunSpec, Sandbox};
use tollgate_core::scope;
use tollgate_core::seal::Seal;
use tollgate_core::tree::Manifest;
use tollgate_core::verify::{self, Findings, Report};

use crate::actions::{journal, rules};
use crate::config::tollgate::Tollgate;
use crate::models::{AgentRun, Approval, CodeHost, Project, RunMode, RunStatus, User};
use crate::support::artifacts::{StoredChange, StoredReport, digest};
use crate::workflows::RunAgent;

/// Where a run keeps its files while it is in flight. All of it is removed when the
/// run ends; only the delivered patch is kept.
pub struct RunDirs {
    pub root: PathBuf,
    pub sealed: PathBuf,
    pub work: PathBuf,
    pub scratch: PathBuf,
    pub verify: PathBuf,
    pub delivery: PathBuf,
}

impl RunDirs {
    pub fn of(run_id: u64) -> RunDirs {
        let root = settings().work_dir().join("runs").join(run_id.to_string());
        RunDirs {
            sealed: root.join("sealed"),
            work: root.join("work"),
            scratch: root.join("scratch"),
            verify: root.join("verify"),
            delivery: root.join("delivery"),
            root,
        }
    }

    /// The delivered patch for a run.
    pub fn delivered_patch(run_id: u64) -> PathBuf {
        settings().work_dir().join("deliveries").join(format!("{run_id}.patch"))
    }
}

/// What the approval page sends the waiting workflow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ApprovalGranted {
    pub approval_id: u64,
}

/// The token a run waits on. It names the exact candidate, so an approval page left
/// open on an older candidate can never resume the run.
pub fn approval_token(run_id: u64, candidate: &str) -> Token<ApprovalGranted> {
    Token::new(format!("agent-runs.{run_id}.approval.{candidate}"))
}

pub struct NewRun {
    pub ticket: String,
    pub mode: RunMode,
    pub agent: String,
    pub base_ref: Option<String>,
}

/// Records a run under the rules in force now and starts its workflow. Callers authorize.
pub async fn submit(project: &Project, requester: &User, new: NewRun) -> laravel::Result<AgentRun> {
    let levels = rules::in_force(project).await?;
    let rules = rules::combine(&levels)?;
    if !rules.allows_agent(&new.agent) {
        return Err(laravel::abort_with(
            422,
            format!("The rules do not allow the agent {:?}.", new.agent),
        ));
    }
    if new.mode.core().verifies() && rules.checks.is_empty() {
        return Err(laravel::abort_with(
            422,
            "No required checks are configured, so this change could never be verified.",
        ));
    }

    let rule_version_ids: Vec<u64> = levels.iter().map(|(_, version)| version.id).collect();
    let base_ref = new.base_ref.unwrap_or_else(|| project.default_branch.clone());
    let mut run = create!(AgentRun {
        project_id: project.id,
        requested_by_id: requester.id,
        ticket: new.ticket,
        mode: new.mode,
        status: RunStatus::Queued,
        rule_version_ids,
        agent: new.agent,
        base_ref,
    })
    .await?;

    journal::record(
        &run,
        "run.submitted",
        json!({
            "requested_by": requester_identity(&run),
            "mode": run.mode,
            "agent": run.agent,
            "base_ref": run.base_ref,
            "rule_versions": run.rule_version_ids.0,
            "rules": rules.fingerprint.to_hex(),
        }),
    )
    .await?;

    let workflow_run_id = RunAgent {
        agent_run_id: run.id,
        mode: run.mode,
    }
    .start()
    .await?;
    update!(run {
        workflow_run_id: workflow_run_id
    })
    .await?;

    Ok(run)
}

/// Seals the base commit: the exact source the agent and the checks will see.
pub async fn seal(run_id: u64) -> laravel::Result<()> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let project = Project::find_or_fail(run.project_id).await?;
    if project.code_host != CodeHost::Local {
        return Err(workflow::fatal(laravel::Error::msg(
            "Fetching from a code host is not available yet; use a local repository.",
        )));
    }
    update!(run {
        status: RunStatus::Running
    })
    .await?;

    let dirs = RunDirs::of(run_id);
    let repo = PathBuf::from(&project.repo);
    let base = run.base_ref.clone();
    let sealed = dirs.sealed.clone();
    let seal = task::spawn_blocking(move || -> laravel::Result<Seal> {
        fresh(&dirs.root)?;
        Ok(Seal::create(&repo, &base, &[], &sealed)?)
    })
    .await??;

    let seal_hash = seal.tree_hash().to_hex();
    update!(run {
        base_commit: &seal.base_commit,
        seal_hash: &seal_hash,
    })
    .await?;
    journal::record(
        &run,
        "sealed",
        json!({ "base_commit": seal.base_commit, "seal": seal_hash, "files": seal.manifest.len() }),
    )
    .await?;

    Ok(())
}

/// Runs the agent once on a fresh copy of the seal. Returns whether it exited cleanly.
pub async fn run_agent(run_id: u64) -> laravel::Result<bool> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let project = Project::find_or_fail(run.project_id).await?;
    let rules = rules::for_run(&run).await?;
    let mode = run.mode.core();
    let work = prepare_work_tree(&run).await?;

    let image = Image::pinned(&project.image)?;
    let command: Vec<&str> = project.agent_command.iter().map(String::as_str).collect();
    let mut spec = RunSpec::new(image, &work, &command);
    spec.read_only = scope::read_only_paths(mode, &rules.scope, &work)?;
    spec.env.insert("TOLLGATE_TICKET".into(), run.ticket.clone());
    spec.env.insert("TOLLGATE_MODE".into(), mode.as_str().into());
    spec.timeout = Duration::from_secs(settings().agent_timeout_seconds);

    let sandbox = sandbox()?;
    let (outcome, name, isolated) = task::spawn_blocking(move || -> laravel::Result<(Outcome, &str, bool)> {
        Ok((sandbox.run(&spec)?, sandbox.name(), sandbox.isolated()))
    })
    .await??;

    journal::record(
        &run,
        "agent.finished",
        json!({
            "sandbox": name,
            "isolated": isolated,
            "exit": exit_text(outcome.exit),
            "duration_ms": outcome.duration.as_millis() as u64,
            "stdout": sha256(&outcome.stdout).to_hex(),
            "stderr": sha256(&outcome.stderr).to_hex(),
            "truncated": outcome.truncated,
        }),
    )
    .await?;

    if run.mode == RunMode::Analyze {
        let findings = Findings::new(String::from_utf8_lossy(&outcome.stdout));
        update!(run {
            findings: &findings.text
        })
        .await?;
        journal::record(&run, "findings", json!({ "hash": findings.hash().to_hex() })).await?;
    }

    if !outcome.succeeded() {
        end(
            &mut run,
            RunStatus::Failed,
            &format!("The agent {}.", exit_text(outcome.exit)),
        )
        .await?;
        return Ok(false);
    }
    Ok(true)
}

/// Restores a fresh copy of the seal for the agent to work in.
pub async fn prepare_work_tree(run: &AgentRun) -> laravel::Result<PathBuf> {
    let dirs = RunDirs::of(run.id);
    let (base_commit, seal_hash) = sealed(run)?;
    task::spawn_blocking(move || -> laravel::Result<PathBuf> {
        let seal = load_seal(&dirs, &base_commit, &seal_hash)?;
        remove(&dirs.work)?;
        seal.restore(&dirs.work)?;
        Ok(dirs.work)
    })
    .await?
}

/// Checks what the agent changed against the rules and, if they allow it, builds the
/// exact patch. Returns whether the run may go on.
pub async fn inspect(run_id: u64) -> laravel::Result<bool> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let project = Project::find_or_fail(run.project_id).await?;
    let rules = rules::for_run(&run).await?;
    let mode = run.mode.core();
    let dirs = RunDirs::of(run_id);
    let (base_commit, seal_hash) = sealed(&run)?;

    let scope = rules.scope.clone();
    let (inspection, patch) = task::spawn_blocking(move || -> laravel::Result<_> {
        let seal = load_seal(&dirs, &base_commit, &seal_hash)?;
        let inspection = scope::inspect(mode, &scope, &seal.manifest, &dirs.work)?;
        let patch = if inspection.report.passed() && mode.verifies() {
            Some(Patch::build(&seal, &dirs.work, &inspection, &dirs.scratch)?)
        } else {
            None
        };
        remove(&dirs.work)?;
        Ok((inspection, patch))
    })
    .await??;

    let changes: Vec<StoredChange> = inspection.changes.iter().map(StoredChange::from).collect();
    let violations: Vec<String> = inspection.report.violations.iter().map(ToString::to_string).collect();
    update!(run {
        changes: &changes,
        violations: &violations,
    })
    .await?;
    journal::record(
        &run,
        "scope.checked",
        json!({ "passed": inspection.report.passed(), "changes": changes.len(), "violations": violations }),
    )
    .await?;
    record_shadows(&run, &project, &inspection.changes).await?;

    if !inspection.report.passed() {
        end(&mut run, RunStatus::Rejected, &violations.join("; ")).await?;
        return Ok(false);
    }

    if let Some(patch) = patch {
        let patch_hash = patch.digest().to_hex();
        let patch_tree = patch.tree().to_hex();
        update!(run {
            patch: patch.bytes().to_vec(),
            patch_hash: &patch_hash,
            patch_tree: &patch_tree,
        })
        .await?;
        journal::record(
            &run,
            "patch.built",
            json!({ "patch": patch_hash, "tree": patch_tree, "bytes": patch.bytes().len() }),
        )
        .await?;
    }

    if run.mode == RunMode::Analyze {
        end(&mut run, RunStatus::Completed, "").await?;
    }
    Ok(true)
}

/// Reruns the required checks on the patched seal in a fresh, offline sandbox.
pub async fn verify(run_id: u64) -> laravel::Result<bool> {
    let run = AgentRun::find_or_fail(run_id).await?;
    let project = Project::find_or_fail(run.project_id).await?;
    let rules = rules::for_run(&run).await?;
    let patch = stored_patch(&run)?;
    let image = Image::pinned(&project.image)?;
    let timeout = Duration::from_secs(settings().check_timeout_seconds);
    let dirs = RunDirs::of(run_id);
    let (base_commit, seal_hash) = sealed(&run)?;
    let sandbox = sandbox()?;

    let checks = rules.checks.clone();
    let report = task::spawn_blocking(move || -> laravel::Result<Report> {
        let seal = load_seal(&dirs, &base_commit, &seal_hash)?;
        remove(&dirs.verify)?;
        let report = verify::run(&*sandbox, &image, &seal, &patch, &checks, &dirs.verify, timeout);
        remove(&dirs.verify)?;
        Ok(report?)
    })
    .await??;

    record_report(run_id, &report).await
}

/// Stores a verification report and ends the run if it failed.
pub async fn record_report(run_id: u64, report: &Report) -> laravel::Result<bool> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let stored = StoredReport::from(report);
    let report_hash = report.hash().to_hex();
    update!(run {
        report: &stored,
        report_hash: &report_hash,
    })
    .await?;
    journal::record(
        &run,
        "verified",
        json!({ "passed": report.passed(), "report": report_hash, "isolated": report.isolated }),
    )
    .await?;

    if !report.passed() {
        let failed: Vec<&str> = report
            .checks
            .iter()
            .filter(|check| !check.passed())
            .map(|check| check.name.as_str())
            .collect();
        end(
            &mut run,
            RunStatus::Failed,
            &format!("Required checks failed: {}.", failed.join(", ")),
        )
        .await?;
        return Ok(false);
    }
    Ok(true)
}

/// Builds the candidate a human will approve, and returns its hash.
pub async fn propose_candidate(run_id: u64) -> laravel::Result<String> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let candidate = rebuild_candidate(&run).await?;
    let hash = candidate.hash().to_hex();

    update!(run {
        candidate_hash: &hash,
        rules_fingerprint: candidate.rules.to_hex(),
        status: RunStatus::AwaitingApproval,
    })
    .await?;
    journal::record(&run, "candidate.proposed", json!({ "candidate": hash })).await?;

    Ok(hash)
}

/// Ends an assist run after verification: nothing is delivered.
pub async fn complete(run_id: u64) -> laravel::Result<()> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    end(&mut run, RunStatus::Completed, "").await
}

/// Rebuilds the candidate from what is stored now: the sealed tree on disk, the patch
/// bytes, the verification report and the rule versions the run recorded.
pub async fn rebuild_candidate(run: &AgentRun) -> laravel::Result<Candidate> {
    let rules = rules::for_run(run).await?;
    let patch = stored_patch(run)?;
    let Some(stored) = &run.report else {
        return Err(laravel::abort_with(409, "This run has not been verified."));
    };
    let report = Report::try_from(&**stored)?;
    let dirs = RunDirs::of(run.id);
    let (base_commit, seal_hash) = sealed(run)?;
    let agent = agent_identity(run);
    let requested_by = requester_identity(run);

    task::spawn_blocking(move || -> laravel::Result<Candidate> {
        let seal = load_seal(&dirs, &base_commit, &seal_hash)?;
        Ok(Candidate::assemble(
            &seal,
            &patch,
            &report,
            rules.fingerprint,
            &agent,
            &requested_by,
        )?)
    })
    .await?
}

/// The confirmation code for a run waiting on approval.
pub async fn confirmation_code(run: &AgentRun) -> laravel::Result<String> {
    Ok(rebuild_candidate(run).await?.confirmation_code())
}

/// Records a human approval of the exact candidate and resumes the waiting run.
/// Callers authorize; this checks the typed code and who may approve.
/// Whether the core would let `user` approve this run's change, before a code is typed.
/// Role checks are the policy's job; this answers the separation-of-duties question.
pub async fn may_approve(run: &AgentRun, user: &User) -> laravel::Result<bool> {
    let policy = ApprovalPolicy {
        requester_may_approve: rules::for_run(run).await?.requester_may_approve,
    };
    Ok(policy
        .permits(
            &user_identity(user.id),
            &user_identity(run.requested_by_id),
            &agent_identity(run),
        )
        .is_ok())
}

pub async fn approve(run: &AgentRun, approver: &User, typed_code: &str) -> laravel::Result<Approval> {
    if run.status != RunStatus::AwaitingApproval {
        return Err(laravel::abort_with(409, "This run is not waiting for approval."));
    }
    let candidate = rebuild_candidate(run).await?;
    let hash = candidate.hash().to_hex();
    if run.candidate_hash.as_deref() != Some(hash.as_str()) {
        return Err(laravel::abort_with(
            409,
            "The stored change no longer matches the one that was verified.",
        ));
    }
    let token = approval_token(run.id, &hash);
    if workflow::waiting_for(&token).await?.is_none() {
        return Err(laravel::abort_with(409, "No run is waiting for this approval."));
    }

    let policy = ApprovalPolicy {
        requester_may_approve: rules::for_run(run).await?.requester_may_approve,
    };
    let approved_at = u64::try_from(laravel::now().timestamp().as_second()).unwrap_or(0);
    let grant = match Grant::grant(&candidate, &user_identity(approver.id), typed_code, approved_at, policy) {
        Ok(grant) => grant,
        Err(tollgate_core::Error::ConfirmationMismatch) => {
            invalid!(code => "That code does not match this change. Read the diff again and type the code shown.");
        }
        Err(tollgate_core::Error::SelfApproval) => {
            return Err(laravel::abort_with(
                403,
                "You started this run, and the rules require someone else to approve it.",
            ));
        }
        Err(error) => return Err(error.into()),
    };

    let approval = create!(Approval {
        agent_run_id: run.id,
        approver_id: approver.id,
        candidate_hash: grant.candidate.to_hex(),
        created_at: laravel::now(),
    })
    .await?;
    let mut run = AgentRun::find_or_fail(run.id).await?;
    update!(run {
        status: RunStatus::Approved
    })
    .await?;
    journal::record(
        &run,
        "approved",
        json!({ "approver": grant.approver, "candidate": hash, "approval": approval.id }),
    )
    .await?;

    workflow::resume(
        token,
        ApprovalGranted {
            approval_id: approval.id,
        },
    )
    .await?;

    Ok(approval)
}

/// Delivers an approved change after rebuilding its candidate from stored artifacts.
/// Returns false, and blocks the run, if anything changed since the approval.
pub async fn deliver(run_id: u64, approval_id: u64) -> laravel::Result<bool> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let approval = Approval::find_or_fail(approval_id).await?;
    if approval.agent_run_id != run.id {
        return Err(workflow::fatal(laravel::Error::msg(
            "the approval belongs to another run",
        )));
    }
    let grant = Grant {
        candidate: digest(&approval.candidate_hash, "approval")?,
        approver: user_identity(approval.approver_id),
        approved_at: 0,
    };

    let checked = match rebuild_candidate(&run).await {
        Ok(current) => grant.check(&current).map_err(laravel::Error::from),
        Err(error) => Err(error),
    };
    if let Err(error) = checked {
        let reason = error.to_string();
        update!(run {
            status: RunStatus::Blocked,
            failure: &reason
        })
        .await?;
        journal::record(&run, "delivery.refused", json!({ "reason": reason })).await?;
        cleanup(run_id);
        return Ok(false);
    }

    let patch = stored_patch(&run)?;
    let dirs = RunDirs::of(run_id);
    let (base_commit, seal_hash) = sealed(&run)?;
    let published = RunDirs::delivered_patch(run_id);
    let target = published.clone();
    task::spawn_blocking(move || -> laravel::Result<()> {
        let seal = load_seal(&dirs, &base_commit, &seal_hash)?;
        remove(&dirs.delivery)?;
        patch.apply(&seal, &dirs.delivery)?;
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&target, patch.bytes())?;
        Ok(())
    })
    .await??;

    update!(run {
        status: RunStatus::Delivered
    })
    .await?;
    journal::record(
        &run,
        "delivered",
        json!({ "candidate": approval.candidate_hash, "patch": run.patch_hash, "to": published.display().to_string() }),
    )
    .await?;
    cleanup(run_id);

    Ok(true)
}

/// Marks a run failed after its workflow failed, unless it already ended.
pub async fn fail(run_id: u64, message: &str) -> laravel::Result<()> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    if is_finished(run.status) {
        return Ok(());
    }
    end(&mut run, RunStatus::Failed, message).await
}

pub fn is_finished(status: RunStatus) -> bool {
    matches!(
        status,
        RunStatus::Rejected | RunStatus::Failed | RunStatus::Completed | RunStatus::Delivered | RunStatus::Blocked
    )
}

pub fn stored_patch(run: &AgentRun) -> laravel::Result<Patch> {
    let (Some(bytes), Some(tree)) = (&run.patch, &run.patch_tree) else {
        return Err(laravel::abort_with(409, "This run has no patch."));
    };
    Ok(Patch::new(bytes.clone(), digest(tree, "patch tree")?))
}

fn user_identity(user_id: u64) -> String {
    format!("user:{user_id}")
}

fn requester_identity(run: &AgentRun) -> String {
    user_identity(run.requested_by_id)
}

fn agent_identity(run: &AgentRun) -> String {
    format!("agent:{}", run.agent)
}

async fn end(run: &mut AgentRun, status: RunStatus, failure: &str) -> laravel::Result<()> {
    let failure = (!failure.is_empty()).then(|| failure.to_string());
    update!(run {
        status,
        failure: failure.clone(),
    })
    .await?;
    journal::record(run, "run.ended", json!({ "status": status, "reason": failure })).await?;
    cleanup(run.id);
    Ok(())
}

async fn record_shadows(
    run: &AgentRun,
    project: &Project,
    changes: &[tollgate_core::tree::Change],
) -> laravel::Result<()> {
    for (shadow_set, shadow) in rules::in_shadow(project).await? {
        let mut levels = Vec::new();
        for id in run.rule_version_ids.iter() {
            let version = crate::models::RuleVersion::find_or_fail(*id).await?;
            if version.rule_set_id != shadow_set.id {
                levels.push((
                    crate::models::RuleSet::find_or_fail(version.rule_set_id).await?,
                    version,
                ));
            }
        }
        levels.push((shadow_set.clone(), shadow.clone()));
        levels.sort_by_key(|(set, _)| set.level);

        let report = scope::check(&rules::combine(&levels)?.scope, changes);
        journal::record(
            run,
            "shadow.checked",
            json!({
                "rule_version": shadow.id,
                "passed": report.passed(),
                "violations": report.violations.iter().map(ToString::to_string).collect::<Vec<_>>(),
            }),
        )
        .await?;
    }
    Ok(())
}

fn sealed(run: &AgentRun) -> laravel::Result<(String, String)> {
    match (&run.base_commit, &run.seal_hash) {
        (Some(commit), Some(hash)) => Ok((commit.clone(), hash.clone())),
        _ => Err(laravel::abort_with(409, "This run has not been sealed.")),
    }
}

/// The seal on disk, refused if it no longer has the tree hash recorded when sealing.
fn load_seal(dirs: &RunDirs, base_commit: &str, seal_hash: &str) -> laravel::Result<Seal> {
    let manifest = Manifest::scan(&dirs.sealed)?;
    if manifest.tree_hash().to_hex() != seal_hash {
        return Err(tollgate_core::Error::TreeMismatch {
            what: "sealed tree",
            expected: seal_hash.to_string(),
            actual: manifest.tree_hash().to_hex(),
        }
        .into());
    }
    Ok(Seal {
        base_commit: base_commit.to_string(),
        included: Vec::new(),
        manifest,
        dir: dirs.sealed.clone(),
    })
}

fn sandbox() -> laravel::Result<Box<dyn Sandbox + Send + Sync>> {
    match settings().sandbox.as_str() {
        "docker" => Ok(Box::new(DockerSandbox::new())),
        "local" => Ok(Box::new(LocalSandbox::new(Some("local"))?)),
        other => Err(laravel::Error::msg(format!(
            "TOLLGATE_SANDBOX={other:?} is not a sandbox driver"
        ))),
    }
}

fn exit_text(exit: Exit) -> String {
    match exit {
        Exit::Code(code) => format!("exited with status {code}"),
        Exit::Signal => "was killed by a signal".to_string(),
        Exit::TimedOut => "ran past its time limit".to_string(),
    }
}

fn settings() -> Tollgate {
    laravel::config().section::<Tollgate>().clone()
}

fn cleanup(run_id: u64) {
    let _ = remove(&RunDirs::of(run_id).root);
}

fn fresh(dir: &Path) -> io::Result<()> {
    remove(dir)?;
    fs::create_dir_all(dir)
}

fn remove(dir: &Path) -> io::Result<()> {
    tollgate_core::tree::remove_tree(dir)
}
