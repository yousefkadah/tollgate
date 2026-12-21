use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::json;

use crate::actions::runs::{self as stages, NewRun};
use crate::actions::{own_computer, plans, progress, rules};
use crate::integrations::{Connection, TicketSource, tickets};
use crate::models::{
    AgentRun, AgentRunPolicy, Approval, CodeHost, GatewayRequest, Membership, Organization, OrganizationPolicy,
    Project, ProjectPolicy, Provider, RuleSet, RuleVersion, RunEvent, RunMode, RunStatus, User,
};
use crate::support::artifacts::StoredRequirement;
use tollgate_core::review::DEFAULT_ATTEMPTS;

/// Which tracker ticket to preview on the start-run page.
#[laravel::query]
#[derive(Serialize)]
pub struct TicketPreview {
    project_id: Option<u64>,
    provider: Option<Provider>,
    #[validate(max_length(255))]
    reference: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StartRun {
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
}

#[laravel::auth::page(home)]
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let organizations: Vec<u64> = Membership::of(&user).await?.iter().map(|m| m.organization_id).collect();
    let projects = Project::query()
        .filter(Project::organization_id.is_in(organizations))
        .order_by(Project::name.asc())
        .get()
        .await?;
    let project_ids: Vec<u64> = projects.iter().map(|p| p.id).collect();
    // An attempt that was sent back lives on in the next one, so each change is listed
    // once, at its latest attempt.
    let runs = AgentRun::query()
        .filter(AgentRun::project_id.is_in(project_ids.clone()) & AgentRun::status.ne(RunStatus::SentBack))
        .latest(AgentRun::created_at)
        .limit(100)
        .get()
        .await?;
    let events = RunEvent::query()
        .filter(
            RunEvent::agent_run_id.is_in(runs.iter().map(|run| run.id).collect::<Vec<_>>())
                & RunEvent::kind.is_in(progress::KINDS),
        )
        .get()
        .await?;
    let hosts: BTreeMap<u64, CodeHost> = projects.iter().map(|p| (p.id, p.code_host)).collect();
    let steps: BTreeMap<u64, Vec<progress::Step>> = runs
        .iter()
        .map(|run| (run.id, progress::of(run, hosts[&run.project_id], &events)))
        .collect();

    use RunStatus::*;
    let week = (laravel::now() - 7.days()).timestamp();
    let summary = json!({
        "in_progress": count(&project_ids, &[Queued, Running, Approved], None).await?,
        "awaiting_approval": count(&project_ids, &[AwaitingApproval], None).await?,
        "done_this_week": count(&project_ids, &[Delivered, Completed], Some(week)).await?,
        "stopped_this_week": count(&project_ids, &[Rejected, Failed, Blocked, Declined], Some(week)).await?,
    });

    let add_project = where_to_add(&user).await?;
    Ok(inertia::render(
        "Runs/Index",
        props! { runs, projects, steps, summary, addProject => add_project },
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
            "at": attempt.created_at,
        }));
    }
    Ok(attempts)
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

/// Runs of `projects` in one of `statuses`, last changed since `since` if given.
async fn count(projects: &[u64], statuses: &[RunStatus], since: Option<Timestamp>) -> laravel::Result<usize> {
    let mut query = AgentRun::query()
        .filter(AgentRun::project_id.is_in(projects.to_vec()) & AgentRun::status.is_in(statuses.to_vec()));
    if let Some(since) = since {
        query = query.filter(AgentRun::updated_at.ge(since));
    }
    Ok(query.count().await? as usize)
}

