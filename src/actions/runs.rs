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
use tollgate_core::agent::{Report as AgentReport, acp};
use tollgate_core::candidate::{Approval as Grant, ApprovalPolicy, Candidate};
use tollgate_core::hash::sha256;
use tollgate_core::patch::Patch;
use tollgate_core::sandbox::{
    DockerSandbox, Exit, GATEWAY_HOST, GATEWAY_PORT, Image, LocalSandbox, Outcome, RunSpec, Runtime, Sandbox,
};
use tollgate_core::scope;
use tollgate_core::seal::Seal;
use tollgate_core::tree::Manifest;
use tollgate_core::verify::{self, Findings, Report};

use crate::actions::agents::{Agent, Gateway};
use crate::actions::{budgets, evidence, journal, rules};
use crate::config::tollgate::Tollgate;
use crate::integrations::code_host::{self, Proposal};
use crate::integrations::repository::fetch_commit;
use crate::integrations::{BranchRules, Connection, OwnedPath, Review, TicketSource, tickets};
use crate::models::{AgentRun, Approval, CodeHost, ModelRoute, Project, RunMode, RunStatus, User};
use crate::support::artifacts::{StoredChange, StoredReport, digest};
use crate::telemetry;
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
    /// What the agent reads. For an imported ticket, its visible text only.
    pub ticket: String,
    pub mode: RunMode,
    pub agent: String,
    pub base_ref: Option<String>,
    /// The tracker ticket the run came from, with anything hidden in it.
    pub ticket_source: Option<TicketSource>,
}

/// Records a run under the rules in force now and starts its workflow. Callers authorize.
pub async fn submit(project: &Project, requester: &User, new: NewRun) -> laravel::Result<AgentRun> {
    let Some(agent) = Agent::named(&new.agent) else {
        return Err(laravel::abort_with(
            422,
            format!(
                "Tollgate has no agent named {:?}. It knows {}.",
                new.agent,
                Agent::NAMES.join(", ")
            ),
        ));
    };
    if agent == Agent::Acp && project.agent_command.is_empty() {
        return Err(laravel::abort_with(
            422,
            "The project has no command that starts an ACP agent.",
        ));
    }
    let levels = rules::in_force(project).await?;
    let rules = rules::combine(&levels)?;
    if !rules.allows_agent(&new.agent) {
        return Err(laravel::abort_with(
            422,
            format!("The rules do not allow the agent {:?}.", new.agent),
        ));
    }
    if let Some(refusal) = rules.sandbox_refusal(sandbox()?.name()) {
        return Err(laravel::abort_with(422, refusal));
    }
    if new.mode.core().verifies() && rules.checks.is_empty() {
        return Err(laravel::abort_with(
            422,
            "No required checks are configured, so this change could never be verified.",
        ));
    }

    let rule_version_ids: Vec<u64> = levels.iter().map(|(_, version)| version.id).collect();
    let base_ref = new.base_ref.unwrap_or_else(|| project.default_branch.clone());
    let reservation = budgets::route_and_reserve(project, &rules, agent.provider()).await?;
    let created = create!(AgentRun {
        project_id: project.id,
        requested_by_id: requester.id,
        ticket: new.ticket,
        mode: new.mode,
        status: RunStatus::Queued,
        rule_version_ids,
        agent: new.agent,
        base_ref,
        ticket_source: new.ticket_source.map(laravel::db::Json),
        route: reservation.as_ref().map(|r| r.route.clone()),
        budget_reserved_cents: reservation
            .as_ref()
            .map_or(0, |r| i64::try_from(r.cents).unwrap_or(i64::MAX)),
        budget_month: reservation.as_ref().map(|r| r.month.clone()),
        routing: reservation.as_ref().map(|r| laravel::db::Json(r.considered.clone())),
    })
    .await;
    let mut run = match created {
        Ok(run) => run,
        Err(error) => {
            if let Some(reservation) = &reservation {
                budgets::release(project.organization_id, &reservation.month, reservation.cents).await?;
            }
            return Err(error);
        }
    };

    let ticket = run
        .ticket_source
        .as_ref()
        .map(|source| json!({ "reference": source.reference, "digest": source.digest, "hidden": source.hidden.len() }));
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
            "ticket": ticket,
            "route": run.route,
            "reserved_cents": run.budget_reserved_cents,
        }),
    )
    .await?;

    announce(&run, format!("Tollgate run #{} started: {}", run.id, run_url(run.id))).await?;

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
    update!(run {
        status: RunStatus::Running
    })
    .await?;

    let dirs = RunDirs::of(run_id);
    let sealed = dirs.sealed.clone();
    let seal = match project.code_host.provider() {
        None => {
            let repo = PathBuf::from(&project.repo);
            let base = run.base_ref.clone();
            task::spawn_blocking(move || -> laravel::Result<Seal> {
                fresh(&dirs.root)?;
                Ok(Seal::create(&repo, &base, &[], &sealed)?)
            })
            .await??
        }
        Some(provider) => {
            let connection = Connection::for_organization(project.organization_id, provider).await?;
            let commit = code_host::resolve(&connection, &project, &run.base_ref).await?;
            let remote = code_host::remote_url(&connection, &project);
            let authorization = connection.git_authorization();
            let protocols = settings().git_protocols.clone();
            task::spawn_blocking(move || -> laravel::Result<Seal> {
                fresh(&dirs.root)?;
                let origin = dirs.root.join("origin.git");
                fetch_commit(&origin, &remote, &commit, authorization.as_deref(), &protocols)?;
                let seal = Seal::create(&origin, &commit, &[], &sealed);
                remove(&origin)?;
                Ok(seal?)
            })
            .await??
        }
    };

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

