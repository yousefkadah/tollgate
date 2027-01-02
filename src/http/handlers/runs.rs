use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::json;

use crate::actions::claude_sessions::Asked;
use crate::actions::live_map::LoopRules;
use crate::actions::project_choice::Choice;
use crate::actions::runs::{self as stages, NewRun};
use crate::actions::{
    change_sets, checking, claude_sessions, guides, harness, lessons, own_computer, plans, progress, project_uses,
    proofs, reports, rules, security, studies, take_home, teams, trackers, wishes,
};
use crate::integrations::{Connection, TicketSource, tickets};
use crate::models::{
    AgentRun, AgentRunPolicy, Approval, CodeHost, GatewayRequest, Membership, Organization, OrganizationPolicy,
    Project, ProjectPolicy, Provider, RuleSet, RuleSetPolicy, RuleVersion, RunEvent, RunMode, RunStatus, Suggestion,
    SuggestionPolicy, User, WishPolicy,
};
use crate::support::artifacts::StoredTopic;
use crate::support::awake;
use tollgate_core::own_computer::Window;
use tollgate_core::review::DEFAULT_ATTEMPTS;
use tollgate_core::shortening::Shortening;

/// Which tracker ticket to preview on the start-run page.
#[laravel::query]
#[derive(Serialize)]
pub struct TicketPreview {
    project_id: Option<u64>,
    provider: Option<Provider>,
    #[validate(max_length(255))]
    reference: Option<String>,
    /// The run whose change the new one follows, in a project that uses the changed one.
    after: Option<u64>,
    /// The suggestion of a study the run carries out.
    suggestion: Option<u64>,
    /// The run that was turned back and whose task is tried again.
    again: Option<u64>,
    /// The run whose report the new one does something about.
    report: Option<u64>,
    /// Which points of it, by number and with commas between them. The whole report without.
    #[validate(max_length(255))]
    points: Option<String>,
    /// The instruction file the new one shortens.
    #[validate(max_length(255))]
    shorten: Option<String>,
    /// The agent to choose at first, if the project offers it.
    #[validate(max_length(50))]
    agent: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StartRun {
    /// The instruction file it shortens.
    #[validate(max_length(255))]
    shorten: Option<String>,
    #[validate(required)]
    project_id: u64,
    #[validate(required)]
    mode: RunMode,
    #[validate(required, max_length(64))]
    agent: String,
    #[validate(max_length(255))]
    base_ref: Option<String>,
    #[validate(max_length(20000))]
    ticket: Option<String>,
    ticket_provider: Option<Provider>,
    #[validate(max_length(255))]
    ticket_reference: Option<String>,
    #[validate(max_length(64))]
    ticket_digest: Option<String>,
    #[serde(default)]
    acknowledge_hidden: bool,
    /// The run whose change this one waits for, in a project this one uses.
    follows: Option<u64>,
    /// The suggestion of a study it carries out.
    suggestion: Option<u64>,
    /// The run that was turned back and whose task it tries again.
    again: Option<u64>,
    /// The run whose report it does something about, and which points of it.
    report: Option<u64>,
    #[validate(max_length(255))]
    points: Option<String>,
    /// Whether a team of agents shares the task.
    #[serde(default)]
    team: bool,
    /// Whether the team starts without a person having read its plan.
    #[serde(default)]
    start_at_once: bool,
    /// Whether another agent writes the tests first.
    #[serde(default)]
    tests_first: bool,
    /// The security lists the person added to those the task touches by its words.
    #[serde(default)]
    security: Vec<String>,
    /// Whether their own Claude Code starts with the run, with nobody beside it.
    #[serde(default)]
    alone: bool,
}

pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let projects = Project::all_of(&user).await?;
    let project_ids: Vec<u64> = choice
        .id()
        .map_or_else(|| projects.iter().map(|p| p.id).collect(), |id| vec![id]);
    // An attempt that was sent back or tried again lives on in the next one, so each change
    // is listed once, at its latest attempt.
    let answered = AgentRun::query()
        .filter(AgentRun::previous_run_id.is_not_null())
        .select_column(AgentRun::previous_run_id);
    let runs = AgentRun::whole()
        .filter(
            AgentRun::project_id.is_in(project_ids)
                & AgentRun::status.ne(RunStatus::SentBack)
                & AgentRun::id.is_not_in(answered),
        )
        .latest(AgentRun::created_at)
        .limit(100)
        .get()
        .await?;
    let hosts: BTreeMap<u64, CodeHost> = projects.iter().map(|p| (p.id, p.code_host)).collect();
    let steps = progress::of_each(&runs, &hosts).await?;

