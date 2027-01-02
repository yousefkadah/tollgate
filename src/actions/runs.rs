//! The stages of an agent run. The run workflow calls one per step; each reloads the
//! run from the database and every artifact from disk, because steps may run on
//! different workers, and every trust decision is the core's.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::auth::Authorizable;
use laravel::model::{create, update};
use laravel::task;
use laravel::time::ToSpan;
use laravel::validation::invalid;
use laravel::workflow::{self, Token};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tollgate_core::agent::{Report as AgentReport, acp};
use tollgate_core::automatic::{self, FailedAttempt, NoRetry};
use tollgate_core::candidate::{Approval as Grant, ApprovalPolicy, Attempt, Candidate};
use tollgate_core::hash::{Digest, sha256};
use tollgate_core::lesson::Where;
use tollgate_core::own_computer;
use tollgate_core::patch::Patch;
use tollgate_core::request::OpensAs;
use tollgate_core::review::{Approver, Assessment, Shortfall};
use tollgate_core::routing::{self, Challenge};
use tollgate_core::sandbox::{
    DockerSandbox, Exit, GATEWAY_HOST, GATEWAY_PORT, Image, LocalSandbox, Outcome, RunSpec, RunningServices, Runtime,
    Sandbox, Services, Stop,
};
use tollgate_core::scope;
use tollgate_core::seal::Seal;
use tollgate_core::shortening::Shortening;
use tollgate_core::tree::Manifest;
use tollgate_core::verify::{self, Findings, Report};

use crate::actions::agents::{Agent, Gateway};
use crate::actions::checking::{self, Board};
use crate::actions::rules::Rules;
use crate::actions::{
    budgets, claude_sessions, evidence, journal, lessons, notifications, outside_checks, people, proposal_rules,
    reviewers, rules, security, studies, teams,
};
use crate::config::tollgate::Tollgate;
use crate::integrations::code_host::{self, Earlier, Proposal};
use crate::integrations::repository::fetch_commit;
use crate::integrations::{
    BranchRules, Connection, DeliveryRecord, OutcomeState, OwnedPath, Review, TicketSource, tickets,
};
use crate::models::{
    AgentRun, Approval, ByItself, ChallengerDraw, CodeHost, Improvement, ImprovementKind, JobKind, Membership,
    ModelProvider, ModelRoute, Organization, Project, ProjectPolicy, Role, RunMode, RunStatus, ServiceSpec,
    StudiedProject, User, Worker, project::REMOVED,
};
use crate::support::artifacts::{
    StoredAssessment, StoredChange, StoredReport, StoredRequirement, digest, exit_code, parse_exit,
};
use crate::support::awake::Awake;
use crate::support::{docker, e2b};
use crate::telemetry::{self, TracedChecks};
use crate::workers::{self, coordinator};
use crate::workflows::{RunAgent, RunTeam};

/// Where a run keeps its files while it is in flight. All of it is removed when the
/// run ends; only the delivered patch is kept.
#[derive(Clone)]
pub struct RunDirs {
    pub root: PathBuf,
    pub sealed: PathBuf,
    /// The list of the sealed files, for pages: reading a big repository takes seconds.
    pub manifest: PathBuf,
    pub work: PathBuf,
    pub scratch: PathBuf,
    pub verify: PathBuf,
    /// Where each reviewer reads the patched tree, one at a time.
    pub review: PathBuf,
    pub delivery: PathBuf,
}

impl RunDirs {
    pub fn of(run_id: u64) -> RunDirs {
        let root = settings().work_dir().join("runs").join(run_id.to_string());
        RunDirs {
            sealed: root.join("sealed"),
            manifest: root.join("sealed.list"),
            work: root.join("work"),
            scratch: root.join("scratch"),
            verify: root.join("verify"),
            review: root.join("review"),
            delivery: root.join("delivery"),
            root,
        }
    }

    /// Keeps the change a run starts from, while it is at work: a part's side of the attempt
    /// before, or a file's old text, moved.
    pub(crate) fn carry(&self, side: &Patch) -> io::Result<()> {
        fs::write(self.root.join("carried.patch"), side.bytes())?;
        fs::write(self.root.join("carried.tree"), side.tree().to_hex())
    }

    fn carried(&self) -> laravel::Result<Patch> {
        let tree = fs::read_to_string(self.root.join("carried.tree"))?;
        Ok(Patch::new(
            fs::read(self.root.join("carried.patch"))?,
            digest(&tree, "carried tree")?,
        ))
    }

    /// The delivered patch for a run.
    pub fn delivered_patch(run_id: u64) -> PathBuf {
        settings().work_dir().join("deliveries").join(format!("{run_id}.patch"))
    }
}

/// What people decided about the change a run waits on, sent to its workflow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    /// The approval that met the last requirement, or `None` when the change won't be
    /// delivered because someone declined it. Before declining existed this was the only
    /// field and always set, so a stored decision from then still reads as an approval.
    #[serde(default)]
    pub approval_id: Option<u64>,
}

/// The token a run waits on. It names the exact candidate, so an approval page left
/// open on an older candidate can never resume the run.
pub fn approval_token(run_id: u64, candidate: &str) -> Token<Decision> {
    Token::new(format!("agent-runs.{run_id}.approval.{candidate}"))
}

/// The most characters a task may have, on the New run page as well.
pub const LONGEST_TASK: usize = 20_000;

pub struct NewRun {
    /// What the agent reads. For an imported ticket, its visible text only.
    pub ticket: String,
    pub mode: RunMode,
    pub agent: String,
    pub base_ref: Option<String>,
    /// The tracker ticket the run came from, with anything hidden in it.
    pub ticket_source: Option<TicketSource>,
    /// The kind of improvement the run was proposed as, whose paths narrow its scope.
    pub improvement: Option<ImprovementKind>,
    /// Why Tollgate starts it by itself, if no person does.
    pub by_itself: Option<ByItself>,
    /// What is asked of a team of agents, if one shares the task.
    pub team: Option<teams::Wanted>,
    /// Whether another agent writes the tests first. The rules may ask for that by themselves.
    pub tests_first: bool,
    /// The security lists a person added to those the task touches by its words, by key.
    pub security: Vec<String>,
}

/// The most of a sent-back change its next attempt's task quotes. Bigger changes are
/// left out: the task reaches the agent in an environment variable.
const PREVIOUS_CHANGE_LIMIT: usize = 32 * 1024;

/// The most links to other repositories an agent is told by name.
const SUBMODULES_TOLD: usize = 20;

/// The next attempt at a change that was sent back or failed its checks: which one, what
/// it is told and the commit the attempt it answers sealed, so it starts from the same
/// source.
struct NextAttempt {
    previous: u64,
    number: i32,
    /// The notes it was sent back with, which hold for every attempt until new ones.
    notes: Option<String>,
    /// What the agent is told about the checks that failed.
    failed_checks: Option<String>,
    base_commit: String,
    /// The delivered run whose open request the change goes to.
    updates: Option<u64>,
    /// Whether the agent finds the previous attempt's change in its copy and goes on from it.
    carries_on: bool,
    /// Whether its person opens their own Claude Code in a terminal.
    in_terminal: bool,
    /// The run whose tests it keeps, if nobody is to write them again.
    tests_from: Option<u64>,
}

/// Whether the attempt after `run` starts from its change instead of the original source: what
/// several agents made, or a long file that was moved, is more than one could be told, so whoever
/// comes after them goes on from it, as long as the rules in force now still allow all of it.
fn carries_on(run: &AgentRun, rules: &rules::Rules) -> laravel::Result<bool> {
    if !(run.has_parts() || run.carries_on || run.shortens.is_some()) || run.patch.is_none() {
        return Ok(false);
    }
    Ok(scope::check(&rules.scope, &rules::stored_changes(run)?).passed())
}

/// The rules in force now for the attempt after `run`, with a test writer if it gets one.
async fn rules_after(run: &AgentRun, project: &Project) -> laravel::Result<rules::Rules> {
    let rules = rules::combine_for(&rules::in_force(project).await?, run.improvement)?;
    Ok(
        match run.tests_first || asks_for_tests(&rules, run.mode, run.improvement) {
            true => rules.with_test_writer(),
            false => rules,
        },
    )
}

/// Whether the rules have another agent write the tests of a run first, whoever starts it. An
/// improvement is about one kind of file already.
fn asks_for_tests(rules: &rules::Rules, mode: RunMode, improvement: Option<ImprovementKind>) -> bool {
    rules.tests_always && mode.core().verifies() && improvement.is_none()
}

/// Records a run under the rules in force now and starts its workflow, for a command that waits
/// for it. Callers authorize.
pub async fn submit(project: &Project, requester: &User, new: NewRun) -> laravel::Result<AgentRun> {
    let (run, on_workers) = record(project, requester, new, None, None, &[], None).await?;
    launch(run, on_workers).await
}

/// [`submit`], for a page or a timer, which waits for nothing: the run goes on beside it. The
/// change may wait for the one `follows` is an attempt at.
pub async fn submit_beside(
    project: &Project,
    requester: &User,
    new: NewRun,
    follows: Option<u64>,
) -> laravel::Result<AgentRun> {
    let (run, on_workers) = record(project, requester, new, None, follows, &[], None).await?;
    launch_beside(run.clone(), on_workers, AT_ONCE).await?;
    Ok(run)
}

/// [`submit_beside`], for a run that shortens an instruction file.
pub async fn submit_shortening(
    project: &Project,
    requester: &User,
    new: NewRun,
    shortening: &Shortening,
) -> laravel::Result<AgentRun> {
    let (run, on_workers) = record(project, requester, new, None, None, &[], Some(shortening)).await?;
    launch_beside(run.clone(), on_workers, AT_ONCE).await?;
    Ok(run)
}

/// Checks and records the run that studies the projects in `studied`, without starting it:
/// the study is kept with it first. Returns it with whether workers run it.
pub(crate) async fn record_study(
    project: &Project,
    requester: &User,
    new: NewRun,
    studied: &[StudiedProject],
) -> laravel::Result<(AgentRun, bool)> {
    record(project, requester, new, None, None, studied, None).await
}

