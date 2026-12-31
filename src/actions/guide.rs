//! The way from a new Tollgate to its first approved change: which steps are done, and
//! what to do next. Worked out from what is there each time, so it can't fall behind.

use laravel::db::Builder;
use serde::Serialize;
use tollgate_core::plan::Standing;
use tollgate_core::solo::Source;

use crate::actions::{model_routes, plans, reports, rules};
use crate::models::{
    AgentRun, Approval, Integration, Membership, ModelRoute, Organization, Project, RunMode, RunStatus, User,
};

/// Where a step stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Done,
    /// The one to do next.
    Current,
    Waiting,
}

/// One step, with the page it is done on.
#[derive(Clone, Debug, Serialize)]
pub struct Step {
    pub key: &'static str,
    pub title: &'static str,
    pub note: String,
    pub state: State,
    /// Whether Tollgate works without it.
    pub optional: bool,
    /// What its button says, and where it goes.
    pub action: &'static str,
    pub href: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Guide {
    pub steps: Vec<Step>,
    /// How many of the steps that aren't optional are done, and how many there are.
    pub done: usize,
    pub of: usize,
}

/// The organization `user` sets Tollgate up for: the first they manage.
pub async fn set_up_by(user: &User) -> laravel::Result<Option<Organization>> {
    let mut memberships = Membership::of(user).await?;
    memberships.sort_by_key(|membership| membership.id);
    let manages = |m: &&Membership| m.role.manages_integrations() && m.role.proposes_rules();
    match memberships.iter().find(manages) {
        Some(membership) => Ok(Some(Organization::find_or_fail(membership.organization_id).await?)),
        None => Ok(None),
    }
}

/// The guide, until someone approved a change: by then they have seen all of Tollgate.
pub async fn left(organization: &Organization, user: &User) -> laravel::Result<Option<Guide>> {
    if approved(organization).await? {
        return Ok(None);
    }
    Ok(Some(of(organization, user).await?))
}

async fn approved(organization: &Organization) -> laravel::Result<bool> {
    let runs = runs_of(organization).select_column(AgentRun::id);
    Approval::query()
        .filter(Approval::agent_run_id.is_in(runs))
        .exists()
        .await
}

fn runs_of(organization: &Organization) -> Builder<AgentRun> {
    AgentRun::query()
        .join("projects", Project::id.eq(AgentRun::project_id))
        .filter(Project::organization_id.eq(organization.id))
}

pub async fn of(organization: &Organization, user: &User) -> laravel::Result<Guide> {
    let projects = Project::kept()
        .filter(Project::organization_id.eq(organization.id))
        .order_by(Project::id.asc())
        .pluck(Project::id)
        .await?;
    let runs = AgentRun::query().filter(AgentRun::project_id.is_in(projects.clone()));
    let started = runs.clone().exists().await?;

    let mut steps = vec![
        Step {
            key: "account",
            title: "Make your account",
            note: format!("You set the rules for {}.", organization.name),
            state: State::Done,
            optional: false,
            action: "",
            href: None,
        },
        ai(organization, user).await?,
        code_host(organization).await?,
        project(organization, !projects.is_empty()).await?,
        Step {
            key: "run",
            title: "Give an agent a task",
            note: "It works on a copy, under your rules. Something small is best for the first one.".into(),
            state: waiting_unless(started),
            optional: false,
            action: "Start a run",
            href: Some(start_a_run(projects.first().copied())),
        },
        approval(runs, approved(organization).await?, projects.first().copied()).await?,
    ];

    if let Some(next) = steps
        .iter_mut()
        .find(|step| step.state == State::Waiting && !step.optional)
    {
        next.state = State::Current;
    }
    let counted = steps.iter().filter(|step| !step.optional);
    Ok(Guide {
        done: counted.clone().filter(|step| step.state == State::Done).count(),
        of: counted.count(),
        steps,
    })
}

fn start_a_run(project: Option<u64>) -> String {
    match project {
        Some(id) => format!("/runs/create?project_id={id}"),
        None => "/runs/create".into(),
    }
}

fn waiting_unless(done: bool) -> State {
    if done { State::Done } else { State::Waiting }
}

/// An AI for the agents, and for the setup helper. Someone who runs their own Claude Code
/// needs no other one, except to ask the helper.
async fn ai(organization: &Organization, user: &User) -> laravel::Result<Step> {
    let routes = model_routes::in_force(organization.id).get().await?;
    let plan_route = routes.iter().any(ModelRoute::on_own_plan);
    let signed_in = plans::standing(user.id).await?;
    let connected = matches!(signed_in, Standing::Ready | Standing::WeekUsed);
    let done = (plan_route && connected) || routes.iter().any(|route| route.api_key().is_ok());
    let own_claude = !done
        && rules::of_organization(organization.id)
            .await
            .is_ok_and(|r| r.own_computer);
    let note = match signed_in {
        _ if done => "Runs can reach a model.",
        Standing::Ready | Standing::WeekUsed => "You're signed in to ChatGPT. One more thing: let runs use your plan.",
        Standing::SignInExpired => "Your ChatGPT sign-in ended. Sign in again.",
        Standing::NotConnected if own_claude => {
            "Your own Claude Code already works. Your ChatGPT plan adds Codex, and this helper's chat."
        }
        Standing::NotConnected => "Use your ChatGPT plan, or an API key on the Models page.",
    };
    Ok(Step {
        key: "ai",
        title: "Connect an AI",
        note: note.into(),
        state: waiting_unless(done),
        optional: own_claude,
        action: "Connect my plan",
        href: Some("/accounts".into()),
    })
}

async fn code_host(organization: &Organization) -> laravel::Result<Step> {
    let connected = Integration::query()
        .filter(Integration::organization_id.eq(organization.id))
        .get()
        .await?
        .iter()
        .any(|integration| integration.provider.is_code_host() && integration.token.is_some());
    Ok(Step {
        key: "code_host",
        title: "Connect GitHub",
        note: "Or GitLab, Azure DevOps or Bitbucket. Approved changes then arrive as draft pull requests.".into(),
        state: waiting_unless(connected),
        optional: true,
        action: "Connect",
        href: Some("/integrations".into()),
    })
}

async fn project(organization: &Organization, added: bool) -> laravel::Result<Step> {
    let here = organization.may_add_project(Source::CodeHost).await?.is_ok();
    let note = match (added, here) {
        (true, _) => "Agents have a repository to work on.",
        (false, true) => "A repository agents may work on, and the check every change must pass.",
        (false, false) => "Whoever runs Tollgate adds a team's projects in its terminal, with tollgate:project.",
    };
    Ok(Step {
        key: "project",
        title: "Add a project",
        note: note.into(),
        state: waiting_unless(added),
        optional: false,
        action: "Add a project",
        href: here.then(|| format!("/organizations/{}/projects/create", organization.id)),
    })
}

/// The first change a person approved. Until then, whatever leads to one: the run that waits
/// for it, one at work on it, or a report that names what to change.
async fn approval(runs: Builder<AgentRun>, approved: bool, project: Option<u64>) -> laravel::Result<Step> {
    let latest = async |runs: Builder<AgentRun>| runs.latest(AgentRun::id).first().await;
    let waiting = latest(runs.clone().filter(AgentRun::status.eq(RunStatus::AwaitingApproval))).await?;
    let making = AgentRun::mode.eq(RunMode::Build)
        & AgentRun::team_run_id.is_null()
        & AgentRun::status.is_in([
            RunStatus::Queued,
            RunStatus::Running,
            RunStatus::AwaitingPlan,
            RunStatus::Approved,
        ]);
    let (note, action, href) = if let Some(run) = waiting {
        (
            "A change passed its checks and waits for you. Read it, then approve it.",
            "Read the change",
            format!("/runs/{}", run.id),
        )
    } else if let Some(run) = latest(runs.clone().filter(making)).await? {
        (
            "A change is being made. Once it passes its checks, you read it and approve it.",
            "See how far it is",
            format!("/runs/{}", run.id),
        )
    } else if let Some(run) = reports::latest(runs).await? {
        (
            "Your report is ready. It changed nothing, so there is nothing to approve yet. Tick in it what to fix, and start a run for that.",
            "Read the report",
            format!("/runs/{}#report", run.id),
        )
    } else {
        (
            "When a run in Build mode passes its checks, you read the exact change. Nothing leaves without your yes.",
            "Start a run",
            start_a_run(project),
        )
    };
    Ok(Step {
        key: "approval",
        title: "Approve your first change",
        note: note.into(),
        state: waiting_unless(approved),
        optional: false,
        action,
        href: Some(href),
    })
}