    let add_project = where_to_add(&user).await?;
    let agents = teams::sizes(&runs).await?;
    let left_alone = own_computer::left_alone_among(&runs).await?;
    Ok(inertia::render(
        "Runs/Index",
        props! { runs, projects, steps, agents, leftAlone => left_alone, addProject => add_project },
    ))
}

/// Every attempt at `run`'s change, first to latest: its run, outcome, and the notes it
/// answers with who wrote them. Attempts are capped by the rules, so the walk is short.
async fn attempts_of(run: &AgentRun) -> laravel::Result<Vec<serde_json::Value>> {
    let mut chain = vec![run.clone()];
    while let Some(previous) = chain[0].previous_run_id
        && chain.len() <= MAX_ATTEMPT_WALK
    {
        chain.insert(0, AgentRun::find_or_fail(previous).await?);
    }
    while let Some(next) = AgentRun::first_where(AgentRun::previous_run_id.eq(chain[chain.len() - 1].id)).await?
        && chain.len() <= MAX_ATTEMPT_WALK
    {
        chain.push(next);
    }

    let mut attempts = Vec::new();
    for (index, attempt) in chain.iter().enumerate() {
        let by = match index.checked_sub(1).map(|previous| &chain[previous]) {
            Some(previous) => sent_back_by(previous).await?,
            None => None,
        };
        attempts.push(json!({
            "id": attempt.id,
            "number": attempt.attempt,
            "status": attempt.status,
            "notes": attempt.notes,
            "by": by,
            "by_itself": attempt.by_itself,
            "failed_checks": attempt.failed_checks,
            "at": attempt.created_at,
        }));
    }
    Ok(attempts)
}

/// The last attempt before `run` that made a change to the same source, so that its reader
/// can see what is new since.
async fn attempt_before(run: &AgentRun) -> laravel::Result<Option<serde_json::Value>> {
    if run.patch.is_none() {
        return Ok(None);
    }
    let mut previous = run.previous_run_id;
    for _ in 0..MAX_ATTEMPT_WALK {
        let Some(id) = previous else { break };
        let earlier = AgentRun::find_or_fail(id).await?;
        if earlier.base_commit == run.base_commit
            && earlier.project_id == run.project_id
            && let (Some(patch), Some(hash)) = (earlier.patch_text(), &earlier.patch_hash)
        {
            return Ok(Some(json!({ "number": earlier.attempt, "hash": hash, "patch": patch })));
        }
        previous = earlier.previous_run_id;
    }
    Ok(None)
}

/// More attempts than any rules allow, so a damaged chain can't loop.
const MAX_ATTEMPT_WALK: usize = 16;

/// The name of whoever sent `run` back, from its journal.
async fn sent_back_by(run: &AgentRun) -> laravel::Result<Option<String>> {
    let Some(event) = RunEvent::first_where(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq("sent_back")).await?
    else {
        return Ok(None);
    };
    person(&serde_json::from_str(&event.payload)?).await
}

/// The name of the person a journal entry's `by` names, such as `user:7`.
async fn person(payload: &serde_json::Value) -> laravel::Result<Option<String>> {
    let id = payload["by"]
        .as_str()
        .and_then(|by| by.strip_prefix("user:"))
        .and_then(|id| id.parse::<u64>().ok());
    Ok(match id {
        Some(id) => User::find(id).await?.map(|user| user.name),
        None => None,
    })
}