/// Checks and records a run under the rules in force now, without starting it. Returns
/// it with whether workers run it. One that studies projects names them in `studied`.
async fn record(
    project: &Project,
    requester: &User,
    new: NewRun,
    attempt: Option<NextAttempt>,
    follows: Option<u64>,
    studied: &[StudiedProject],
    shortening: Option<&Shortening>,
) -> laravel::Result<(AgentRun, bool)> {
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
    // The rules hold the command of an agent that studies.
    if studied.is_empty() && matches!(agent, Agent::Acp | Agent::Command) && project.agent_command.is_empty() {
        return Err(laravel::abort_with(
            422,
            "The project has no command that starts an agent. Choose another agent.",
        ));
    }
    if Project::find_or_fail(project.id).await?.removed_at.is_some() {
        return Err(laravel::abort_with(409, REMOVED));
    }
    let levels = rules::in_force(project).await?;
    let mut rules = rules::combine_for(&levels, new.improvement)?;
    // The gate would refuse whatever it wrote.
    if let Some(kind) = new.improvement
        && let Some(blocked) = proposal_rules::in_the_way(&levels, kind)?
    {
        return Err(laravel::abort_with(422, blocked.says));
    }
    rules::narrow_to(&mut rules, studied).await?;
    let previous = match &attempt {
        Some(next) => Some(AgentRun::find_or_fail(next.previous).await?),
        None => None,
    };
    let shortening = shortening
        .cloned()
        .or_else(|| previous.as_ref().and_then(AgentRun::shortening));
    if let Some(shortening) = &shortening {
        if !new.mode.core().verifies() || new.team.is_some() || new.tests_first {
            return Err(laravel::abort_with(
                422,
                "One agent shortens a file, in a run that makes a change.",
            ));
        }
        if let Some((path, _)) = shortening.denial(&rules.scope) {
            return Err(laravel::abort_with(
                422,
                format!("The rules keep agents from changing {path}, so no run can shorten this file."),
            ));
        }
        rules = rules.with_shortening(shortening)?;
    }
    if !rules.allows_agent(&new.agent) {
        return Err(laravel::abort_with(
            422,
            format!("The rules do not allow the agent {:?}.", new.agent),
        ));
    }
    if agent == Agent::OwnComputer
        && let Err(refusal) = own_computer::may_run(rules.own_computer)
    {
        return Err(laravel::abort_with(422, refusal.to_string()));
    }
    let on_workers = settings().uses_workers()?;
    // A worker's sandbox is checked as it takes each job.
    let local_sandbox = if on_workers {
        coordinator::require_worker(project).await?;
        None
    } else {
        Some(sandbox(&Stop::new())?.name().to_string())
    };
    if let Some(refusal) = local_sandbox.as_deref().and_then(|name| rules.sandbox_refusal(name)) {
        return Err(laravel::abort_with(422, refusal));
    }
    if new.team.is_some() {
        teams::may_start(&rules, new.mode)?;
    }
    // Words for agents have no tests.
    let tests_first = new.tests_first || shortening.is_none() && asks_for_tests(&rules, new.mode, new.improvement);
    if tests_first {
        teams::may_write_tests(&rules, new.mode)?;
        rules = rules.with_test_writer();
    }
    if new.mode.core().verifies() && rules.checks.is_empty() {
        return Err(laravel::abort_with(
            422,
            "No required checks are configured, so this change could never be verified.",
        ));
    }

    let rule_version_ids: Vec<u64> = levels.iter().map(|(_, version)| version.id).collect();
    // Pinned like the rules: what is kept or retired later changes nothing about this run.
    let told = match rules.lessons && studied.is_empty() {
        true => lessons::for_the_next_run(project.id).await?,
        false => Vec::new(),
    };
    let security = match new.mode.core().verifies() && studied.is_empty() {
        true => {
            let notes = attempt
                .as_ref()
                .and_then(|next| next.notes.as_deref())
                .unwrap_or_default();
            let earlier = previous.as_ref().and_then(|run| run.security.as_ref());
            security::for_a_run(
                &format!("{}\n{notes}", new.ticket),
                &new.security,
                earlier.map(|kept| &kept.0),
            )?
        }
        false => None,
    };
    let base_ref = new.base_ref.unwrap_or_else(|| project.default_branch.clone());
    let mut reservation = if agent == Agent::OwnComputer {
        // The person's own Claude Code reaches its model by itself, so there is no route to
        // choose and nothing to reserve. How sensitive the code may be still holds.
        budgets::allowed_class(project, &rules)?;
        None
    } else {
        budgets::route_and_reserve(project, requester.id, &rules, agent.provider()).await?
    };
    // Without a lead only the parts have an agent at work, and each has a budget of its own.
    if tests_first
        && new.team.is_none()
        && let Some(held) = &mut reservation
        && let Some(month) = held.month.take()
    {
        budgets::release(project.organization_id, &month, held.cents).await?;
        held.cents = 0;
    }
    let created = create!(AgentRun {
        project_id: project.id,
        requested_by_id: requester.id,
        ticket: new.ticket,
        mode: new.mode,
        status: RunStatus::Queued,
        rule_version_ids,
        agent: new.agent,
        image: Some(project.image.clone()),
        base_ref,
        ticket_source: new.ticket_source.map(laravel::db::Json),
        improvement: new.improvement,
        route: reservation.as_ref().map(|r| r.route.clone()),
        budget_reserved_cents: reservation
            .as_ref()
            .map_or(0, |r| i64::try_from(r.cents).unwrap_or(i64::MAX)),
        budget_month: reservation.as_ref().and_then(|r| r.month.clone()),
        plan_token_limit: reservation
            .as_ref()
            .and_then(|r| r.plan_tokens)
            .map(|limit| i64::try_from(limit).unwrap_or(i64::MAX)),
        routing: reservation.as_ref().map(|r| laravel::db::Json(r.considered.clone())),
        attempt: attempt.as_ref().map_or(1, |next| next.number),
        previous_run_id: attempt.as_ref().map(|next| next.previous),
        notes: attempt.as_ref().and_then(|next| next.notes.clone()),
        by_itself: new.by_itself,
        failed_checks: attempt.as_ref().and_then(|next| next.failed_checks.clone()),
        base_commit: attempt.as_ref().map(|next| next.base_commit.clone()),
        updates_run_id: attempt.as_ref().and_then(|next| next.updates),
        follows_run_id: follows,
        report_run_id: previous.as_ref().and_then(|run| run.report_run_id),
        report_points: previous.as_ref().and_then(|run| run.report_points.clone()),
        shortens: shortening.as_ref().map(|shortening| shortening.path().to_string()),
        team: new.team.is_some(),
        tests_first,
        carries_on: attempt.as_ref().is_some_and(|next| next.carries_on),
        in_terminal: attempt.as_ref().is_some_and(|next| next.in_terminal),
        lessons: (!told.is_empty()).then(|| laravel::db::Json(told.clone())),
        security: security.clone().map(laravel::db::Json),
    })
    .await;
    let mut run = match created {
        Ok(run) => run,
        Err(error) => {
            if let Some(reservation) = &reservation
                && let Some(month) = &reservation.month
            {
                budgets::release(project.organization_id, month, reservation.cents).await?;
            }
            return Err(error);
        }
    };
    let tests_from = attempt.as_ref().and_then(|next| next.tests_from);
    if run.has_parts() {
        teams::prepare(&run, &rules, new.team, tests_from).await?;
    }
    let challenger = draw_challenger(project, &rules, &mut run, previous.as_ref(), local_sandbox.as_deref()).await?;

    let ticket = run
        .ticket_source
        .as_ref()
        .map(|source| json!({ "reference": source.reference, "digest": source.digest, "hidden": source.hidden.len() }));
    let mut submitted = json!({
            "requested_by": requester_identity(&run),
            "mode": run.mode,
            "agent": run.agent,
            "base_ref": run.base_ref,
            "rule_versions": run.rule_version_ids.0,
            "rules": rules.fingerprint.to_hex(),
            "ticket": ticket,
            "route": run.route,
            "reserved_cents": run.budget_reserved_cents,
    });
    if let Some(limit) = run.plan_token_limit {
        submitted["own_plan"] = json!({ "token_limit": limit });
    }
    if let Some(follows) = run.follows_run_id {
        submitted["follows"] = json!(follows);
    }
    if let Some(kind) = run.improvement {
        submitted["improvement"] = json!(kind);
    }
    if let Some(path) = &run.shortens {
        submitted["shortens"] = json!(path);
    }
    if let Some(draw) = &challenger {
        submitted["challenger"] = json!(draw);
    }
    if let Some(why) = run.by_itself {
        submitted["by_itself"] = json!(why);
    }
    if let Some(wanted) = new.team {
        submitted["team"] = json!({ "at_most": rules.team_size, "see_first": wanted.see_first });
    }
    if run.tests_first {
        submitted["tests_first"] = json!({ "places": rules.tests.all(), "kept": tests_from });
    }
    if !told.is_empty() {
        submitted["lessons"] = lessons::recorded(&told)?;
    }
    if let Some(security) = &security {
        submitted["security"] = security::recorded(security)?;
    }
    if let Some(next) = &attempt {
        submitted["attempt"] = json!({
            "number": next.number,
            "previous": next.previous,
            "base_commit": next.base_commit,
        });
        if next.carries_on {
            submitted["attempt"]["carries_on"] = json!(true);
        }
        let hash = |text: &String| sha256(text.as_bytes()).to_hex();
        if let Some(notes) = &next.notes {
            submitted["attempt"]["notes"] = json!(hash(notes));
        }
        if let Some(failed) = &next.failed_checks {
            submitted["attempt"]["failed_checks"] = json!(hash(failed));
        }
    }
    journal::record(&run, "run.submitted", submitted).await?;

    announce(&run, format!("Tollgate run #{} started: {}", run.id, run_url(run.id))).await?;
    Ok((run, on_workers))
}

/// What a build run draws when its rules name a challenger, with the run moved to the
/// challenger's agent and route where it drew one that may run. Every later attempt of a
/// change keeps its first attempt's draw, as long as the rules still name that challenger;
/// a change that drew nothing draws nothing later. `sandbox` is the run's, unless a
/// worker's is checked as it takes the job.
async fn draw_challenger(
    project: &Project,
    rules: &rules::Rules,
    run: &mut AgentRun,
    previous: Option<&AgentRun>,
    sandbox: Option<&str>,
) -> laravel::Result<Option<ChallengerDraw>> {
    // Whoever asked to run the agent themselves gets to, and what several make together says
    // nothing about one agent or route.
    if run.mode != RunMode::Build || run.on_own_computer() || run.has_parts() {
        return Ok(None);
    }
    let named = rules.challenger.as_ref();
    let usual_agent = run.agent.clone();
    let mut draw = match previous {
        Some(previous) => {
            let Some(earlier) = previous.challenger.as_ref().map(|draw| &draw.0) else {
                return Ok(None);
            };
            let still = named.filter(|named| named.agent == earlier.agent && named.route == earlier.route);
            ChallengerDraw {
                level: still.map_or_else(|| earlier.level.clone(), |named| named.level.clone()),
                agent: earlier.agent.clone(),
                route: earlier.route.clone(),
                share: still.map_or(earlier.share, |named| named.share),
                drawn: earlier.drawn,
                refused: (earlier.drawn && still.is_none())
                    .then(|| "the rules no longer name this challenger".to_string()),
                usual_agent,
            }
        }
        None => {
            let Some(named) = named else {
                return Ok(None);
            };
            ChallengerDraw {
                level: named.level.clone(),
                agent: named.agent.clone(),
                route: named.route.clone(),
                share: named.share,
                drawn: routing::draws_challenger(run.id, &rules.fingerprint, named.share),
                refused: None,
                usual_agent,
            }
        }
    };

    if draw.ran() {
        let agent_name = draw.agent.clone().unwrap_or_else(|| draw.usual_agent.clone());
        draw.refused = match Agent::sandboxed(&agent_name) {
            None => Some(format!("Tollgate has no agent named {agent_name}")),
            Some(Agent::Acp) if project.agent_command.is_empty() => {
                Some("the project has no command that starts an ACP agent".to_string())
            }
            Some(agent) => {
                let challenge = Challenge {
                    agent: &agent_name,
                    route: draw.route.as_deref(),
                };
                let requester = run.requested_by_id;
                match budgets::challenger_route(project, requester, rules, &challenge, agent.provider(), sandbox)
                    .await?
                {
                    Ok(chosen) => match budgets::change_payer(run, project.organization_id, rules, &chosen).await? {
                        Ok(()) => {
                            update!(run {
                                agent: agent_name.clone(),
                                route: chosen.route,
                                routing: Some(laravel::db::Json(chosen.considered)),
                            })
                            .await?;
                            None
                        }
                        Err(why) => Some(why),
                    },
                    Err(why) => Some(why),
                }
            }
        };
    }
    update!(run {
        challenger: Some(laravel::db::Json(draw.clone()))
    })
    .await?;
    Ok(Some(draw))
}

/// Records the run that does part `index` of the task of `team`, under the same rules, with a
/// budget of its own. It is at work from the start: its source is `seal_hash`, what the team
/// has made so far. With `carries_on` it finds its side of the attempt before in its copy.
pub(crate) async fn record_part(
    team: &AgentRun,
    rules: &rules::Rules,
    index: usize,
    task: String,
    seal_hash: &str,
    carries_on: bool,
) -> laravel::Result<AgentRun> {
    let project = Project::find_or_fail(team.project_id).await?;
    let provider = Agent::named(&team.agent).and_then(Agent::provider);
    let reservation = match team.on_own_computer() {
        true => None,
        false => budgets::route_and_reserve(&project, team.requested_by_id, rules, provider).await?,
    };
    let created = create!(AgentRun {
        project_id: team.project_id,
        requested_by_id: team.requested_by_id,
        ticket: task,
        mode: team.mode,
        status: RunStatus::Running,
        rule_version_ids: team.rule_version_ids.clone(),
        agent: team.agent.clone(),
        image: team.image.clone(),
        base_ref: team.base_ref.clone(),
        base_commit: team.base_commit.clone(),
        seal_hash: seal_hash.to_string(),
        submodules: team.submodules.clone(),
        improvement: team.improvement,
        team_run_id: team.id,
        team_part: i32::try_from(index).unwrap_or(i32::MAX),
        tests_first: team.tests_first,
        carries_on,
        route: reservation.as_ref().map(|r| r.route.clone()),
        budget_reserved_cents: reservation
            .as_ref()
            .map_or(0, |r| i64::try_from(r.cents).unwrap_or(i64::MAX)),
        budget_month: reservation.as_ref().and_then(|r| r.month.clone()),
        plan_token_limit: reservation
            .as_ref()
            .and_then(|r| r.plan_tokens)
            .map(|limit| i64::try_from(limit).unwrap_or(i64::MAX)),
        routing: reservation.as_ref().map(|r| laravel::db::Json(r.considered.clone())),
    })
    .await;
    let run = match created {
        Ok(run) => run,
        Err(error) => {
            if let Some(budgets::Reservation {
                month: Some(month),
                cents,
                ..
            }) = &reservation
            {
                budgets::release(project.organization_id, month, *cents).await?;
            }
            return Err(error);
        }
    };
    journal::record(
        &run,
        "run.submitted",
        json!({
            "requested_by": requester_identity(&run),
            "mode": run.mode,
            "agent": run.agent,
            "base_ref": run.base_ref,
            "rule_versions": run.rule_version_ids.0,
            "route": run.route,
            "reserved_cents": run.budget_reserved_cents,
            "part": { "run": team.id, "number": index + 1 },
        }),
    )
    .await?;
    let sealed = json!({ "base_commit": run.base_commit, "seal": seal_hash });
    journal::record(&run, "sealed", sealed).await?;
    Ok(run)
}

/// Starts a recorded run's workflow.
pub(crate) async fn launch(mut run: AgentRun, on_workers: bool) -> laravel::Result<AgentRun> {
    let (agent_run_id, mode, on_own_computer) = (run.id, run.mode, run.on_own_computer());
    // Whoever answers may be fast and answer before the run starts waiting, so the run owns
    // its tokens from the start.
    let job = |kind| workers::finished(run.id, kind).as_ref().to_string();
    let mut tokens = Vec::new();
    if on_workers {
        tokens.extend([job(JobKind::Agent), job(JobKind::Checks)]);
    }
    if on_own_computer {
        tokens.push(job(JobKind::Person));
    }
    if run.team {
        tokens.push(teams::plan_token(run.id).as_ref().to_string());
    }
    if run.has_parts() {
        tokens.push(teams::parts_token(run.id).as_ref().to_string());
    }
    let workflow_run_id = if run.has_parts() {
        let start = RunTeam {
            agent_run_id,
            mode,
            on_workers,
            on_own_computer,
            without_lead: !run.team,
            tests_first: run.tests_first,
            // Waiting for an answer from elsewhere ends the queue job as well, and the `sync`
            // queue has no worker that would go on after a rest.
            rests: !on_workers && !on_own_computer && laravel::config().queue.default != "sync",
        }
        .start();
        tokens.iter().fold(start, |start, token| start.claim(token)).await?
    } else {
        let start = RunAgent {
            agent_run_id,
            mode,
            on_workers,
            on_own_computer,
        }
        .start();
        tokens.iter().fold(start, |start, token| start.claim(token)).await?
    };
    update!(run {
        workflow_run_id: workflow_run_id
    })
    .await?;

    Ok(run)
}