/// Runs the agent once on a fresh copy of the seal. Returns whether it finished cleanly.
pub async fn run_agent(run_id: u64) -> laravel::Result<bool> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let project = Project::find_or_fail(run.project_id).await?;
    let rules = rules::for_run(&run).await?;
    // A worker may be set up differently from the one that accepted the run.
    if let Some(refusal) = rules.sandbox_refusal(sandbox()?.name()) {
        end(&mut run, RunStatus::Failed, &refusal).await?;
        return Ok(false);
    }
    let mode = run.mode.core();
    let Some(agent) = Agent::named(&run.agent) else {
        let failure = format!("Tollgate has no agent named {:?}.", run.agent);
        end(&mut run, RunStatus::Failed, &failure).await?;
        return Ok(false);
    };
    let work = prepare_work_tree(&run).await?;

    let image = Image::pinned(&project.image)?;
    let mut spec = RunSpec::new(image, &work, &[]);
    spec.read_only = scope::read_only_paths(mode, &rules.scope, &work)?;
    spec.env.insert("TOLLGATE_MODE".into(), mode.as_str().into());
    spec.timeout = Duration::from_secs(settings().agent_timeout_seconds);
    let gateway = match run.route.clone() {
        Some(route) => Some(open_gateway(&mut run, &project, &route).await?),
        None => None,
    };
    let model = gateway.as_ref().map(|gateway| gateway.model.clone());
    if let Err(error) = agent.prepare(&mut spec, &project.agent_command, &run.ticket, gateway.as_ref()) {
        end(
            &mut run,
            RunStatus::Failed,
            &format!("The agent could not be started: {error}."),
        )
        .await?;
        return Ok(false);
    }
    let command = spec.command.clone();

    let sandbox = sandbox()?;
    let span = telemetry::invoke_agent(run.id, &run.agent, model.as_deref());
    let (dispatch, traced) = (tracing::dispatcher::get_default(Clone::clone), span.clone());
    let docker = uses_docker();
    let relay = settings().relay_image.clone();
    let (gateway_host, gateway_port) = (settings().gateway_host.clone(), settings().gateway_port);
    let prompt = run.ticket.clone();
    let routed = gateway.is_some();
    let routed_model = model.clone();
    let ran = task::spawn_blocking(move || -> laravel::Result<(Finished, &str, bool)> {
        let _dispatch = tracing::dispatcher::set_default(&dispatch);
        let _span = traced.enter();
        // The network lives exactly as long as the agent's container.
        let _egress = match (routed, docker) {
            (true, true) => {
                let egress =
                    DockerSandbox::new().egress_network(&Image::pinned(&relay)?, &gateway_host, gateway_port)?;
                spec.network = egress.network();
                Some(egress)
            }
            _ => None,
        };
        let finished = match agent {
            Agent::Command => Finished::command(sandbox.run(&spec)?),
            Agent::Cli(cli) => Finished::report(cli.parse(sandbox.run(&spec)?)),
            Agent::Acp => Finished::report(acp::run(sandbox.as_ref(), &spec, &prompt, routed_model.as_deref())?),
        };
        Ok((finished, sandbox.name(), sandbox.isolated()))
    })
    .await?;
    // Whatever happened, the agent can't spend any more.
    budgets::settle(&run).await?;
    let (input_tokens, output_tokens) = budgets::usage(run.id).await?;
    telemetry::record_usage(&span, input_tokens, output_tokens);
    let (mut finished, name, isolated) = match ran {
        Ok(ran) => ran,
        Err(error) => {
            telemetry::failed(&span, "sandbox");
            return Err(error);
        }
    };
    if let Some(gateway) = &gateway {
        finished.redact(&gateway.token);
    }
    let outcome = &finished.outcome;
    match telemetry::exit_error(outcome.exit) {
        Some(error_type) => telemetry::failed(&span, error_type),
        None if finished.failure.is_some() => telemetry::failed(&span, "agent_error"),
        None => {}
    }
    drop(span);

    journal::record(
        &run,
        "agent.finished",
        json!({
            "sandbox": name,
            "isolated": isolated,
            "command": command,
            "exit": exit_text(outcome.exit),
            "duration_ms": outcome.duration.as_millis() as u64,
            "stdout": sha256(&outcome.stdout).to_hex(),
            "stderr": sha256(&outcome.stderr).to_hex(),
            "truncated": outcome.truncated,
        }),
    )
    .await?;

    if run.mode == RunMode::Analyze {
        let findings = Findings::new(finished.answer.clone().unwrap_or_default());
        update!(run {
            findings: &findings.text
        })
        .await?;
        journal::record(&run, "findings", json!({ "hash": findings.hash().to_hex() })).await?;
    }

    if let Some(failure) = finished.failure() {
        end(&mut run, RunStatus::Failed, &failure).await?;
        return Ok(false);
    }
    Ok(true)
}