pub async fn create(
    Authenticated(user): Authenticated<User>,
    Query(preview): Query<TicketPreview>,
    request: Request,
) -> laravel::Result<Page> {
    let projects = Project::startable_by(&user).await?;

    let mut ticket: Option<TicketSource> = None;
    let mut agent_text: Option<String> = None;
    let mut preview_error: Option<String> = None;
    if let (Some(project_id), Some(provider), Some(reference)) =
        (preview.project_id, preview.provider, &preview.reference)
        && let Some(project) = projects.iter().find(|p| p.id == project_id)
    {
        let fetched = match Connection::for_ticket(project, provider, reference).await {
            Ok(connection) => tickets::fetch(&connection, reference).await,
            Err(error) => Err(error),
        };
        match fetched {
            Ok(imported) => {
                agent_text = Some(imported.agent_text());
                ticket = Some(imported.source());
            }
            Err(error) => preview_error = Some(error.to_string()),
        }
    }

    // The task that follows from a change to a project this one uses.
    let mut follow_on = None;
    if let (Some(id), Some(project_id)) = (preview.after, preview.project_id)
        && let Some(project) = projects.iter().find(|project| project.id == project_id)
        && let Some(run) = AgentRun::find(id).await?
        && user.can(AgentRunPolicy::view, &run).await?
    {
        follow_on = project_uses::follow_on(&run, project).await?;
    }

    // The task that carries out what a study suggested.
    let mut suggested = None;
    let mut suggested_lists = Vec::new();
    if let Some(id) = preview.suggestion
        && let Some(suggestion) = Suggestion::find(id).await?
        && Some(suggestion.project_id) == preview.project_id
        && user.can(SuggestionPolicy::decide, &suggestion).await?
        && studies::startable(&suggestion).await?
    {
        suggested = Some(studies::task(&suggestion).await?);
        suggested_lists.extend(
            suggestion
                .point
                .as_deref()
                .map(|point| studies::topic_of(point).to_string()),
        );
    }

    // The task of a run that was turned back. One from a ticket is read there again instead.
    let mut again = None;
    let mut shortens = None;
    if let (Some(id), Some(project_id)) = (preview.again, preview.project_id)
        && projects.iter().any(|project| project.id == project_id)
        && let Some(run) = turned_back(id, project_id, &user).await?
        && run.ticket_source.is_none()
    {
        again = Some(json!({ "run": run.id, "task": run.ticket, "why": run.failure, "mode": run.mode }));
        shortens = run.shortens;
    }

    // What a run that only analyzed found, as far as the person picked it.
    let mut report = None;
    if let (Some(id), Some(project_id)) = (preview.report, preview.project_id)
        && projects.iter().any(|project| project.id == project_id)
        && let Some(picked) = reports::picked(id, preview.points.as_deref(), project_id, &user).await?
    {
        report = Some(picked.told());
    }

    // The instruction file that agents can't take in, and what is asked about it. One that was
    // turned back is tried again with its own words.
    let mut shorten = None;
    if let Some(project_id) = preview.project_id
        && let Some(project) = projects.iter().find(|project| project.id == project_id)
        && let Some(path) = shortens.as_ref().or(preview.shorten.as_ref())
        && let Some(shortening) = Shortening::of(path)
    {
        let rules = rules::combine(&rules::in_force(project).await?).ok();
        let closed = rules.and_then(|rules| shortening.denial(&rules.scope).map(|(path, _)| path.to_string()));
        shorten = Some(json!({
            "path": path,
            "kept": shortening.kept(),
            "task": harness::shortening_task(&shortening),
            "closed": closed,
        }));
    }

    let mut own_computer = Vec::new();
    // How many agents may share a task in each project.
    let mut team_sizes = BTreeMap::new();
    // Where a test writer may write in each, or why there can't be one.
    let mut test_writers = BTreeMap::new();
    // What the agents of a run on each are told.
    let mut told = BTreeMap::new();
    for project in &projects {
        let levels = rules::in_force(project).await?;
        let Ok(rules) = rules::combine(&levels) else { continue };
        if rules.own_computer {
            own_computer.push(project.id);
        }
        team_sizes.insert(project.id, rules.team_size);
        if rules.lessons {
            told.insert(project.id, lessons::for_the_next_run(project.id).await?);
        }
        // The levels that close them to a test writer, for whoever may propose other rules.
        let closed = rules.closed_tests();
        let mut closed_by = Vec::new();
        for (set, version) in &levels {
            let closes = version
                .document
                .protected
                .iter()
                .any(|path| closed.contains(&path.as_str()));
            if closes && user.can(RuleSetPolicy::propose, set).await? {
                closed_by.push(json!({ "id": set.id, "name": set.name }));
            }
        }
        test_writers.insert(
            project.id,
            json!({
                "places": rules.tests.open(),
                "always": rules.tests_always,
                "refusal": rules.test_writer_refusal(),
                "closed": closed,
                "closed_by": closed_by,
            }),
        );
    }

    let trackers = trackers::of(&user, &projects, &request.origin()).await?;
    let lists: Vec<StoredTopic> = tollgate_core::security::lists().iter().map(StoredTopic::from).collect();
    Ok(inertia::render(
        "Runs/Create",
        props! {
            projects,
            trackers,
            preview,
            ticket,
            agentText => agent_text,
            followOn => follow_on,
            suggested,
            suggestedLists => suggested_lists,
            again,
            report,
            shorten,
            securityLists => lists,
            previewError => preview_error,
            ownComputer => own_computer,
            claudeWaits => claude_sessions::why_not(true, &user).await?,
            teamSizes => team_sizes,
            testWriters => test_writers,
            lessons => told,
            addProject => where_to_add(&user).await?,
        },
    ))
}