/// How long whoever starts a run for a person's own computer waits until its source is there. That
/// of a small project is by then. A big one takes a minute to fetch, and nobody watches a button
/// for that long.
pub(crate) const AT_ONCE: Duration = Duration::from_secs(2);

/// Carries `work` to its end, and waits for that no longer than `patience`: the `sync` queue runs
/// a workflow right where it is started or goes on, and a page gives up on its answer after 30
/// seconds. Work that takes longer is finished beside whatever asked for it.
pub(crate) async fn beside(
    work: impl Future<Output = laravel::Result<()>> + Send + 'static,
    patience: Duration,
) -> laravel::Result<()> {
    let mut work = task::spawn(work);
    if let Ok(done) = task::timeout(patience, &mut work).await {
        return done?;
    }
    // The server finishes it before it stops. One that is stopping already refuses more work;
    // `workflow:recover` then goes on from what is done.
    let _ = task::background(async move { work.await? });
    Ok(())
}

/// Starts a recorded run from a page, a timer or inside another run's workflow. The `sync` queue
/// runs a workflow right where it is started, and a run takes as long as its agent does, so
/// there it starts beside whatever asked for it: a page that is closed takes its request along.
/// One that waits for its person's own computer is ready as soon as its source is sealed, and that
/// is waited for as long as `patience`.
pub(crate) async fn launch_beside(run: AgentRun, on_workers: bool, patience: Duration) -> laravel::Result<()> {
    if laravel::config().queue.default != "sync" {
        return launch(run, on_workers).await.map(drop);
    }
    let own_computer = run.on_own_computer();
    let start = async move { launch(run, on_workers).await.map(drop) };
    if own_computer {
        return beside(start, patience).await;
    }
    task::background(start)
}

/// Seals the base commit: the exact source the agent and the checks will see.
pub async fn seal(run_id: u64) -> laravel::Result<()> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let project = Project::find_or_fail(run.project_id).await?;
    let open = [RunStatus::Queued, RunStatus::Running];
    let going = AgentRun::query().filter(AgentRun::id.eq(run_id) & AgentRun::status.is_in(open));
    if update!(going {
        status: RunStatus::Running
    })
    .await?
        == 0
    {
        return Ok(());
    }

    let dirs = RunDirs::of(run_id);
    let seal = match studies::done_by(&run).await? {
        Some(study) => studies::seal(study, &run, &dirs).await?,
        // A later attempt is recorded with the commit the attempt it answers sealed, so both
        // start from the same source even if the branch has moved since.
        None => {
            seal_source(
                &project,
                &run.base_ref,
                run.base_commit.clone(),
                dirs.root.clone(),
                dirs.sealed.clone(),
            )
            .await?
        }
    };

    fs::write(&dirs.manifest, seal.manifest.to_list())?;
    let seal_hash = seal.tree_hash().to_hex();
    let submodules = (!seal.submodules.is_empty()).then(|| seal.submodules.clone());
    update!(run {
        base_commit: &seal.base_commit,
        seal_hash: &seal_hash,
        submodules: submodules.clone(),
    })
    .await?;
    let mut recorded = json!({ "base_commit": seal.base_commit, "seal": seal_hash, "files": seal.manifest.len() });
    if let Some(submodules) = submodules {
        recorded["submodules"] = json!(submodules);
    }
    journal::record(&run, "sealed", recorded).await?;
    if let Some(shortening) = run.shortening().filter(|_| !run.carries_on) {
        move_old_text(&mut run, shortening, seal).await?;
    }

    is_over(run_id).await.map(drop)
}

/// Leaves the change that a run which shortens a file starts from beside its source: the old
/// text, moved. Ends the run if that can't be done.
async fn move_old_text(run: &mut AgentRun, shortening: Shortening, seal: Seal) -> laravel::Result<()> {
    let scope = rules::for_run(run).await?.scope;
    let dirs = RunDirs::of(run.id);
    let path = shortening.path().to_string();
    let moved = task::spawn_blocking(move || -> laravel::Result<_> {
        let moved = shortening.begin(&seal, &scope, &dirs.scratch);
        Ok(moved.map(|patch| dirs.carry(&patch)))
    })
    .await??;
    match moved {
        Ok(kept) => Ok(kept?),
        Err(error) => {
            let failure = format!("Tollgate couldn’t move the old text of {path}: {error}.");
            end(run, RunStatus::Failed, &failure).await
        }
    }
}

/// Seals `project`'s source into `sealed`, inside `root`, which is emptied first: the commit
/// `pinned`, or else where `base` is now.
pub async fn seal_source(
    project: &Project,
    base: &str,
    pinned: Option<String>,
    root: PathBuf,
    sealed: PathBuf,
) -> laravel::Result<Seal> {
    if project.code_host == CodeHost::Local {
        let repo = PathBuf::from(&project.repo);
        let base = pinned.unwrap_or_else(|| base.to_string());
        return task::spawn_blocking(move || -> laravel::Result<Seal> {
            fresh(&root)?;
            Ok(Seal::create(&repo, &base, &[], &sealed)?)
        })
        .await?;
    }
    let connection = Connection::for_project(project).await?;
    let commit = match pinned {
        Some(commit) => commit,
        None => code_host::resolve(&connection, project, base).await?,
    };
    let remote = code_host::remote_url(&connection, project);
    let authorization = connection.git_authorization();
    let protocols = settings().git_protocols.clone();
    task::spawn_blocking(move || -> laravel::Result<Seal> {
        fresh(&root)?;
        let origin = root.join("origin.git");
        fetch_commit(&origin, &remote, &commit, authorization.as_deref(), &protocols)?;
        let seal = Seal::create(&origin, &commit, &[], &sealed);
        remove(&origin)?;
        Ok(seal?)
    })
    .await?
}

/// Runs the agent once on a fresh copy of the seal. Returns whether it finished cleanly.
pub async fn run_agent(run_id: u64) -> laravel::Result<bool> {
    if is_over(run_id).await? {
        return Ok(false);
    }
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let rules = rules::for_run(&run).await?;
    let stop = Stop::new();
    let machine = Machine::here(&stop)?;
    // A worker may be set up differently from the one that accepted the run.
    if let Some(refusal) = rules.sandbox_refusal(machine.sandbox.name()) {
        end(&mut run, RunStatus::Failed, &refusal).await?;
        return Ok(false);
    }
    if ends_without_docker(&mut run).await? {
        return Ok(false);
    }
    let work = prepare_work_tree(&run).await?;
    let read_only = teams::read_only(&run, &rules, work.clone()).await?;
    let Some(job) = agent_job(&mut run, read_only).await? else {
        return Ok(false);
    };
    let task = job.task(&machine.gateway_url())?;
    let spec = match task.spec(&work) {
        Ok(spec) => spec,
        Err(error) => {
            end(&mut run, RunStatus::Failed, &not_started(&error)).await?;
            return Ok(false);
        }
    };

    let model = task.gateway.as_ref().map(|gateway| gateway.model.clone());
    let span = telemetry::invoke_agent(run.id, &run.agent, model.as_deref());
    let (dispatch, traced) = (tracing::dispatcher::get_default(Clone::clone), span.clone());
    let used = machine.sandbox.name();
    let working = task::spawn_blocking(move || -> laravel::Result<AgentRan> {
        let _dispatch = tracing::dispatcher::set_default(&dispatch);
        let _span = traced.enter();
        machine.run_agent(&task, spec)
    });
    let ran = until_over(run_id, &stop, working).await?;
    // Whatever happened, the agent can't spend any more.
    budgets::settle(&run).await?;
    let (input_tokens, output_tokens) = budgets::usage(run.id).await?;
    telemetry::record_usage(&span, input_tokens, output_tokens);
    if is_over(run_id).await? {
        telemetry::failed(&span, "stopped");
        return Ok(false);
    }
    let ran = match ran {
        Ok(ran) => ran,
        Err(error) => {
            telemetry::failed(&span, "sandbox");
            let Some(problem) = error.downcast_ref::<tollgate_core::Error>() else {
                return Err(error);
            };
            let reason = shortened(&format!("The sandbox could not run the agent: {problem}."));
            journal::record(&run, "agent.failed", json!({ "sandbox": used, "reason": reason })).await?;
            end(&mut run, RunStatus::Failed, &reason).await?;
            return Ok(false);
        }
    };
    match ran.exit().and_then(telemetry::exit_error) {
        Some(error_type) => telemetry::failed(&span, error_type),
        None if ran.failure.is_some() => telemetry::failed(&span, "agent_error"),
        None => {}
    }
    drop(span);

    agent_finished(&mut run, &ran, None).await
}

/// What a run's agent is given, wherever it runs. Opens the run's gateway, so call it
/// only when the agent is about to start. `None`, and the run ended, if the run names
/// an agent Tollgate doesn't have.
pub async fn agent_job(run: &mut AgentRun, read_only: Vec<String>) -> laravel::Result<Option<AgentJob>> {
    let project = Project::find_or_fail(run.project_id).await?;
    if Agent::named(&run.agent).is_none() {
        let failure = format!("Tollgate has no agent named {:?}.", run.agent);
        end(run, RunStatus::Failed, &failure).await?;
        return Ok(None);
    }
    let rules = rules::for_run(run).await?;
    let services = if rules.agent_services {
        ServiceSpec::of(&rules.services)
    } else {
        Vec::new()
    };
    let gateway = match run.route.clone() {
        Some(route) => Some(open_gateway(run, &project, &route).await?),
        None => None,
    };
    let study = studies::done_by(run).await?;
    let (image, command, mut ticket) = match (&study, &rules.study) {
        (Some(study), Some(named)) => (
            named
                .image
                .clone()
                .unwrap_or_else(|| run.image_in(&project).to_string()),
            named.command.clone(),
            studies::brief(study, &study.projects).await?,
        ),
        _ => (
            run.image_in(&project).to_string(),
            project.agent_command.0.clone(),
            agent_task(run).await?,
        ),
    };
    let mut mode = run.mode;
    if run.team {
        // A lead only reads and plans.
        (ticket, mode) = (teams::lead_task(run, &ticket, &rules), RunMode::Analyze);
    }
    ticket.push_str(&lessons::ask(run, &rules, Where::Answer).await?);
    Ok(Some(AgentJob {
        agent: run.agent.clone(),
        image,
        command,
        ticket,
        mode,
        read_only,
        timeout_seconds: settings().agent_timeout_seconds,
        gateway,
        services,
        goes_on_from: change_before(run).await?.map(|patch| StartingChange {
            patch: STANDARD.encode(patch.bytes()),
            tree: patch.tree().to_hex(),
        }),
    }))
}

/// The change `run`'s agent finds in its copy, if it doesn't start from the source as it is:
/// that of the attempt before. A part finds its own side of it, and whoever shortens a file the
/// old text moved. Both were left beside the source.
pub(crate) async fn change_before(run: &AgentRun) -> laravel::Result<Option<Patch>> {
    let left_beside_it = match run.carries_on {
        true => run.is_part(),
        false => run.shortens.is_some(),
    };
    if left_beside_it {
        let dirs = RunDirs::of(run.id);
        return task::spawn_blocking(move || dirs.carried().map(Some)).await?;
    }
    match run.previous_run_id.filter(|_| run.carries_on && !run.is_part()) {
        Some(previous) => Ok(Some(stored_patch(&AgentRun::find_or_fail(previous).await?)?)),
        None => Ok(None),
    }
}

/// What a run's agent is asked to do: the ticket, what its copy leaves out and, for a later
/// attempt, the notes it answers, the checks that failed and the change before it, which it
/// no longer has. Below that stand the security lists it touches and the project's lessons.
pub async fn agent_task(run: &AgentRun) -> laravel::Result<String> {
    let mut task = match run.is_part() {
        // Its team put all of the task but the submodules together.
        true => run.ticket.clone(),
        false => coding_task(run).await?,
    };
    if let Some(submodules) = &run.submodules {
        let named: Vec<String> = submodules
            .iter()
            .take(SUBMODULES_TOLD)
            .map(|path| format!("- {}", path.escape_debug()))
            .collect();
        let more = match submodules.len() - named.len() {
            0 => String::new(),
            more => format!("\n- and {more} more"),
        };
        task.push_str(&format!(
            "\n\n---\n\nThis repository links to other repositories. Their files are not in your copy, which is as it should be. Put nothing at these paths and leave .gitmodules alone, or the change is refused:\n\n{}{more}\n",
            named.join("\n")
        ));
    }
    task.push_str(&security::brief(run).await?);
    task.push_str(&lessons::brief(&lessons::told(run).await?)?);
    Ok(task)
}