pub async fn create(
    Authenticated(user): Authenticated<User>,
    Query(preview): Query<TicketPreview>,
) -> laravel::Result<Page> {
    let mut projects = Vec::new();
    for membership in Membership::of(&user).await? {
        if !membership.role.starts_runs() {
            continue;
        }
        let owned = Project::query()
            .filter(Project::organization_id.eq(membership.organization_id))
            .order_by(Project::name.asc())
            .get()
            .await?;
        projects.extend(owned);
    }

    let mut ticket: Option<TicketSource> = None;
    let mut agent_text: Option<String> = None;
    let mut preview_error: Option<String> = None;
    if let (Some(project_id), Some(provider), Some(reference)) =
        (preview.project_id, preview.provider, &preview.reference)
        && let Some(project) = projects.iter().find(|p| p.id == project_id)
    {
        let fetched = match Connection::for_organization(project.organization_id, provider).await {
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

    let mut own_computer = Vec::new();
    for project in &projects {
        let levels = rules::in_force(project).await?;
        if rules::combine(&levels).is_ok_and(|rules| rules.own_computer) {
            own_computer.push(project.id);
        }
    }

    Ok(inertia::render(
        "Runs/Create",
        props! {
            projects,
            preview,
            ticket,
            agentText => agent_text,
            previewError => preview_error,
            ownComputer => own_computer,
            addProject => where_to_add(&user).await?,
        },
    ))
}

/// The organization `user` may add a project to in the console, if there is one.
async fn where_to_add(user: &User) -> laravel::Result<Option<u64>> {
    for membership in Membership::of(user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        if user.can(OrganizationPolicy::add_projects, &organization).await? {
            return Ok(Some(organization.id));
        }
    }
    Ok(None)
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StartRun>,
) -> laravel::Result<Redirect> {
    let project = Project::find_or_fail(form.project_id).await?;
    user.authorize(ProjectPolicy::start_run, &project).await?;

    let (ticket, ticket_source) = match (&form.ticket_provider, &form.ticket_reference) {
        (Some(provider), Some(reference)) => {
            let connection = Connection::for_organization(project.organization_id, *provider).await?;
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

    let submitted = stages::submit(
        &project,
        &user,
        NewRun {
            ticket,
            mode: form.mode,
            agent: form.agent.clone(),
            base_ref: form.base_ref.clone().filter(|base| !base.trim().is_empty()),
            ticket_source,
            improvement: None,
        },
    )
    .await;
    let run = match submitted {
        // Said beside the choice it refuses, not on a page of its own.
        Err(error) if error.status().as_u16() == 422 => invalid!(agent => error.to_string()),
        submitted => submitted?,
    };

    Ok(redirect!(show, &run).with("status", "Run started."))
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
    let (code, still_needed) = if awaiting {
        let (candidate, assessment) = stages::assess(&agent_run).await?;
        let still_needed: Vec<StoredRequirement> = stages::still_needed(&agent_run, &assessment)
            .await?
            .iter()
            .map(StoredRequirement::from)
            .collect();
        (Some(candidate.confirmation_code()), still_needed)
    } else {
        (None, Vec::new())
    };
    let can_approve = awaiting
        && user.can(AgentRunPolicy::approve, &agent_run).await?
        && stages::may_approve(&agent_run, &user).await?;
    let may_decide = awaiting && user.can(AgentRunPolicy::approve, &agent_run).await?;
    let can_decline = may_decide;
    // The page still shows a run whose rules no longer read; sending back checks them itself.
    let review = rules::for_run(&agent_run).await.ok().map(|rules| rules.review);
    let attempt = u32::try_from(agent_run.attempt).unwrap_or(u32::MAX);
    let can_send_back = may_decide && review.as_ref().is_some_and(|review| review.may_send_back(attempt));
    let max = review.as_ref().map_or(DEFAULT_ATTEMPTS, |review| review.attempts());
    let attempts = json!({ "max": max, "list": attempts_of(&agent_run).await? });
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
    // The command names folders on this machine, so only whoever runs it sees it.
    let mut own_computer = own_computer::standing(&agent_run).await?;
    if let Some(standing) = &mut own_computer
        && agent_run.requested_by_id != user.id
    {
        standing["command"] = json!(null);
        standing["can_stop"] = json!(user.can(AgentRunPolicy::approve, &agent_run).await?);
    }
    let take_home = match agent_run.requested_by_id == user.id {
        true => stages::take_home(&agent_run, &project),
        false => None,
    };

    Ok(inertia::render(
        "Runs/Show",
        props! {
            run => &agent_run,
            project,
            requester => json!({ "id": requester.id, "name": requester.name }),
            events,
            approvals,
            rules,
            patch,
            code,
            canApprove => can_approve,
            canDecline => can_decline,
            canSendBack => can_send_back,
            declined,
            attempts,
            approvedByYou => approved_by_you,
            stillNeeded => still_needed,
            gateway,
            planTokens => plan_tokens,
            ownComputer => own_computer,
            takeHome => take_home,
            steps,
        },
    ))
}