/// The organization `user` may add a project to in the console, if there is one.
pub(crate) async fn where_to_add(user: &User) -> laravel::Result<Option<u64>> {
    for membership in Membership::of(user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        if user.can(OrganizationPolicy::add_projects, &organization).await? {
            return Ok(Some(organization.id));
        }
    }
    Ok(None)
}

/// Run `id` of the project, if it was turned back and `user` may try its task again.
async fn turned_back(id: u64, project_id: u64, user: &User) -> laravel::Result<Option<AgentRun>> {
    let Some(run) = AgentRun::find(id).await? else {
        return Ok(None);
    };
    let may = run.project_id == project_id
        && progress::STOPPED.contains(&run.status)
        && !run.is_part()
        && user.can(AgentRunPolicy::view, &run).await?
        && studies::done_by(&run).await?.is_none();
    Ok(may.then_some(run))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StartRun>,
) -> laravel::Result<Redirect> {
    let project = Project::find_or_fail(form.project_id).await?;
    user.authorize(ProjectPolicy::start_run, &project).await?;

    let (ticket, ticket_source) = match (&form.ticket_provider, &form.ticket_reference) {
        (Some(provider), Some(reference)) => {
            let connection = Connection::for_ticket(&project, *provider, reference).await?;
            let imported = tickets::fetch(&connection, reference).await?;
            if form.ticket_digest.as_deref() != Some(imported.digest().as_str()) {
                invalid!(ticket_reference => "The ticket changed since you previewed it. Review it again before starting.");
            }
            let source = imported.source();
            if !source.hidden.is_empty() && !form.acknowledge_hidden {
                invalid!(acknowledge_hidden => "Confirm you have read the hidden text this ticket contains.");
            }
            (imported.agent_text(), Some(source))
        }
        _ => {
            let text = form.ticket.clone().unwrap_or_default();
            let inspected = tollgate_core::ticket::inspect(&text);
            if inspected.visible.trim().is_empty() {
                invalid!(ticket => "Describe the task, or pick a ticket.");
            }
            if inspected.has_hidden() && !form.acknowledge_hidden {
                invalid!(acknowledge_hidden => "This text contains parts a reader would not see. Confirm you have read them.");
            }
            (inspected.visible, None)
        }
    };

    // Only a build makes a change that could wait for another.
    let follows = form.follows.filter(|_| form.mode == RunMode::Build);
    if let Some(id) = follows {
        let followed = match AgentRun::find(id).await? {
            Some(run) if user.can(AgentRunPolicy::view, &run).await? => project_uses::follow_on(&run, &project).await?,
            _ => None,
        };
        if followed.is_none() {
            invalid!(follows => "This change can't wait for that one. Only one in a project that uses the other project can.");
        }
    }

    let suggestion = match form.suggestion {
        Some(id) => {
            let suggestion = Suggestion::find_or_fail(id).await?;
            user.authorize(SuggestionPolicy::decide, &suggestion).await?;
            if suggestion.project_id != project.id || !studies::startable(&suggestion).await? {
                invalid!(ticket => "This suggestion can’t be started: someone decided about it, or your rules keep its files from agents. Go back to the Structure page.");
            }
            Some(suggestion)
        }
        None => None,
    };

    if let Some(why) = security::unknown(&form.security) {
        invalid!(security => why);
    }
    let mut lists = form.security.clone();
    // The words of the task may no longer say what the point is about.
    let point = suggestion.as_ref().and_then(|suggestion| suggestion.point.as_deref());
    lists.extend(point.map(|point| studies::topic_of(point).to_string()));

    let again = match form.again {
        Some(id) => turned_back(id, project.id, &user).await?,
        None => None,
    };

    let report = match form.report {
        Some(id) => reports::picked(id, form.points.as_deref(), project.id, &user).await?,
        None => None,
    };

    let new = NewRun {
        ticket,
        mode: form.mode,
        agent: form.agent.clone(),
        base_ref: form.base_ref.clone().filter(|base| !base.trim().is_empty()),
        ticket_source,
        improvement: None,
        by_itself: None,
        team: form.team.then_some(teams::Wanted {
            see_first: !form.start_at_once,
        }),
        tests_first: form.tests_first,
        security: lists,
    };
    let submitted = match &form.shorten {
        Some(path) => {
            let Some(shortening) = Shortening::of(path) else {
                invalid!(ticket => format!("{path} isn’t a file that tells agents how to work."));
            };
            stages::submit_shortening(&project, &user, new, &shortening).await
        }
        None => stages::submit_beside(&project, &user, new, follows).await,
    };
    let mut run = match submitted {
        // Said beside the choice it refuses, not on a page of its own.
        Err(error) if error.status().as_u16() == 422 => invalid!(agent => error.to_string()),
        submitted => submitted?,
    };

    if let Some(suggestion) = suggestion {
        studies::started(suggestion, &run, &user).await?;
    }
    if let Some(again) = again {
        update!(run {
            tries_again_run_id: Some(again.id)
        })
        .await?;
        reports::carried_over(&again, &mut run).await?;
        wishes::carried_over(&again, &run).await?;
    }
    if let Some(report) = report {
        report.started(&mut run).await?;
    }

    if run.on_own_computer() && !form.alone {
        update!(run { in_terminal: true }).await?;
    }
    // The run is there either way, and its page has the button.
    let status = match form.alone && run.on_own_computer() {
        true => {
            let (id, run) = (run.id, run.clone());
            let start = async move { claude_sessions::start(&run, &user, Asked::default()).await };
            match stages::carry_out(start).await? {
                Ok(()) => format!(
                    "Run started. {} You can close this page.",
                    claude_sessions::begun(id).await?
                ),
                Err(why) => format!("The run started, but Claude Code didn’t: {why}"),
            }
        }
        false => "Run started.".to_string(),
    };
    Ok(redirect!(show, &run).with("status", status))
}