/// The task of whoever writes the code of `run`. A test writer is told only the first part of
/// it, [`task_with_notes`]: tests are for what was asked, not for what an attempt made.
pub(crate) async fn coding_task(run: &AgentRun) -> laravel::Result<String> {
    let mut task = task_with_notes(run);
    if let Some(shortening) = run.shortening() {
        let (path, kept) = (shortening.path(), shortening.kept());
        task.push_str(&format!(
            "\n\n---\n\nTollgate moved the old text of {path} to {kept}, word for word. Leave it there as it is, and write {path}. This run may change no other file.\n"
        ));
    }
    if let Some(failed) = &run.failed_checks {
        let again = match run.carries_on {
            true => "Go on from the change so far until every required check passes.",
            false => "Make the change again so that every required check passes.",
        };
        task.push_str(&format!(
            "\n\n---\n\nThis is attempt {} at the task above. {again} Don't change what a check tests to make it pass.\n\n{failed}",
            run.attempt
        ));
    }
    if run.carries_on {
        task.push_str("\n\n---\n\nYour copy already holds the change so far, which several agents may have made. Don't start over: read what is there, keep what is right and finish it.\n");
        return Ok(task);
    }
    if let Some(previous) = run.previous_run_id
        && let Some(patch) = AgentRun::find_or_fail(previous).await?.patch_text()
        && patch.len() <= PREVIOUS_CHANGE_LIMIT
    {
        let which = match run.failed_checks {
            _ if run.by_itself == Some(ByItself::AnsweredRequest) => "The change on the pull request",
            Some(_) => "The change that failed them",
            None => "The change that was sent back",
        };
        task.push_str(&format!(
            "\n{which}, for reference. You start again from the original source, without it:\n\n```diff\n{}\n```\n",
            patch.trim_end()
        ));
    }
    Ok(task)
}

/// The ticket and, for a later attempt, the notes it answers: what the change is for. This
/// is what AI reviewers judge the change against, so it leaves out what failed checks
/// printed: code an agent wrote had a hand in that.
pub fn task_with_notes(run: &AgentRun) -> String {
    let sent_back = match run.failed_checks {
        _ if run.by_itself == Some(ByItself::AnsweredRequest) => {
            "The team wrote these notes about the change so far, and they hold"
        }
        Some(_) => "A reviewer sent an earlier attempt back with these notes, which still hold",
        None => "A reviewer sent the previous attempt back with these notes",
    };
    match &run.notes {
        None => run.ticket.clone(),
        Some(notes) => format!(
            "{}\n\n---\n\nThis is attempt {} at the task above. {sent_back}:\n\n{}\n",
            run.ticket,
            run.attempt,
            notes.trim()
        ),
    }
}

/// The most that is kept of what an agent of a team said, in characters.
const MOST_SAID: usize = 8000;

/// Records what the agent did and whether the run goes on: the journal entry, an analyze
/// run's findings, and why the agent failed, if it did. `worker` is where it ran, if
/// not here.
pub async fn agent_finished(run: &mut AgentRun, ran: &AgentRan, worker: Option<&Worker>) -> laravel::Result<bool> {
    let exit = ran
        .exit()
        .ok_or_else(|| laravel::Error::msg("the agent's exit status is malformed"))?;
    let mut entry = json!({
        "sandbox": ran.sandbox,
        "isolated": ran.isolated,
        "command": ran.command,
        "exit": exit_text(exit),
        "passed": ran.failure.is_none(),
        "duration_ms": ran.duration_ms,
        "stdout": ran.stdout,
        "stderr": ran.stderr,
        "truncated": ran.truncated,
    });
    if let Some(worker) = worker {
        entry["worker"] = json!(worker.name);
        entry["location"] = json!(worker.location);
    }
    journal::record(run, "agent.finished", entry).await?;

    if run.mode == RunMode::Analyze {
        let findings = Findings::new(ran.answer.clone().unwrap_or_default());
        update!(run {
            findings: &findings.text
        })
        .await?;
        journal::record(run, "findings", json!({ "hash": findings.hash().to_hex() })).await?;
    }
    if run.team {
        teams::answered(run, ran.answer.as_deref()).await?;
    }
    let said = match (&ran.answer, &ran.failure) {
        (Some(answer), None) => {
            let rules = rules::for_run(run).await?;
            lessons::take(run, &rules, answer).await?
        }
        (answer, _) => answer.clone().unwrap_or_default(),
    };
    if run.is_part() {
        // What it says is for the agents after it, which get the start of it.
        let said: String = said.chars().take(MOST_SAID).collect();
        update!(run {
            findings: (!said.trim().is_empty()).then_some(said),
        })
        .await?;
    } else if run.on_own_computer() && !run.has_parts() {
        claude_sessions::keep_words(run, &said).await?;
    }

    if let Some(failure) = &ran.failure {
        end(run, RunStatus::Failed, &shortened(failure)).await?;
        return Ok(false);
    }
    Ok(true)
}

/// Why a run stopped because its agent couldn't start.
pub fn not_started(error: &tollgate_core::Error) -> String {
    format!("The agent could not be started: {error}.")
}

/// What a run's agent is given, as the control plane sends it to whichever machine runs
/// it. Not `Debug`: it holds the run's gateway token.
#[derive(Clone, Serialize, Deserialize)]
pub struct AgentJob {
    pub agent: String,
    pub image: String,
    /// The project's agent command.
    pub command: Vec<String>,
    pub ticket: String,
    pub mode: RunMode,
    pub read_only: Vec<String>,
    pub timeout_seconds: u64,
    pub gateway: Option<GatewayGrant>,
    /// The agent's own copies of the services, where the rules allow them.
    #[serde(default)]
    pub services: Vec<ServiceSpec>,
    /// The change already in the agent's copy when it starts, if it goes on from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goes_on_from: Option<StartingChange>,
}

/// A change to the sealed source, as a worker applies it before the agent starts.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StartingChange {
    /// The patch's bytes, base64.
    pub patch: String,
    /// The tree hash the patched source must have.
    pub tree: String,
}

/// The run's way to its model, without the address: each machine knows how its own
/// sandbox reaches the gateway.
#[derive(Clone, Serialize, Deserialize)]
pub struct GatewayGrant {
    pub provider: ModelProvider,
    pub model: String,
    pub token: String,
}

impl AgentJob {
    /// The task on a machine whose agents reach the gateway at `gateway_url`.
    pub fn task(&self, gateway_url: &str) -> laravel::Result<AgentTask> {
        let agent = Agent::named(&self.agent)
            .ok_or_else(|| laravel::Error::msg(format!("Tollgate has no agent named {:?}", self.agent)))?;
        Ok(AgentTask {
            agent,
            image: Image::pinned(&self.image)?,
            command: self.command.clone(),
            ticket: self.ticket.clone(),
            mode: self.mode.core(),
            read_only: self.read_only.clone(),
            timeout: Duration::from_secs(self.timeout_seconds),
            gateway: self.gateway.as_ref().map(|grant| Gateway {
                provider: grant.provider,
                model: grant.model.clone(),
                token: grant.token.clone(),
                base_url: gateway_url.to_string(),
            }),
            services: services(&self.services)?,
        })
    }
}

/// The trust core's services, from the ones a job names.
pub fn services(specs: &[ServiceSpec]) -> laravel::Result<Services> {
    let services = specs
        .iter()
        .map(ServiceSpec::core)
        .collect::<tollgate_core::Result<Vec<_>>>()?;
    Ok(Services::resolve(&[("rules", services)])?)
}

/// Everything an agent needs to run here: who it is, what it may touch, and its gateway.
pub struct AgentTask {
    pub agent: Agent,
    pub image: Image,
    pub command: Vec<String>,
    pub ticket: String,
    pub mode: tollgate_core::rules::Mode,
    pub read_only: Vec<String>,
    pub timeout: Duration,
    pub gateway: Option<Gateway>,
    /// The agent's own copies of the services, started beside it and removed with it.
    pub services: Services,
}

impl AgentTask {
    /// The sandbox run for the agent in `work`. Fails if the agent can't be started.
    pub fn spec(&self, work: &Path) -> tollgate_core::Result<RunSpec> {
        let mut spec = RunSpec::new(self.image.clone(), work, &[]);
        spec.read_only = self.read_only.clone();
        spec.env.insert("TOLLGATE_MODE".into(), self.mode.as_str().into());
        spec.timeout = self.timeout;
        self.agent
            .prepare(&mut spec, &self.command, &self.ticket, self.gateway.as_ref())?;
        Ok(spec)
    }
}

/// What an agent left, as the journal and the run keep it: how it ended, hashes of its
/// output, its answer and why it failed, if it did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentRan {
    pub sandbox: String,
    pub isolated: bool,
    pub command: Vec<String>,
    /// `code:N`, `signal`, `timed_out` or `stopped`.
    pub exit: String,
    pub duration_ms: u64,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub answer: Option<String>,
    pub failure: Option<String>,
}

impl AgentRan {
    pub fn exit(&self) -> Option<Exit> {
        parse_exit(&self.exit)
    }

    fn new(finished: Finished, command: Vec<String>, sandbox: &dyn Sandbox) -> AgentRan {
        let outcome = &finished.outcome;
        AgentRan {
            sandbox: sandbox.name().to_string(),
            isolated: sandbox.isolated(),
            command,
            exit: exit_code(outcome.exit),
            duration_ms: u64::try_from(outcome.duration.as_millis()).unwrap_or(u64::MAX),
            stdout: sha256(&outcome.stdout).to_hex(),
            stderr: sha256(&outcome.stderr).to_hex(),
            truncated: outcome.truncated,
            answer: finished.answer,
            failure: finished.failure,
        }
    }
}

/// This machine's sandbox, and how agents in it reach the model gateway.
pub struct Machine {
    pub sandbox: Box<dyn Sandbox + Send + Sync>,
    docker: bool,
    relay_image: String,
    gateway_host: String,
    gateway_port: u16,
    /// With E2B: where its agents reach the gateway, if it is set.
    public_gateway: Option<String>,
}

impl Machine {
    /// This machine, whose sandbox ends what it runs once `stop` is asked for.
    pub fn here(stop: &Stop) -> laravel::Result<Machine> {
        let settings = settings();
        Ok(Machine {
            sandbox: sandbox(stop)?,
            docker: uses_docker(),
            public_gateway: e2b::gateway_url(&settings),
            relay_image: settings.relay_image,
            gateway_host: settings.gateway_host,
            gateway_port: settings.gateway_port,
        })
    }

    fn hosted(&self) -> bool {
        self.sandbox.name() == tollgate_core::sandbox::e2b::NAME
    }

    /// The gateway's address as an agent in this machine's sandbox sees it.
    pub fn gateway_url(&self) -> String {
        if self.hosted() {
            self.public_gateway.clone().unwrap_or_default()
        } else if self.docker {
            format!("http://{GATEWAY_HOST}:{GATEWAY_PORT}/api/gateway")
        } else {
            format!("http://127.0.0.1:{}/api/gateway", self.gateway_port)
        }
    }

    /// Runs a prepared agent and returns what it left, with the gateway token removed
    /// from its words. Blocks until the agent ends.
    pub fn run_agent(&self, task: &AgentTask, mut spec: RunSpec) -> laravel::Result<AgentRan> {
        // The network lives exactly as long as the agent's container.
        let _egress = match (task.gateway.is_some(), self.docker) {
            (true, true) => {
                let egress = DockerSandbox::new().egress_network(
                    &Image::pinned(&self.relay_image)?,
                    &self.gateway_host,
                    self.gateway_port,
                )?;
                spec.network = egress.network();
                Some(egress)
            }
            _ => None,
        };
        if task.gateway.is_some() && self.hosted() {
            let url = self.public_gateway.as_deref().ok_or_else(|| {
                laravel::Error::msg(
                    "TOLLGATE_E2B_GATEWAY_URL is not set, so agents in E2B can't reach the model gateway",
                )
            })?;
            spec.network = e2b::gateway_network(url)?;
        }
        // The agent's own copies, never verification's: those start later, for the checks.
        let services = if task.services.is_empty() {
            None
        } else {
            let running = self.sandbox.start_services(&task.services)?;
            running.apply(&mut spec)?;
            Some(running)
        };
        let sandbox = self.sandbox.as_ref();
        let model = task.gateway.as_ref().map(|gateway| gateway.model.as_str());
        let mut finished = match task.agent {
            Agent::Command => Finished::command(sandbox.run(&spec)?),
            Agent::OwnComputer => return Err(laravel::Error::msg("a person runs this agent, never a sandbox")),
            Agent::Cli(cli) => Finished::report(cli.parse(sandbox.run(&spec)?)),
            Agent::Acp => Finished::report(acp::run(sandbox, &spec, &task.ticket, model)?),
        };
        if let Some(gateway) = &task.gateway {
            finished.redact(&gateway.token);
        }
        for password in services.iter().flat_map(RunningServices::passwords) {
            finished.redact(password);
        }
        Ok(AgentRan::new(finished, spec.command.clone(), sandbox))
    }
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

    /// Removes `secret` from what is kept and shown. The agent held it and may have
    /// printed it; by now the run has settled and it no longer works, but it is still
    /// nobody's business.
    fn redact(&mut self, secret: &str) {
        for text in [&mut self.answer, &mut self.failure].into_iter().flatten() {
            *text = text.replace(secret, "[redacted]");
        }
    }
}

/// A failure cut short: an adapter's error is the agent's own words.
fn shortened(failure: &str) -> String {
    let mut short: String = failure.chars().take(500).collect();
    if short.len() < failure.len() {
        short.push('…');
    }
    short
}

/// Opens the model gateway for this run: a token that works only while this run's agent
/// runs, and only for the run's route. The real provider key stays with the gateway.
async fn open_gateway(run: &mut AgentRun, project: &Project, route_name: &str) -> laravel::Result<GatewayGrant> {
    let route = ModelRoute::first_where(
        ModelRoute::organization_id.eq(project.organization_id)
            & ModelRoute::name.eq(route_name)
            & ModelRoute::in_force.eq(true),
    )
    .await?
    .ok_or_else(|| laravel::Error::msg(format!("the model route {route_name:?} no longer exists")))?;
    let token = format!("tgw_{}", laravel::str::random(40));
    update!(run {
        gateway_token_hash: sha256(token.as_bytes()).to_hex()
    })
    .await?;

    journal::record(
        run,
        "gateway.opened",
        json!({ "route": route.name, "model": route.model }),
    )
    .await?;
    Ok(GatewayGrant {
        provider: route.provider,
        model: route.model,
        token,
    })
}