/// What an agent left: how it ended, its answer, and why it failed, if it did.
struct Finished {
    outcome: Outcome,
    answer: Option<String>,
    failure: Option<String>,
}

impl Finished {
    /// A project command answers on its standard output and fails by its exit status.
    fn command(outcome: Outcome) -> Finished {
        Finished {
            answer: Some(String::from_utf8_lossy(&outcome.stdout).into_owned()),
            failure: (!outcome.succeeded()).then(|| format!("The agent {}.", exit_text(outcome.exit))),
            outcome,
        }
    }

    /// An adapter reads the agent's own answer and errors. Usage is metered by the
    /// gateway, not taken from the agent.
    fn report(report: AgentReport) -> Finished {
        Finished {
            answer: report.result,
            failure: report.error.map(|error| format!("The agent failed: {error}")),
            outcome: report.outcome,
        }
    }

    /// Why the run failed, cut short: an adapter's error is the agent's own words.
    fn failure(&self) -> Option<String> {
        let failure = self.failure.as_ref()?;
        let mut short: String = failure.chars().take(500).collect();
        if short.len() < failure.len() {
            short.push('…');
        }
        Some(short)
    }

    /// Removes `secret` from what is kept and shown. The agent held it and may have
    /// printed it; by now the run has settled and it no longer works, but it is still
    /// nobody's business.
    fn redact(&mut self, secret: &str) {
        for text in [&mut self.answer, &mut self.failure].into_iter().flatten() {
            *text = text.replace(secret, "[redacted]");
        }
    }
}