pub async fn show(user: Authenticated<User>, agent_run: AgentRun) -> laravel::Result<Page> {
    user.authorize(AgentRunPolicy::view, &agent_run).await?;

    let project = Project::find_or_fail(agent_run.project_id).await?;
    let requester = User::find_or_fail(agent_run.requested_by_id).await?;
    let events = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(agent_run.id))
        .order_by(RunEvent::seq.asc())
        .get()
        .await?;
    let approvals = Approval::query()
        .filter(Approval::agent_run_id.eq(agent_run.id))
        .with(Approval::approver)
        .get()
        .await?;

    let mut rules = Vec::new();
    for id in agent_run.rule_version_ids.iter() {
        let version = RuleVersion::find_or_fail(*id).await?;
        let set = RuleSet::find_or_fail(version.rule_set_id).await?;
        rules.push(json!({ "id": version.id, "number": version.number, "set": set.name, "level": set.level, "fingerprint": version.fingerprint }));
    }

    let awaiting = agent_run.status == RunStatus::AwaitingApproval;
    let (code, still_needed, assessment) = if awaiting {
        let change = stages::assess_for_page(&agent_run).await?;
        let still_needed = stages::still_needed(&agent_run, &change.assessment).await?;
        (
            Some(change.candidate.confirmation_code()),
            still_needed,
            Some(change.assessment),
        )
    } else {
        (None, Vec::new(), None)
    };
    let decides = user.can(AgentRunPolicy::approve, &agent_run).await?;
    let can_approve = awaiting && decides && stages::may_approve(&agent_run, &user).await?;
    let can_decline = awaiting && decides;
    let can_stop = stages::may_stop(agent_run.status) && user.can(AgentRunPolicy::stop, &agent_run).await?;
    // The page still shows a run whose rules no longer read; sending back checks them itself.
    let in_force = rules::for_run(&agent_run).await.ok();
    // Whether the change comes to them, which the page says long before there is one.
    let may_decide = decides
        && in_force
            .as_ref()
            .is_some_and(|rules| stages::is_theirs(&agent_run, rules, &user));
    let review = in_force.as_ref().map(|rules| &rules.review);
    let attempt = u32::try_from(agent_run.attempt).unwrap_or(u32::MAX);
    let can_send_back = can_decline && review.is_some_and(|review| review.may_send_back(attempt));
    let max = review.map_or(DEFAULT_ATTEMPTS, |review| review.attempts());
    // Why Tollgate didn't try this change again by itself, where the rules would have.
    let not_retried = events
        .iter()
        .find(|event| event.kind == "not_retried")
        .and_then(|event| serde_json::from_str::<serde_json::Value>(&event.payload).ok())
        .and_then(|payload| payload["reason"].as_str().map(String::from));
    let attempts = json!({ "max": max, "list": attempts_of(&agent_run).await?, "not_retried": not_retried });
    let declined = match events.iter().find(|event| event.kind == "declined") {
        Some(event) => {
            let payload: serde_json::Value = serde_json::from_str(&event.payload)?;
            Some(json!({ "by": person(&payload).await?, "reason": payload["reason"], "at": event.created_at }))
        }
        None => None,
    };
    let approved_by_you = approvals.iter().any(|approval| {
        approval.approver_id == user.id && agent_run.candidate_hash.as_ref() == Some(&approval.candidate_hash)
    });
    let patch = agent_run.patch_text();
    let plan_tokens = match agent_run.plan_token_limit {
        Some(_) => plans::used_by_runs(&[agent_run.id])
            .await?
            .get(&agent_run.id)
            .copied()
            .or(Some(0)),
        None => None,
    };
    let gateway = GatewayRequest::query()
        .filter(GatewayRequest::agent_run_id.eq(agent_run.id))
        .order_by(GatewayRequest::id.asc())
        .limit(200)
        .get()
        .await?;
    let steps = progress::of(&agent_run, project.code_host, &events);
    let mut own_computer = own_computer::standing(&agent_run).await?;
    if let Some(standing) = &mut own_computer {
        // The command names folders on this machine, so only whoever runs it sees it.
        if agent_run.requested_by_id != user.id {
            standing["command"] = json!(null);
        }
        standing["claude"] = json!(claude_sessions::shown(&agent_run, &user).await?);
    }
    // How much of a plan is used is its owner's to see.
    let week = match agent_run.on_own_computer() && agent_run.requested_by_id == user.id {
        true => own_computer::account(user.id).await?.map(|account| {
            json!({
                "used_percent": account.used(Window::Week).map(|week| week.percent()),
                "limit_percent": account.week_limit_percent,
            })
        }),
        false => None,
    };
    let guide = guides::shown(&agent_run, &user).await?;
    let proof = proofs::shown(&agent_run, &user).await?;
    let security = security::shown(&agent_run, &user, assessment.as_ref()).await?;
    // Only a change that is there to read says anything about the projects that use it.
    let mut used_by = Vec::new();
    if agent_run.mode == RunMode::Build && agent_run.patch.is_some() && !agent_run.is_part() {
        // A guide says nothing about a project linked after it was written.
        let writer = guides::writer(&agent_run).await?;
        for (other, link) in project_uses::users_of(project.id).await? {
            if !user.can(ProjectPolicy::view, &other).await? {
                continue;
            }
            let asked = writer
                .as_ref()
                .is_some_and(|writer| link.created_at <= writer.created_at);
            let may_start = user.can(ProjectPolicy::start_run, &other).await?;
            used_by.push(json!({
                "id": other.id,
                "name": other.name,
                "how": link.how,
                "asked": asked,
                "may_start": may_start,
            }));
        }
    }
    // What works on a worker, or in a person's own terminal, isn't Tollgate's to keep awake.
    let works_here = match &own_computer {
        Some(standing) => standing["claude"]["at_work"]["by"] == "page",
        None => !stages::settings().uses_workers()?,
    };
    let lid_open = agent_run.status == RunStatus::Running && works_here && awake::is_kept() && awake::has_lid();
    let may_let_go = agent_run.follows_run_id.is_some() && user.can(AgentRunPolicy::approve, &agent_run).await?;
    let home = match take_home::is_for(&agent_run, &project) {
        true => {
            let (run, project, mine) = (agent_run.clone(), project.clone(), agent_run.requested_by_id == user.id);
            // Git goes through what happened in the folder since, so the page doesn't wait for it.
            inertia::defer(async move || take_home::left(&run, &project, mine).await)
        }
        false => inertia::null(),
    };

    let study = studies::done_by(&agent_run).await?;
    let from_wish = match wishes::of_run(&agent_run).await? {
        Some((wish, task)) if user.can(WishPolicy::view, &wish).await? => Some(json!({
            "id": wish.id,
            "title": wishes::title(&wish),
            "number": task.number,
            "tasks": wishes::tasks_of(&wish).await?.len(),
        })),
        _ => None,
    };

    Ok(inertia::render(
        "Runs/Show",
        props! {
            run => &agent_run,
            project => &project,
            requester => json!({ "id": requester.id, "name": requester.name }),
            events,
            approvals,
            rules,
            patch,
            before => attempt_before(&agent_run).await?,
            code,
            mayDecide => may_decide,
            canApprove => can_approve,
            canDecline => can_decline,
            canStop => can_stop,
            canSendBack => can_send_back,
            declined,
            attempts,
            approvedByYou => approved_by_you,
            stillNeeded => still_needed,
            gateway,
            planTokens => plan_tokens,
            ownComputer => own_computer,
            fromPage => claude_sessions::from_page(&agent_run).await?,
            checking => checking::of(&agent_run).await?,
            lidOpen => lid_open,
            battery => lid_open.then(awake::on_battery).flatten(),
            home => home,
            // Not `guide`: every page gets the setup guide by that name.
            changeGuide => guide,
            proof,
            security,
            teaches => harness::teaches(&agent_run)?,
            shortened => harness::shortened(&agent_run)?,
            usedBy => used_by,
            changeSet => change_sets::of(&agent_run, &user).await?,
            mayLetGo => may_let_go,
            steps,
            team => teams::shown(&agent_run, &user).await?,
            part => teams::part_shown(&agent_run).await?,
            lessons => lessons::of_run(&agent_run, &project, &user).await?,
            // Whether its findings are a study, which has a page of its own.
            study => study.is_some(),
            // The wish it plans tasks for, if it does that.
            plansWish => study.and_then(|study| study.wish_id),
            // Not `report`: that is what the run's own checks say.
            analysis => reports::shown(&agent_run, &user).await?,
            fromReport => reports::source_of(&agent_run).await?,
            fromWish => from_wish,
            loopRules => in_force.as_ref().map(LoopRules::of),
            week,
        },
    ))
}