/// Restores a fresh copy of the seal for the agent to work in, with the change it goes on
/// from.
pub async fn prepare_work_tree(run: &AgentRun) -> laravel::Result<PathBuf> {
    let dirs = RunDirs::of(run.id);
    let sealed = sealed(run)?;
    let before = change_before(run).await?;
    task::spawn_blocking(move || -> laravel::Result<PathBuf> {
        let seal = load_seal(&dirs, &sealed)?;
        remove(&dirs.work)?;
        lay_out(&seal, before.as_ref(), &dirs.work)?;
        Ok(dirs.work)
    })
    .await?
}

/// Puts the source an agent starts from at `at`: the seal, or the seal with the change it
/// goes on from.
pub(crate) fn lay_out(seal: &Seal, before: Option<&Patch>, at: &Path) -> tollgate_core::Result<()> {
    match before {
        Some(patch) => patch.apply(seal, at).map(drop),
        None => seal.restore(at).map(drop),
    }
}

/// Checks what the agent changed against the rules and, if they allow it, builds the
/// exact patch. Returns whether the run may go on.
pub async fn inspect(run_id: u64) -> laravel::Result<bool> {
    if is_over(run_id).await? {
        return Ok(false);
    }
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let project = Project::find_or_fail(run.project_id).await?;
    let rules = rules::for_run(&run).await?;
    let mode = run.mode.core();
    let dirs = RunDirs::of(run_id);
    let sealed = sealed(&run)?;

    let scope = rules.scope.clone();
    let (inspection, patch, touched) = task::spawn_blocking(move || -> laravel::Result<_> {
        let seal = load_seal(&dirs, &sealed)?;
        let inspection = scope::inspect(mode, &scope, &seal, &dirs.work)?;
        let patch = if inspection.report.passed() && mode.verifies() {
            Some(Patch::build(&seal, &dirs.work, &inspection, &dirs.scratch)?)
        } else {
            None
        };
        remove(&dirs.work)?;
        let touched = patch
            .as_ref()
            .map(|patch| tollgate_core::security::found_in_change(&inspection.changes, patch));
        Ok((inspection, patch, touched.unwrap_or_default()))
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
    // Rules that are only being tried out are for the whole change.
    if !run.is_part() {
        record_shadows(&run, &project, &inspection.changes).await?;
    }

    if !inspection.report.passed() {
        end(&mut run, RunStatus::Rejected, &violations.join("; ")).await?;
        return Ok(false);
    }
    if let Some(shortening) = run.shortening() {
        let path = shortening.path();
        let written = |change: &tollgate_core::tree::Change| change.path == path && change.after.is_some();
        if !inspection.changes.iter().any(written) {
            let failure = format!("The agent wrote no shorter {path}, so there is nothing to check.");
            end(&mut run, RunStatus::Failed, &failure).await?;
            return Ok(false);
        }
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
        // A part's change is only some of what is checked.
        if !run.is_part() {
            let security = security::with_change(run.security.clone().map(|kept| kept.0), touched)?;
            update!(run {
                security: security.map(laravel::db::Json)
            })
            .await?;
        }
        journal::record(
            &run,
            "patch.built",
            json!({ "patch": patch_hash, "tree": patch_tree, "bytes": patch.bytes().len() }),
        )
        .await?;
    }

    if run.mode == RunMode::Analyze || run.is_part() {
        end(&mut run, RunStatus::Completed, "").await?;
    }
    Ok(true)
}

/// Reruns the required checks on the patched seal in a fresh, offline sandbox.
pub async fn verify(run_id: u64) -> laravel::Result<bool> {
    if is_over(run_id).await? {
        return Ok(false);
    }
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let project = Project::find_or_fail(run.project_id).await?;
    let rules = rules::for_run(&run).await?;
    let stop = Stop::new();
    let sandbox = sandbox(&stop)?;
    if let Some(refusal) = rules.sandbox_refusal(sandbox.name()) {
        end(&mut run, RunStatus::Failed, &refusal).await?;
        return Ok(false);
    }
    if ends_without_docker(&mut run).await? {
        return Ok(false);
    }
    let patch = stored_patch(&run)?;
    let image = Image::pinned(run.image_in(&project))?;
    let board = Board::of(&run, &rules.checks).await?;
    let sandbox = TracedChecks::new(sandbox, &rules.checks).marked_on(&board);
    // Another program may have begun them, if it was away for so long that this one goes on.
    let mut dirs = RunDirs::of(run_id);
    dirs.verify = dirs.root.join(format!("verify-{}", std::process::id()));
    let working = run_checks(&run, &rules, patch, image, dirs, stop, sandbox);
    let report = checking::followed(&board, working).await?;
    if is_over(run_id).await? {
        return Ok(false);
    }
    let report = match report {
        Ok(report) => report,
        Err(tollgate_core::Error::SandboxRefused { reason }) => {
            let failure = format!("The checks need services, and {reason}.");
            end(&mut run, RunStatus::Failed, &failure).await?;
            return Ok(false);
        }
        Err(error) => return Err(error.into()),
    };

    record_report(run_id, &report).await
}

/// Runs the required checks here on the source of `run` with `patch`, until the run is over.
async fn run_checks(
    run: &AgentRun,
    rules: &rules::Rules,
    patch: Patch,
    image: Image,
    dirs: RunDirs,
    stop: Stop,
    sandbox: TracedChecks,
) -> laravel::Result<tollgate_core::Result<Report>> {
    let timeout = Duration::from_secs(settings().check_timeout_seconds);
    let sealed = sealed(run)?;
    let checks = rules.checks.clone();
    let services = rules.services.clone();
    let (dispatch, current) = (tracing::dispatcher::get_default(Clone::clone), tracing::Span::current());

    let working = task::spawn_blocking(move || -> laravel::Result<tollgate_core::Result<Report>> {
        let _dispatch = tracing::dispatcher::set_default(&dispatch);
        let _span = current.enter();
        let seal = load_seal(&dirs, &sealed)?;
        remove(&dirs.verify)?;
        let report = verify::run(
            &sandbox,
            &image,
            &seal,
            &patch,
            &checks,
            &services,
            &dirs.verify,
            timeout,
        );
        remove(&dirs.verify)?;
        Ok(report)
    });
    until_over(run.id, &stop, working).await?
}

/// Runs the required checks here on the source of `run` with only `tests` in it, what its test
/// writer made. Returns their report, or why there is none.
pub(crate) async fn check_tests_alone(run: &AgentRun, tests: &AgentRun) -> laravel::Result<Result<Report, String>> {
    let project = Project::find_or_fail(run.project_id).await?;
    let rules = rules::for_run(run).await?;
    let stop = Stop::new();
    let sandbox = sandbox(&stop)?;
    if let Some(refusal) = rules.sandbox_refusal(sandbox.name()) {
        return Ok(Err(refusal));
    }
    if let Some(problem) = docker_missing().await {
        return Ok(Err(problem));
    }
    // The checks of the whole change may be running by now, in a folder of their own.
    let mut dirs = RunDirs::of(run.id);
    dirs.verify = dirs.root.join("tests-alone");
    let image = Image::pinned(run.image_in(&project))?;
    let sandbox = TracedChecks::new(sandbox, &rules.checks);
    let report = run_checks(run, &rules, stored_patch(tests)?, image, dirs, stop, sandbox).await?;
    Ok(report.map_err(|error| error.to_string()))
}

/// Keeps what the required checks said of `tests` alone, beside what its test writer made. A
/// report that doesn't answer exactly the required checks counts as none. Returns why it was
/// refused, if it was.
pub(crate) async fn keep_tests_alone(
    run: &AgentRun,
    tests: &mut AgentRun,
    report: &Report,
) -> laravel::Result<Result<(), String>> {
    let project = Project::find_or_fail(run.project_id).await?;
    let rules = rules::for_run(run).await?;
    let image = Image::pinned(run.image_in(&project))?;
    if let Err(error) = report.answers(&rules.checks, &rules.services, &image) {
        return Ok(Err(error.to_string()));
    }
    update!(tests {
        report: &StoredReport::from(report),
        report_hash: &report.hash().to_hex(),
    })
    .await?;
    Ok(Ok(()))
}

/// Stores a verification report and ends the run if it failed. A report that doesn't
/// answer exactly the run's required checks, in the project's image, is not stored. When
/// checks failed nobody is told yet: [`retry`] comes next, and tells whoever asked for the
/// change unless another attempt starts.
pub async fn record_report(run_id: u64, report: &Report) -> laravel::Result<bool> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let project = Project::find_or_fail(run.project_id).await?;
    let rules = rules::for_run(&run).await?;
    if report
        .answers(&rules.checks, &rules.services, &Image::pinned(run.image_in(&project))?)
        .is_err()
    {
        let failure =
            "The verification report is for other checks or services than the rules require, or another image.";
        end(&mut run, RunStatus::Failed, failure).await?;
        return Ok(false);
    }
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
        let failure = format!("Required checks failed: {}.", failed.join(", "));
        close(&mut run, RunStatus::Failed, &failure).await?;
        return Ok(false);
    }
    Ok(true)
}

/// The report of an attempt that ended because a required check failed, and for no other
/// reason.
fn failed_report(run: &AgentRun) -> laravel::Result<Option<Report>> {
    let Some(stored) = &run.report else { return Ok(None) };
    let report = Report::try_from(&**stored)?;
    Ok((run.status == RunStatus::Failed && !report.passed()).then_some(report))
}

/// Starts the next attempt at a change whose required checks failed, if the rules let
/// Tollgate do that by itself. It is recorded like any run, for the person who asked for the
/// change, under the rules in force now, from the same commit, with a budget of its own, and
/// told what failed. When none starts, that person is told the run failed, and the journal
/// says why if the rules would have had one.
pub async fn retry(run_id: u64) -> laravel::Result<()> {
    let run = AgentRun::find_or_fail(run_id).await?;
    let Some(report) = failed_report(&run)? else {
        return Ok(());
    };
    let started = AgentRun::query()
        .filter(AgentRun::previous_run_id.eq(run.id))
        .exists()
        .await?;
    if started {
        return Ok(());
    }
    let refused = match may_retry(&run).await {
        Ok(Ok(())) => match Box::pin(next_after(&run, &report)).await {
            Ok((next, on_workers)) => {
                journal::record(
                    &run,
                    "retried",
                    json!({ "next": next.id, "attempt": next.attempt, "report": run.report_hash }),
                )
                .await?;
                // The terminal that handed the last attempt over offers this one next.
                let patience = Duration::from_secs(20);
                return Box::pin(launch_beside(next, on_workers, patience)).await;
            }
            Err(error) => Some(error.to_string()),
        },
        Ok(Err(NoRetry::Off)) => None,
        Ok(Err(why)) => Some(why.to_string()),
        Err(error) => Some(error.to_string()),
    };
    if let Some(reason) = refused {
        journal::record(&run, "not_retried", json!({ "reason": reason })).await?;
    }
    notifications::run_stopped(&run, RunStatus::Failed).await;
    Ok(())
}

/// Whether the trust core lets Tollgate try `run`, whose required checks failed, again by
/// itself. Both the rules it started with and the ones in force now must let it, so turning
/// it off stops it at once.
async fn may_retry(run: &AgentRun) -> laravel::Result<Result<(), NoRetry>> {
    let same_change = match run.previous_run_id {
        Some(previous) => {
            let previous = AgentRun::find_or_fail(previous).await?;
            previous.patch_hash.is_some()
                && previous.patch_hash == run.patch_hash
                && failed_report(&previous)?.is_some()
        }
        None => false,
    };
    let failed = FailedAttempt {
        number: u32::try_from(run.attempt).unwrap_or(u32::MAX),
        checks_failed: true,
        same_change,
    };
    let project = Project::find_or_fail(run.project_id).await?;
    let now = rules::combine_for(&rules::in_force(&project).await?, run.improvement)?;
    for rules in [rules::for_run(run).await?, now] {
        if let Err(why) = rules.automatic.may_retry(&rules.review, &failed) {
            return Ok(Err(why));
        }
    }
    Ok(Ok(()))
}

/// Records the attempt after `run`, whose required checks failed with `report`.
async fn next_after(run: &AgentRun, report: &Report) -> laravel::Result<(AgentRun, bool)> {
    let mut failed = automatic::failed_checks(report);
    // What failed on the pull request still has to pass.
    if run.by_itself == Some(ByItself::AnsweredRequest)
        && let (Some(failed), Some(there)) = (&mut failed, &run.failed_checks)
    {
        failed.push_str(&format!("\n{there}"));
    }
    let notes = run.notes.clone();
    Box::pin(attempt_after(
        run,
        ByItself::FailedChecks,
        notes,
        failed,
        run.updates_run_id,
        true,
    ))
    .await
}

/// Records the attempt after `run`, whose delivered change was answered on its pull request
/// with comments, in `notes`, or `failed` checks. Notes from before hold until new ones.
/// Returns it with whether workers run it, for [`launch_beside`].
pub(crate) async fn follow_up(
    run: &AgentRun,
    notes: Option<String>,
    failed: Option<String>,
) -> laravel::Result<(AgentRun, bool)> {
    let keeps_tests = notes.is_none();
    let notes = notes.or_else(|| run.notes.clone());
    Box::pin(attempt_after(
        run,
        ByItself::AnsweredRequest,
        notes,
        failed,
        Some(run.id),
        keeps_tests,
    ))
    .await
}