/// Opens the model gateway for this run: a token that works only while this run's agent
/// runs, and only for the run's route. The real provider key stays with the gateway.
async fn open_gateway(run: &mut AgentRun, project: &Project, route_name: &str) -> laravel::Result<Gateway> {
    let route = ModelRoute::first_where(
        ModelRoute::organization_id.eq(project.organization_id) & ModelRoute::name.eq(route_name),
    )
    .await?
    .ok_or_else(|| laravel::Error::msg(format!("the model route {route_name:?} no longer exists")))?;
    let token = format!("tgw_{}", laravel::str::random(40));
    update!(run {
        gateway_token_hash: sha256(token.as_bytes()).to_hex()
    })
    .await?;

    let base_url = if uses_docker() {
        format!("http://{GATEWAY_HOST}:{GATEWAY_PORT}/api/gateway")
    } else {
        format!("http://127.0.0.1:{}/api/gateway", settings().gateway_port)
    };
    journal::record(
        run,
        "gateway.opened",
        json!({ "route": route.name, "model": route.model }),
    )
    .await?;
    Ok(Gateway {
        provider: route.provider,
        model: route.model,
        token,
        base_url,
    })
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
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let project = Project::find_or_fail(run.project_id).await?;
    let rules = rules::for_run(&run).await?;
    if let Some(refusal) = rules.sandbox_refusal(sandbox()?.name()) {
        end(&mut run, RunStatus::Failed, &refusal).await?;
        return Ok(false);
    }
    let patch = stored_patch(&run)?;
    let image = Image::pinned(&project.image)?;
    let timeout = Duration::from_secs(settings().check_timeout_seconds);
    let dirs = RunDirs::of(run_id);
    let (base_commit, seal_hash) = sealed(&run)?;
    let checks = rules.checks.clone();
    let named = checks
        .iter()
        .map(|check| (check.command.clone(), check.name.clone()))
        .collect();
    let sandbox = telemetry::TracedChecks::new(sandbox()?, named);
    let (dispatch, current) = (tracing::dispatcher::get_default(Clone::clone), tracing::Span::current());

    let report = task::spawn_blocking(move || -> laravel::Result<Report> {
        let _dispatch = tracing::dispatcher::set_default(&dispatch);
        let _span = current.enter();
        let seal = load_seal(&dirs, &base_commit, &seal_hash)?;
        remove(&dirs.verify)?;
        let report = verify::run(&sandbox, &image, &seal, &patch, &checks, &dirs.verify, timeout);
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
    let review = review(&run).await?;

    update!(run {
        candidate_hash: &hash,
        rules_fingerprint: candidate.rules.to_hex(),
        review: laravel::db::Json(review),
        status: RunStatus::AwaitingApproval,
    })
    .await?;
    journal::record(&run, "candidate.proposed", json!({ "candidate": hash })).await?;

    Ok(hash)
}

/// Who owns the changed paths, from the CODEOWNERS file in the sealed base revision, and
/// what the target branch requires. Neither can fail the run: the code host enforces its
/// own rules on the draft pull request whatever this shows.
async fn review(run: &AgentRun) -> laravel::Result<Review> {
    let project = Project::find_or_fail(run.project_id).await?;
    let paths: Vec<String> = run
        .changes
        .iter()
        .flat_map(|changes| changes.iter().map(|c| c.path.clone()))
        .collect();
    let sealed = RunDirs::of(run.id).sealed;
    // Azure Repos has no CODEOWNERS: its required-reviewer policies show in the branch rules.
    let locations: Vec<&'static str> = match project.code_host {
        CodeHost::Gitlab => tollgate_core::codeowners::GITLAB_LOCATIONS.to_vec(),
        CodeHost::AzureDevops => Vec::new(),
        CodeHost::Bitbucket => tollgate_core::codeowners::BITBUCKET_LOCATIONS.to_vec(),
        _ => tollgate_core::codeowners::GITHUB_LOCATIONS.to_vec(),
    };
    let found = task::spawn_blocking(move || -> laravel::Result<_> {
        Ok(tollgate_core::codeowners::CodeOwners::find(&sealed, &locations))
    })
    .await??;

    let mut review = Review::default();
    if let Some((location, file)) = found {
        review.codeowners = Some(location);
        review.owners = file
            .review(paths.iter().map(String::as_str))
            .into_iter()
            .map(|owned| OwnedPath {
                path: owned.path,
                owners: owned.owners,
                optional: owned.optional,
            })
            .collect();
        review.problems = file
            .problems
            .iter()
            .map(|(line, reason)| format!("line {line}: {reason}"))
            .collect();
    }
    if let Some(provider) = project.code_host.provider() {
        let rules = match Connection::for_organization(project.organization_id, provider).await {
            Ok(connection) => code_host::branch_rules(&connection, &project).await,
            Err(error) => Err(error),
        };
        review.branch_rules = Some(rules.unwrap_or_else(|error| BranchRules {
            branch: project.default_branch.clone(),
            note: Some(error.to_string()),
            ..BranchRules::default()
        }));
    }
    Ok(review)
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
    if let Some(refusal) = rules.sandbox_refusal(&report.sandbox) {
        return Err(laravel::abort_with(409, refusal));
    }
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
    let patched = dirs.delivery.clone();
    let (base_commit, seal_hash) = sealed(&run)?;
    let published = RunDirs::delivered_patch(run_id);
    let target = published.clone();
    let commit_base = base_commit.clone();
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

    let project = Project::find_or_fail(run.project_id).await?;
    let mut record = None;
    if let Some(provider) = project.code_host.provider() {
        match deliver_to_code_host(
            &run,
            &project,
            provider,
            &commit_base,
            &approval.candidate_hash,
            &patched,
        )
        .await
        {
            Ok(delivered) => record = Some(delivered),
            Err(error) => {
                let reason = format!("Delivery to {} failed: {error}", provider.label());
                journal::record(&run, "delivery.failed", json!({ "reason": reason })).await?;
                end(&mut run, RunStatus::Failed, &reason).await?;
                return Ok(false);
            }
        }
    }

    let to = match &record {
        Some(delivered) => delivered.url.clone(),
        None => published.display().to_string(),
    };
    update!(run {
        status: RunStatus::Delivered,
        delivery: record.clone().map(laravel::db::Json),
    })
    .await?;
    journal::record(
        &run,
        "delivered",
        json!({
            "candidate": approval.candidate_hash,
            "patch": run.patch_hash,
            "to": to,
            "commit": record.as_ref().map(|delivered| delivered.commit.clone()),
        }),
    )
    .await?;
    // The change is delivered either way; a run without evidence says why.
    if let Err(error) = evidence::issue(run_id, &approval).await {
        journal::record(&run, "evidence.failed", json!({ "reason": error.to_string() })).await?;
    }
    cleanup(run_id);
    if let Some(delivered) = &record {
        announce(
            &run,
            format!(
                "Tollgate run #{} was approved. Draft for review: {}",
                run.id, delivered.url
            ),
        )
        .await?;
    }

    Ok(true)
}

async fn deliver_to_code_host(
    run: &AgentRun,
    project: &Project,
    provider: crate::models::Provider,
    base_commit: &str,
    candidate: &str,
    patched: &Path,
) -> laravel::Result<crate::integrations::DeliveryRecord> {
    let connection = Connection::for_organization(project.organization_id, provider).await?;
    let changes: Vec<StoredChange> = run
        .changes
        .as_ref()
        .map(|changes| changes.0.clone())
        .unwrap_or_default();
    let title = run
        .ticket_source
        .as_ref()
        .map(|source| source.title.clone())
        .unwrap_or_else(|| run.ticket.lines().next().unwrap_or("Change from Tollgate").to_string());
    let title: String = title.chars().take(120).collect();
    let mut body = String::new();
    if let Some(source) = &run.ticket_source {
        body.push_str(&format!("Ticket: {} ({})\n\n", source.reference, source.url));
    }
    body.push_str(&format!(
        "Verified independently and approved in Tollgate run #{}: {}\n\nCandidate `{candidate}`. \
         The code host's own branch rules and code owners still apply.",
        run.id,
        run_url(run.id)
    ));

    let delivered = code_host::deliver(
        &connection,
        project,
        &Proposal {
            run_id: run.id,
            base_commit,
            title: &title,
            body: &body,
        },
        &changes,
        patched,
    )
    .await?;
    let short: String = candidate.chars().take(8).collect();
    if let Err(error) = code_host::report_status(
        &connection,
        project,
        &delivered.commit,
        &format!("Verified and approved (candidate {short})"),
        &run_url(run.id),
    )
    .await
    {
        journal::record(run, "status.failed", json!({ "reason": error.to_string() })).await?;
    }
    Ok(delivered)
}

/// Posts a message on the run's ticket, if it came from one. A tracker being down never
/// fails a run; the journal records the miss.
async fn announce(run: &AgentRun, message: String) -> laravel::Result<()> {
    let Some(source) = &run.ticket_source else {
        return Ok(());
    };
    let project = Project::find_or_fail(run.project_id).await?;
    let posted = match Connection::for_organization(project.organization_id, source.provider).await {
        Ok(connection) => tickets::comment(&connection, source, &message).await,
        Err(error) => Err(error),
    };
    if let Err(error) = posted {
        journal::record(run, "ticket.comment_failed", json!({ "reason": error.to_string() })).await?;
    }
    Ok(())
}

pub fn run_url(run_id: u64) -> String {
    format!("{}/runs/{run_id}", laravel::config().app.url.trim_end_matches('/'))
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
    budgets::settle(run).await?;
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
    let settings = settings();
    if settings.sandbox == "local" {
        return Ok(Box::new(LocalSandbox::new(Some("local"))?));
    }
    let Some(runtime) = Runtime::parse(&settings.sandbox) else {
        return Err(laravel::Error::msg(format!(
            "TOLLGATE_SANDBOX={:?} is not a sandbox driver",
            settings.sandbox
        )));
    };
    let registered = settings
        .sandbox_runtime
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    Ok(Box::new(DockerSandbox::new().with_runtime(runtime, registered)?))
}

/// Whether agents run in Docker, whatever its runtime.
fn uses_docker() -> bool {
    Runtime::parse(&settings().sandbox).is_some()
}

fn exit_text(exit: Exit) -> String {
    match exit {
        Exit::Code(code) => format!("exited with status {code}"),
        Exit::Signal => "was killed by a signal".to_string(),
        Exit::TimedOut => "ran past its time limit".to_string(),
        Exit::Stopped => "did not exit after its input closed and was stopped".to_string(),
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