/// Records the attempt after `run` that Tollgate starts by itself, for the person who asked
/// for the change, if they still may start runs. With `keeps_tests` nobody asked for anything
/// new, so the tests another agent wrote stay as they are.
async fn attempt_after(
    run: &AgentRun,
    why: ByItself,
    notes: Option<String>,
    failed_checks: Option<String>,
    updates: Option<u64>,
    keeps_tests: bool,
) -> laravel::Result<(AgentRun, bool)> {
    let project = Project::find_or_fail(run.project_id).await?;
    let requester = User::find_or_fail(run.requested_by_id).await?;
    if !requester.can(ProjectPolicy::start_run, &project).await? {
        return Err(laravel::abort_with(
            403,
            format!("{} may no longer start runs in this project.", requester.name),
        ));
    }
    let base_commit = sealed(run)?.base_commit;
    let rules = rules_after(run, &project).await?;
    let next = NextAttempt {
        previous: run.id,
        number: run.attempt + 1,
        notes,
        failed_checks,
        base_commit,
        updates,
        carries_on: carries_on(run, &rules)?,
        in_terminal: run.in_terminal,
        tests_from: match keeps_tests {
            true => teams::tests_of(run, &rules).await?,
            false => None,
        },
    };
    let again = NewRun {
        by_itself: Some(why),
        ..same_again(run)
    };
    record(&project, &requester, again, Some(next), run.follows_run_id, &[], None).await
}

/// Another run for `run`'s change, asked for as it was.
fn same_again(run: &AgentRun) -> NewRun {
    NewRun {
        ticket: run.ticket.clone(),
        mode: run.mode,
        // The next attempt starts from the usual agent and keeps its change's draw.
        agent: run
            .challenger
            .as_ref()
            .map_or_else(|| run.agent.clone(), |draw| draw.0.usual_agent.clone()),
        base_ref: Some(run.base_ref.clone()),
        ticket_source: run.ticket_source.as_ref().map(|source| source.0.clone()),
        improvement: run.improvement,
        by_itself: None,
        // One agent goes on from what a team made.
        team: None,
        tests_first: run.tests_first,
        // What the attempt before was about is told anyway.
        security: Vec::new(),
    }
}

/// Builds the candidate a human will approve, and returns its hash.
pub async fn propose_candidate(run_id: u64) -> laravel::Result<String> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let Assessed {
        candidate, assessment, ..
    } = assess(&run).await?;
    let hash = candidate.hash().to_hex();
    let review = Review {
        risk: Some(StoredAssessment::from(&assessment)),
        ..review(&run).await?
    };

    // The step may run twice, and has proposed the change already the second time.
    let open = [RunStatus::Running, RunStatus::AwaitingApproval];
    let going = AgentRun::query().filter(AgentRun::id.eq(run_id) & AgentRun::status.is_in(open));
    let proposed = update!(going {
        candidate_hash: Some(hash.clone()),
        rules_fingerprint: Some(candidate.rules.to_hex()),
        review: Some(laravel::db::Json(review)),
        status: RunStatus::AwaitingApproval,
    })
    .await?;
    if proposed == 0 {
        return Err(laravel::abort_with(
            409,
            "This run ended before its change could be proposed.",
        ));
    }
    run = AgentRun::find_or_fail(run_id).await?;
    journal::record(&run, "candidate.proposed", json!({ "candidate": hash })).await?;
    notifications::change_waiting(&run, &assessment).await;

    Ok(hash)
}

/// Who owns the changed paths, from the CODEOWNERS file in the sealed base revision, and
/// what the target branch requires. Neither can fail the run: the code host enforces its
/// own rules on the pull request whatever this shows.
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
    if project.code_host != CodeHost::Local {
        let rules = match Connection::for_project(&project).await {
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
    Ok(assess(run).await?.candidate)
}

/// A change as it is stored, rebuilt to be decided on.
pub struct Assessed {
    /// The candidate, as [`rebuild_candidate`] rebuilds it.
    pub candidate: Candidate,
    /// What its approval needs under the run's review rules.
    pub assessment: Assessment,
    seal: Seal,
}

/// Rebuilds the run's change from what is stored, every file of its sealed source included.
/// The trust core refuses a stored change list that isn't exactly the verified patch's, so
/// the score can't be talked down by editing it, and the candidate binds the reviewers'
/// verdicts, so an approval is for the findings it was shown.
pub async fn assess(run: &AgentRun) -> laravel::Result<Assessed> {
    assess_on(run, load_seal).await
}

/// The same for a page, which only shows the change: it goes by the list made when the source
/// was sealed, because reading a big repository again each time takes seconds. Nothing is
/// approved or delivered by it.
pub async fn assess_for_page(run: &AgentRun) -> laravel::Result<Assessed> {
    assess_on(run, listed_seal).await
}

async fn assess_on(run: &AgentRun, seal: fn(&RunDirs, &Sealed) -> laravel::Result<Seal>) -> laravel::Result<Assessed> {
    let rules = rules::for_run(run).await?;
    let patch = stored_patch(run)?;
    let changes = rules::stored_changes(run)?;
    let verdicts = reviewers::verdicts(run).await?;
    let security = security::counted(run, &rules, patch.tree()).await?;
    let Some(stored) = &run.report else {
        return Err(laravel::abort_with(409, "This run has not been verified."));
    };
    let report = Report::try_from(&**stored)?;
    if let Some(refusal) = rules.sandbox_refusal(&report.sandbox) {
        return Err(laravel::abort_with(409, refusal));
    }
    let dirs = RunDirs::of(run.id);
    let sealed = sealed(run)?;
    let agent = agent_identity(run);
    let requested_by = requester_identity(run);
    let attempt = attempt_of(run).await?;

    task::spawn_blocking(move || -> laravel::Result<Assessed> {
        let seal = seal(&dirs, &sealed)?;
        let candidate = Candidate::assemble(&seal, &patch, &report, rules.fingerprint, &agent, &requested_by)?;
        let assessment = rules.review.assess_checked(
            &seal.manifest,
            &changes,
            &patch,
            rules.checks.len(),
            &verdicts,
            security.as_ref(),
        )?;
        Ok(Assessed {
            candidate: candidate.reviewed(assessment.verdicts()).attempted(attempt),
            assessment,
            seal,
        })
    })
    .await?
}

/// What a later attempt's candidate binds: its number, what it was told, and the candidate
/// that was sent back or the report that failed. `None` for a first attempt.
async fn attempt_of(run: &AgentRun) -> laravel::Result<Option<Attempt>> {
    let Some(previous) = run.previous_run_id else {
        return Ok(None);
    };
    let previous = AgentRun::find_or_fail(previous).await?;
    let number = u32::try_from(run.attempt).unwrap_or_default();
    if run.by_itself == Some(ByItself::AnsweredRequest) {
        let Some(delivered) = previous.candidate_hash.as_deref().and_then(Digest::from_hex) else {
            return Err(laravel::abort_with(
                409,
                "The attempt this one answers has no candidate.",
            ));
        };
        let (notes, failed) = (run.notes.as_deref(), run.failed_checks.as_deref());
        return Ok(Some(Attempt::after_delivery(delivered, number, notes, failed)?));
    }
    if let Some(told) = &run.failed_checks {
        let Some(report) = failed_report(&previous)? else {
            return Err(laravel::abort_with(
                409,
                "The attempt this one answers has no failed report.",
            ));
        };
        return Ok(Some(Attempt::after_failed_checks(
            report.hash(),
            number,
            run.notes.as_deref(),
            told,
        )?));
    }
    let Some(notes) = &run.notes else {
        return Err(laravel::abort_with(409, "This attempt has lost the notes it answers."));
    };
    let Some(sent_back) = previous.candidate_hash.as_deref().and_then(Digest::from_hex) else {
        return Err(laravel::abort_with(
            409,
            "The attempt this one answers has no candidate.",
        ));
    };
    Ok(Some(Attempt::after(sent_back, number, notes)?))
}

/// The confirmation code for a run waiting on approval.
pub async fn confirmation_code(run: &AgentRun) -> laravel::Result<String> {
    Ok(rebuild_candidate(run).await?.confirmation_code())
}

/// Whether the core would let `user` approve this run's change, before a code is typed,
/// and they haven't approved it already. Role checks are the policy's job; this answers
/// the separation-of-duties question.
pub async fn may_approve(run: &AgentRun, user: &User) -> laravel::Result<bool> {
    if let Some(hash) = &run.candidate_hash
        && has_approved(run, hash, user).await?
    {
        return Ok(false);
    }
    Ok(is_theirs(run, &rules::for_run(run).await?, user))
}

/// Whether the core would let `user` approve what comes of a run under `rules`, its own,
/// however far it is.
pub fn is_theirs(run: &AgentRun, rules: &Rules, user: &User) -> bool {
    policy_of(rules)
        .permits(
            &user_identity(user.id),
            &user_identity(run.requested_by_id),
            &agent_identity(run),
        )
        .is_ok()
}

async fn approval_policy(run: &AgentRun) -> laravel::Result<ApprovalPolicy> {
    rules::for_run(run).await.map(|rules| policy_of(&rules))
}

fn policy_of(rules: &Rules) -> ApprovalPolicy {
    ApprovalPolicy {
        requester_may_approve: rules.requester_may_approve,
    }
}

async fn has_approved(run: &AgentRun, candidate: &str, user: &User) -> laravel::Result<bool> {
    let approvals = Approval::query()
        .filter(
            Approval::agent_run_id.eq(run.id)
                & Approval::candidate_hash.eq(candidate)
                & Approval::approver_id.eq(user.id),
        )
        .count()
        .await?;
    Ok(approvals > 0)
}

/// The person `user_id`, who has `role` in the organization of `project`, as someone whose
/// approval of `run` counts. Not someone who doesn't approve changes there, or whom `policy`
/// doesn't let approve this run, or who doesn't see the project.
async fn as_approver(
    run: &AgentRun,
    project: &Project,
    policy: ApprovalPolicy,
    user_id: u64,
    role: Role,
) -> laravel::Result<Option<Approver>> {
    let id = user_identity(user_id);
    let permitted = policy
        .permits(&id, &requester_identity(run), &agent_identity(run))
        .is_ok();
    if role.counts_as().is_empty() || !permitted || !project.is_seen_by(user_id, role).await? {
        return Ok(None);
    }
    let roles = role.counts_as().iter().map(|role| role.to_string()).collect();
    Ok(Some(Approver { id, roles }))
}

/// The approvals of `candidate` that count, oldest first, each with the role of who gave it,
/// and those people. Roles are read as they are now, not as they were when the approval was
/// given.
async fn counted_approvals(
    run: &AgentRun,
    candidate: &str,
    policy: ApprovalPolicy,
) -> laravel::Result<(Vec<(Approval, Role)>, Vec<Approver>)> {
    let project = Project::find_or_fail(run.project_id).await?;
    let approvals = Approval::query()
        .filter(Approval::agent_run_id.eq(run.id) & Approval::candidate_hash.eq(candidate))
        .order_by(Approval::id.asc())
        .get()
        .await?;
    let (mut counted, mut approvers) = (Vec::new(), Vec::new());
    for approval in approvals {
        let Some(role) = Membership::role_of(project.organization_id, approval.approver_id).await? else {
            continue;
        };
        if let Some(approver) = as_approver(run, &project, policy, approval.approver_id, role).await? {
            approvers.push(approver);
            counted.push((approval, role));
        }
    }
    Ok((counted, approvers))
}

/// A requirement the change doesn't meet yet, and whose approval would count toward it.
#[derive(Debug, Serialize)]
pub struct Needed {
    #[serde(flatten)]
    pub requirement: StoredRequirement,
    pub people: Vec<serde_json::Value>,
}

/// The requirements this run's change doesn't meet yet, for the run page. Empty once it
/// is no longer waiting for approval.
pub async fn still_needed(run: &AgentRun, assessment: &Assessment) -> laravel::Result<Vec<Needed>> {
    let Some(hash) = run.candidate_hash.as_deref() else {
        return Ok(Vec::new());
    };
    let policy = approval_policy(run).await?;
    let (_, approvers) = counted_approvals(run, hash, policy).await?;
    let shortfalls = assessment.shortfalls(&approvers);
    let mut needed: Vec<Needed> = shortfalls
        .iter()
        .map(|shortfall| Needed {
            requirement: StoredRequirement::from(shortfall),
            people: Vec::new(),
        })
        .collect();
    let project = Project::find_or_fail(run.project_id).await?;
    let members = Membership::query()
        .filter(Membership::organization_id.eq(project.organization_id))
        .get()
        .await?;
    let mut able = BTreeMap::new();
    for member in members {
        if let Some(person) = as_approver(run, &project, policy, member.user_id, member.role).await? {
            able.insert(member.user_id, person);
        }
    }
    let mut users = User::query()
        .filter(User::id.is_in(able.keys().copied().collect::<Vec<_>>()))
        .get()
        .await?;
    users.sort_by_key(|user| user.name.to_lowercase());
    for user in &users {
        let lowered = assessment.lowered_by(&approvers, &able[&user.id]);
        for (one, _) in needed.iter_mut().zip(lowered).filter(|(_, lowers)| *lowers) {
            one.people.push(people::named(user));
        }
    }
    Ok(needed)
}

/// What is still needed, in words: "1 more approval from a chief engineer, for changes
/// to migrations/**".
pub fn describe(shortfalls: &[Shortfall]) -> String {
    let parts: Vec<String> = shortfalls
        .iter()
        .map(|shortfall| {
            let requirement = &shortfall.requirement;
            let more = requirement.approvals - shortfall.have;
            let approvals = if more == 1 { "approval" } else { "approvals" };
            let from = requirement
                .role
                .as_deref()
                .map(|role| {
                    let a = if role.starts_with(['a', 'e']) { "an" } else { "a" };
                    format!(" from {a} {}", role.replace('_', " "))
                })
                .unwrap_or_default();
            format!("{more} more {approvals}{from}, for {}", requirement.reason)
        })
        .collect();
    parts.join("; ")
}

pub const NOT_WHAT_WAS_CHECKED: &str = "The stored change no longer matches the one that was verified.";

/// Records a human approval of the exact candidate. Once the approvals meet every
/// requirement of the run's review rules, the run is approved and resumed. Returns what
/// is still needed. Callers authorize; this checks the typed code, who may approve, and that
/// the approver looked at each security point that is open: `looked_at` holds their keys.
pub async fn approve(
    run: &AgentRun,
    approver: &User,
    typed_code: &str,
    looked_at: &[String],
) -> laravel::Result<Vec<Shortfall>> {
    if run.status != RunStatus::AwaitingApproval {
        return Err(laravel::abort_with(409, "This run is not waiting for approval."));
    }
    let Assessed {
        candidate, assessment, ..
    } = assess(run)
        .await
        .map_err(|error| match error.downcast_ref::<tollgate_core::Error>() {
            Some(refused) => laravel::abort_with(409, format!("{NOT_WHAT_WAS_CHECKED} {refused}")),
            None => error,
        })?;
    let hash = candidate.hash().to_hex();
    if run.candidate_hash.as_deref() != Some(hash.as_str()) {
        return Err(laravel::abort_with(409, NOT_WHAT_WAS_CHECKED));
    }
    let token = approval_token(run.id, &hash);
    if workflow::waiting_for(&token).await?.is_none() {
        return Err(laravel::abort_with(409, "No run is waiting for this approval."));
    }

    if has_approved(run, &hash, approver).await? {
        return Err(laravel::abort_with(409, "You have already approved this change."));
    }

    let policy = approval_policy(run).await?;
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
    let check = security::to_look_at(run, &assessment).await?;
    if check
        .as_ref()
        .is_some_and(|check| !check.not_looked_at(looked_at).is_empty())
    {
        invalid!(looked_at => "Look at each open point of the security check first, and tick it.");
    }

    let approval = create!(Approval {
        agent_run_id: run.id,
        approver_id: approver.id,
        candidate_hash: grant.candidate.to_hex(),
        created_at: laravel::now(),
    })
    .await?;

    // Counted after this approval is saved, so of two people approving at once at least
    // one sees both approvals.
    let (_, approvers) = counted_approvals(run, &hash, policy).await?;
    let still_needed = assessment.shortfalls(&approvers);
    // Only the approval that moves the run on resumes it.
    let moved = if still_needed.is_empty() {
        let waiting =
            AgentRun::query().filter(AgentRun::id.eq(run.id) & AgentRun::status.eq(RunStatus::AwaitingApproval));
        update!(waiting {
            status: RunStatus::Approved
        })
        .await?
            > 0
    } else {
        false
    };
    let remaining: Vec<StoredRequirement> = still_needed.iter().map(StoredRequirement::from).collect();
    let mut entry =
        json!({ "approver": grant.approver, "candidate": hash, "approval": approval.id, "still_needed": remaining });
    if let Some(check) = &check {
        entry["security"] = json!({ "check": check.hash().to_hex(), "looked_at": check.to_look_at() });
    }
    journal::record(run, if moved { "approved" } else { "approval.recorded" }, entry).await?;

    if moved {
        let decision = Decision {
            approval_id: Some(approval.id),
        };
        let deliver = async move { workflow::resume(token, decision).await.map(drop) };
        beside(deliver, Duration::from_secs(1)).await?;
    }

    Ok(still_needed)
}

/// Carries what a person decided to its end, also when the page they decided on is closed
/// meanwhile.
pub async fn carry_out<T: Send + 'static>(
    decision: impl Future<Output = laravel::Result<T>> + Send + 'static,
) -> laravel::Result<T> {
    task::spawn(decision).await?
}

/// Declines the change waiting for approval: the run ends with who declined it and why,
/// and its workflow stops without delivering. Callers authorize. Anyone who may approve
/// changes may decline one, the requester included, because declining only ever stops
/// work; whoever gets there first between the last approval and a decline wins.
pub async fn decline(run: &AgentRun, by: &User, reason: &str) -> laravel::Result<()> {
    let candidate = match (&run.status, &run.candidate_hash) {
        (RunStatus::AwaitingApproval, Some(candidate)) => candidate.clone(),
        _ => return Err(laravel::abort_with(409, "This run is not waiting for approval.")),
    };
    let token = approval_token(run.id, &candidate);
    if workflow::waiting_for(&token).await?.is_none() {
        return Err(laravel::abort_with(409, "No run is waiting for this approval."));
    }
    let waiting = AgentRun::query().filter(AgentRun::id.eq(run.id) & AgentRun::status.eq(RunStatus::AwaitingApproval));
    let claimed = update!(waiting {
        status: RunStatus::Declined
    })
    .await?;
    if claimed == 0 {
        return Err(laravel::abort_with(409, "This run is no longer waiting for approval."));
    }

    let mut run = AgentRun::find_or_fail(run.id).await?;
    journal::record(
        &run,
        "declined",
        json!({ "by": user_identity(by.id), "candidate": candidate, "reason": reason }),
    )
    .await?;
    end(&mut run, RunStatus::Declined, reason).await?;
    workflow::resume(token, Decision { approval_id: None }).await?;
    Ok(())
}

/// Sends the change waiting for approval back to its agent with `notes`. The run ends as
/// sent back, and the next attempt starts as a run of its own, under the rules in force
/// now, from the same commit, with the notes in its task. Callers authorize, as for
/// declining. Refused once the change has had the attempts its rules allow.
pub async fn send_back(run: &AgentRun, by: &User, notes: &str) -> laravel::Result<AgentRun> {
    let candidate = match (&run.status, &run.candidate_hash) {
        (RunStatus::AwaitingApproval, Some(candidate)) => candidate.clone(),
        _ => return Err(laravel::abort_with(409, "This run is not waiting for approval.")),
    };
    let review = rules::for_run(run).await?.review;
    let attempt = u32::try_from(run.attempt).unwrap_or(u32::MAX);
    if !review.may_send_back(attempt) {
        invalid!(notes => format!(
            "This is attempt {attempt} of the {} the rules allow, so it can't be sent back again. Approve the change or decline it.",
            review.attempts()
        ));
    }
    let base_commit = sealed(run)?.base_commit;
    let project = Project::find_or_fail(run.project_id).await?;
    let carries_on = carries_on(run, &rules_after(run, &project).await?)?;
    let token = approval_token(run.id, &candidate);
    if workflow::waiting_for(&token).await?.is_none() {
        return Err(laravel::abort_with(409, "No run is waiting for this approval."));
    }
    let waiting = AgentRun::query().filter(AgentRun::id.eq(run.id) & AgentRun::status.eq(RunStatus::AwaitingApproval));
    let claimed = update!(waiting {
        status: RunStatus::SentBack
    })
    .await?;
    if claimed == 0 {
        return Err(laravel::abort_with(409, "This run is no longer waiting for approval."));
    }
    let requester = User::find_or_fail(run.requested_by_id).await?;
    let next = NextAttempt {
        previous: run.id,
        number: run.attempt + 1,
        notes: Some(notes.to_string()),
        failed_checks: None,
        base_commit,
        updates: run.updates_run_id,
        carries_on,
        in_terminal: run.in_terminal,
        // The notes may be about the tests, so whoever writes those reads them first.
        tests_from: None,
    };
    let (next, on_workers) = match record(
        &project,
        &requester,
        same_again(run),
        Some(next),
        run.follows_run_id,
        &[],
        None,
    )
    .await
    {
        Ok(recorded) => recorded,
        Err(error) => {
            // The next attempt can't start, so nothing has moved on: the change waits for
            // a decision again.
            let sent = AgentRun::query().filter(AgentRun::id.eq(run.id) & AgentRun::status.eq(RunStatus::SentBack));
            update!(sent {
                status: RunStatus::AwaitingApproval
            })
            .await?;
            return Err(error);
        }
    };

    let mut run = AgentRun::find_or_fail(run.id).await?;
    journal::record(
        &run,
        "sent_back",
        json!({ "by": user_identity(by.id), "candidate": candidate, "notes": notes, "next": next.id }),
    )
    .await?;
    end(&mut run, RunStatus::SentBack, "").await?;
    workflow::resume(token, Decision { approval_id: None }).await?;
    launch_beside(next.clone(), on_workers, AT_ONCE).await?;
    Ok(next)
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

    let checked = async {
        let change = Box::pin(assess(&run)).await?;
        grant.check(&change.candidate)?;
        let approvals = Box::pin(approvals_to_deliver(&run, &change)).await?;
        Ok::<_, laravel::Error>((change, approvals))
    };
    let (change, approvals) = match checked.await {
        Ok(checked) => checked,
        Err(error) => {
            let reason = error.to_string();
            update!(run {
                status: RunStatus::Blocked,
                failure: &reason
            })
            .await?;
            journal::record(&run, "delivery.refused", json!({ "reason": reason })).await?;
            cleanup(run_id);
            notifications::run_stopped(&run, RunStatus::Blocked).await;
            return Ok(false);
        }
    };

    let patch = stored_patch(&run)?;
    let dirs = RunDirs::of(run_id);
    let patched = dirs.delivery.clone();
    let published = RunDirs::delivered_patch(run_id);
    let target = published.clone();
    let Assessed { assessment, seal, .. } = change;
    let commit_base = seal.base_commit.clone();
    task::spawn_blocking(move || -> laravel::Result<()> {
        remove(&dirs.delivery)?;
        // Refused unless the copy it is applied to is the sealed source, byte for byte.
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
        match deliver_to_code_host(&run, &project, &commit_base, &approval.candidate_hash, &patched).await {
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
    if let (Some(earlier), Some(delivered)) = (run.updates_run_id, &record) {
        Box::pin(replace(&run, earlier, delivered)).await?;
    }
    // The change is delivered either way; a run without evidence says why.
    if let Err(error) = Box::pin(evidence::issue(run_id, &approval, &approvals, &assessment)).await {
        journal::record(&run, "evidence.failed", json!({ "reason": error.to_string() })).await?;
    }
    cleanup(run_id);
    if let Some(delivered) = &record {
        Box::pin(announce(
            &run,
            format!(
                "Tollgate run #{} was approved. Its pull request: {}",
                run.id, delivered.url
            ),
        ))
        .await?;
    }

    Ok(true)
}

/// Marks the delivered run `earlier` as gone on in `run`, whose change its request holds now,
/// so the request's end is counted once. The proposal it answers goes on with it.
async fn replace(run: &AgentRun, earlier: u64, delivered: &DeliveryRecord) -> laravel::Result<()> {
    let mut earlier = AgentRun::find_or_fail(earlier).await?;
    update!(earlier {
        outcome: Some(laravel::db::Json(crate::integrations::Outcome {
            state: OutcomeState::Updated,
            at: laravel::now().timestamp(),
            head: Some(delivered.commit.clone()),
        }))
    })
    .await?;
    let proposals = Improvement::query().filter(Improvement::agent_run_id.eq(earlier.id));
    update!(proposals {
        agent_run_id: Some(run.id)
    })
    .await?;
    journal::record(
        &earlier,
        "delivery.updated",
        json!({ "by": run.id, "commit": delivered.commit }),
    )
    .await?;
    Ok(())
}

/// Every approval of the current candidate, checked again by the core, once together
/// they still meet the review rules: delivery doesn't take the approval step's word.
async fn approvals_to_deliver(run: &AgentRun, change: &Assessed) -> laravel::Result<Vec<(Approval, Role)>> {
    let hash = change.candidate.hash().to_hex();
    let (approvals, approvers) = counted_approvals(run, &hash, approval_policy(run).await?).await?;
    for (approval, _) in &approvals {
        let grant = Grant {
            candidate: digest(&approval.candidate_hash, "approval")?,
            approver: user_identity(approval.approver_id),
            approved_at: 0,
        };
        grant.check(&change.candidate)?;
    }
    let short = change.assessment.shortfalls(&approvers);
    if !short.is_empty() {
        return Err(laravel::Error::msg(format!(
            "The approvals no longer meet the review rules. Still needed: {}.",
            describe(&short)
        )));
    }
    Ok(approvals)
}

/// Whether the change's request opens ready for review, as the trust core decides.
async fn opens_ready(run: &AgentRun, project: &Project) -> laravel::Result<bool> {
    let alone = Organization::people_of(project.organization_id).await?.alone();
    Ok(rules::for_run(run).await?.request.opens_as(alone) == OpensAs::Ready)
}

async fn deliver_to_code_host(
    run: &AgentRun,
    project: &Project,
    base_commit: &str,
    candidate: &str,
    patched: &Path,
) -> laravel::Result<crate::integrations::DeliveryRecord> {
    let connection = Connection::for_project(project).await?;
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

    // Only its number: the other project may be one the people here can't see.
    if let Some(follows) = run.follows_run_id {
        body.push_str(&format!("\n\nMerge this after the change in Tollgate run #{follows}."));
    }

    let ready = Box::pin(opens_ready(run, project)).await?;
    let proposal = Proposal {
        run_id: run.id,
        base_commit,
        title: &title,
        body: &body,
        ready,
        onto: None,
    };
    let earlier = match run.updates_run_id {
        Some(id) => Some(AgentRun::find_or_fail(id).await?),
        None => None,
    };
    let delivered = match &earlier {
        None => Box::pin(code_host::deliver(&connection, project, &proposal, &changes, patched)).await?,
        Some(earlier) => {
            let (Some(delivery), Some(before)) = (&earlier.delivery, &earlier.changes) else {
                return Err(laravel::Error::msg("the run it goes on from has no delivery"));
            };
            let before = Earlier {
                delivery: &delivery.0,
                changes: &before.0,
            };
            Box::pin(code_host::update(
                &connection,
                project,
                &proposal,
                &before,
                &changes,
                patched,
            ))
            .await?
        }
    };
    if let Err(error) = Box::pin(outside_checks::delivered(
        &connection,
        project,
        run,
        &delivered,
        candidate,
    ))
    .await
    {
        journal::record(run, "status.failed", json!({ "reason": error.to_string() })).await?;
    }
    Ok(delivered)
}

/// Posts a message on the run's ticket, if it came from a tracker. A tracker being down never
/// fails a run; the journal records the miss.
async fn announce(run: &AgentRun, message: String) -> laravel::Result<()> {
    let Some(source) = run
        .ticket_source
        .as_ref()
        .filter(|source| source.provider.takes_comments())
    else {
        return Ok(());
    };
    let project = Project::find_or_fail(run.project_id).await?;
    let posted = match Connection::for_ticket(&project, source.provider, &source.reference).await {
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

/// What a run may be when a person stops it. One that waits for approval is declined
/// instead, and an approved one is already on its way.
const STOPPABLE: [RunStatus; 3] = [RunStatus::Queued, RunStatus::Running, RunStatus::AwaitingPlan];

const FINISHED: [RunStatus; 8] = [
    RunStatus::Rejected,
    RunStatus::Failed,
    RunStatus::Completed,
    RunStatus::Delivered,
    RunStatus::Blocked,
    RunStatus::Declined,
    RunStatus::SentBack,
    RunStatus::Stopped,
];

pub fn is_finished(status: RunStatus) -> bool {
    FINISHED.contains(&status)
}

/// Whether a person may stop a run that is at `status`.
pub fn may_stop(status: RunStatus) -> bool {
    STOPPABLE.contains(&status)
}

/// How often a stage at work looks whether its run was stopped.
const LOOK_AGAIN_SECONDS: i64 = 2;

/// Stops a run that is queued or at work. It ends at once: its budget settles, so its
/// agent can spend nothing more, a worker's job for it is called off, and nothing after the
/// stage under way runs. That stage notices within a few seconds and kills what it runs.
/// Stopping one part of a team stops the team. Callers authorize.
pub async fn stop(run: &AgentRun, by: &User) -> laravel::Result<()> {
    if let Some(team) = run.team_run_id {
        return Box::pin(stop(&AgentRun::find_or_fail(team).await?, by)).await;
    }
    let going = AgentRun::query().filter(AgentRun::id.eq(run.id) & AgentRun::status.is_in(STOPPABLE));
    if update!(going {
        status: RunStatus::Stopped
    })
    .await?
        == 0
    {
        return Err(laravel::abort_with(
            409,
            "This run isn't at work any more, so there is nothing to stop.",
        ));
    }
    let mut run = AgentRun::find_or_fail(run.id).await?;
    journal::record(&run, "stopped", json!({ "by": user_identity(by.id) })).await?;
    coordinator::call_off(&run).await?;
    end(&mut run, RunStatus::Stopped, &format!("{} stopped this run.", by.name)).await?;
    if let Some(workflow_run) = run.workflow_run_id {
        workflow::cancel(workflow_run)
            .reason("a person stopped the run")
            .await?;
    }
    Ok(())
}

/// Ends every run that isn't over, because what they worked on is gone. Returns how many.
pub(crate) async fn end_unfinished(why: &str) -> laravel::Result<usize> {
    let open = AgentRun::query().filter(AgentRun::status.is_not_in(FINISHED));
    let runs = open.order_by(AgentRun::id.asc()).get().await?;
    let mut ended = 0;
    for mut run in runs {
        coordinator::call_off(&run).await?;
        let closed = match close(&mut run, RunStatus::Stopped, why).await {
            Ok(closed) => closed,
            // Nothing can be added to a journal that was changed. The run is over all the same.
            Err(error) => {
                tracing::warn!(%error, run = run.id, "a run ended, and its journal can't say so");
                budgets::settle(&run).await?;
                budgets::settle_reviewers(&run).await?;
                cleanup(run.id);
                true
            }
        };
        ended += usize::from(closed);
    }
    Ok(ended)
}

/// Gives `run` its last status before [`close`] ends it, unless it ended already. Returns
/// whether it did, so two that stop it at once don't both end it.
pub(crate) async fn claim(run: &AgentRun, status: RunStatus) -> laravel::Result<bool> {
    let open = AgentRun::query().filter(AgentRun::id.eq(run.id) & AgentRun::status.is_not_in(FINISHED));
    Ok(update!(open { status }).await? > 0)
}

/// Whether a run ended while one of its stages was at work or about to start: a person
/// stopped it. Whatever the stage left on disk goes, because the run's own cleanup may
/// have been before it.
pub(crate) async fn is_over(run_id: u64) -> laravel::Result<bool> {
    let over = is_finished(AgentRun::find_or_fail(run_id).await?.status);
    if over {
        cleanup(run_id);
    }
    Ok(over)
}

/// Waits for `working`, and asks `stop` once the run ends some other way. The run is read
/// again every couple of seconds, since it may be stopped from another process. This computer
/// stays awake meanwhile, if it can be kept so. It asks `stop` as well when nobody waits any
/// more, because another program went on with a run that slept here.
pub(crate) async fn until_over<T>(run_id: u64, stop: &Stop, working: impl Future<Output = T>) -> T {
    until(is_finished, run_id, stop, working).await
}

/// The same, for work that is worth nothing once the run is `past` it.
pub(crate) async fn until<T>(
    past: fn(RunStatus) -> bool,
    run_id: u64,
    stop: &Stop,
    working: impl Future<Output = T>,
) -> T {
    let _awake = Awake::hold();
    let mut left = StopsOnceLeft(Some(stop));
    let mut working = std::pin::pin!(working);
    loop {
        task::select! {
            done = &mut working => {
                left.0 = None;
                return done;
            }
            () = task::sleep(LOOK_AGAIN_SECONDS.seconds()) => {
                match AgentRun::find(run_id).await {
                    Ok(Some(run)) if past(run.status) => stop.ask(),
                    Ok(_) => {}
                    Err(error) => tracing::warn!(%error, run = run_id, "could not look whether a run was stopped"),
                }
            }
        }
    }
}

struct StopsOnceLeft<'a>(Option<&'a Stop>);

impl Drop for StopsOnceLeft<'_> {
    fn drop(&mut self) {
        if let Some(stop) = self.0 {
            stop.ask();
        }
    }
}

pub fn stored_patch(run: &AgentRun) -> laravel::Result<Patch> {
    let (Some(bytes), Some(tree)) = (&run.patch, &run.patch_tree) else {
        return Err(laravel::abort_with(409, "This run has no patch."));
    };
    Ok(Patch::new(bytes.clone(), digest(tree, "patch tree")?))
}

pub(crate) fn user_identity(user_id: u64) -> String {
    format!("user:{user_id}")
}

fn requester_identity(run: &AgentRun) -> String {
    user_identity(run.requested_by_id)
}

fn agent_identity(run: &AgentRun) -> String {
    format!("agent:{}", run.agent)
}

/// Ends a run with `status`, and why if it failed. A run that ended some other way
/// meanwhile, because a person stopped it, stays as it is.
pub(crate) async fn end(run: &mut AgentRun, status: RunStatus, failure: &str) -> laravel::Result<()> {
    // Whoever started a team hears about its run, not about each part.
    if close(run, status, failure).await? && !run.is_part() {
        notifications::run_stopped(run, status).await;
    }
    Ok(())
}

/// [`end`], without telling anyone. Returns whether the run ended this way.
pub(crate) async fn close(run: &mut AgentRun, status: RunStatus, failure: &str) -> laravel::Result<bool> {
    let failure = (!failure.is_empty()).then(|| failure.to_string());
    // A person's decision claims its status before it ends the run, so that one may be there
    // already. Nothing else does, and two parts of a team may fail at the same moment.
    let claimed = matches!(status, RunStatus::Declined | RunStatus::SentBack | RunStatus::Stopped);
    let others = FINISHED.into_iter().filter(|finished| !claimed || *finished != status);
    let open = AgentRun::query().filter(AgentRun::id.eq(run.id) & AgentRun::status.is_not_in(others));
    let ended = update!(open {
        status,
        failure: failure.clone(),
    })
    .await?;
    *run = AgentRun::find_or_fail(run.id).await?;
    if ended == 0 {
        cleanup(run.id);
        return Ok(false);
    }
    journal::record(run, "run.ended", json!({ "status": status, "reason": failure })).await?;
    budgets::settle(run).await?;
    budgets::settle_reviewers(run).await?;
    // Reads the sealed source, so before it goes.
    studies::run_ended(run).await?;
    teams::run_ended(run).await?;
    cleanup(run.id);
    Ok(true)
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

        let violations = rules::violations(&rules::combine_like(&levels, run)?, project, changes);
        journal::record(
            run,
            "shadow.checked",
            json!({
                "rule_version": shadow.id,
                "passed": violations.is_empty(),
                "violations": violations,
            }),
        )
        .await?;
    }
    Ok(())
}

/// What was recorded of a run's seal when it was made.
#[derive(Clone)]
pub(crate) struct Sealed {
    pub base_commit: String,
    pub hash: String,
    pub submodules: Vec<String>,
}

pub(crate) fn sealed(run: &AgentRun) -> laravel::Result<Sealed> {
    match (&run.base_commit, &run.seal_hash) {
        (Some(commit), Some(hash)) => Ok(Sealed {
            base_commit: commit.clone(),
            hash: hash.clone(),
            submodules: run.submodules.as_deref().cloned().unwrap_or_default(),
        }),
        _ => Err(laravel::abort_with(409, "This run has not been sealed.")),
    }
}

impl Sealed {
    fn seal(&self, dirs: &RunDirs, manifest: Manifest) -> Seal {
        Seal {
            base_commit: self.base_commit.clone(),
            included: Vec::new(),
            manifest,
            submodules: self.submodules.clone(),
            dir: dirs.sealed.clone(),
        }
    }
}

/// The seal on disk, refused if it no longer has the tree hash recorded when sealing.
pub(crate) fn load_seal(dirs: &RunDirs, sealed: &Sealed) -> laravel::Result<Seal> {
    let manifest = Manifest::scan(&dirs.sealed)?;
    if manifest.tree_hash().to_hex() != sealed.hash {
        return Err(tollgate_core::Error::TreeMismatch {
            what: "sealed tree",
            expected: sealed.hash.clone(),
            actual: manifest.tree_hash().to_hex(),
        }
        .into());
    }
    Ok(sealed.seal(dirs, manifest))
}

/// The seal by the list made with it, if that still has the recorded tree hash, and otherwise
/// the seal on disk: a run sealed by an earlier Tollgate has no list.
pub(crate) fn listed_seal(dirs: &RunDirs, sealed: &Sealed) -> laravel::Result<Seal> {
    let listed = fs::read(&dirs.manifest)
        .ok()
        .and_then(|list| Manifest::from_list(&list, Digest::from_hex(&sealed.hash)?).ok());
    match listed {
        Some(manifest) => Ok(sealed.seal(dirs, manifest)),
        None => load_seal(dirs, sealed),
    }
}

/// The sandbox this deployment is set up with, which ends what it runs once `stop` is
/// asked for.
pub(crate) fn sandbox(stop: &Stop) -> laravel::Result<Box<dyn Sandbox + Send + Sync>> {
    let settings = settings();
    if settings.sandbox == "local" {
        return Ok(Box::new(LocalSandbox::new(Some("local"))?.with_stop(stop)));
    }
    if settings.sandbox == tollgate_core::sandbox::e2b::NAME {
        return Ok(Box::new(e2b::sandbox(&settings)?.with_stop(stop)));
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
    Ok(Box::new(
        DockerSandbox::new()
            .with_runtime(runtime, registered)?
            .with_helper(Image::pinned(&settings.relay_image)?)
            .with_stop(stop),
    ))
}

/// Whether agents run in Docker, whatever its runtime.
fn uses_docker() -> bool {
    Runtime::parse(&settings().sandbox).is_some()
}

/// Why this machine's sandbox can't start anything now, if it is Docker and Docker isn't
/// there.
pub async fn docker_missing() -> Option<String> {
    if uses_docker() {
        docker::unavailable().await
    } else {
        None
    }
}

/// Ends a run that needs Docker here while Docker isn't there, and says so in plain words.
async fn ends_without_docker(run: &mut AgentRun) -> laravel::Result<bool> {
    let Some(problem) = docker_missing().await else {
        return Ok(false);
    };
    let failure = format!("{problem} Start it on the computer that runs your agents, then start this run again.");
    end(run, RunStatus::Failed, &failure).await?;
    Ok(true)
}

pub fn exit_text(exit: Exit) -> String {
    match exit {
        Exit::Code(code) => format!("exited with status {code}"),
        Exit::Signal => "was killed by a signal".to_string(),
        Exit::TimedOut => "ran past its time limit".to_string(),
        Exit::Stopped => "did not exit after its input closed and was stopped".to_string(),
    }
}

pub(crate) fn settings() -> Tollgate {
    laravel::config().section::<Tollgate>().clone()
}

fn cleanup(run_id: u64) {
    let _ = remove(&RunDirs::of(run_id).root);
}

pub(crate) fn fresh(dir: &Path) -> io::Result<()> {
    remove(dir)?;
    fs::create_dir_all(dir)
}

pub(crate) fn remove(dir: &Path) -> io::Result<()> {
    tollgate_core::tree::remove_tree(dir)
}
