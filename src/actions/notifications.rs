//! Who hears about what. Each function here is the last thing a step does, and none can
//! fail it: a message that can't be queued is logged without its address and dropped.
//! Queued messages retry on their own.

use laravel::notification;
use tollgate_core::own_computer::Window;
use tollgate_core::review::{Assessment, Shortfall};
use tollgate_core::ticket;

use crate::actions::claude_sessions::Stop;
use crate::actions::runs;
use crate::models::{
    AgentRun, ByItself, Improvement, Membership, NotificationChannel, NotificationEvent, Organization, Project,
    Reached, Role, RuleLevel, RuleSet, RuleVersion, RunMode, RunStatus, SessionEnd, User, resets_in,
};
use crate::notifications::{Notice, Person, PlanNotice, Subject};
use crate::support::artifacts::StoredAssessment;

const TITLE_CHARS: usize = 120;

/// A change waits for approval: tell the members whose approval would count toward what
/// is still needed and whom the rules let approve it.
pub async fn change_waiting(run: &AgentRun, assessment: &Assessment) {
    let shortfalls = assessment.shortfalls(&[]);
    let result = async {
        let project = Project::find_or_fail(run.project_id).await?;
        let mut people = Vec::new();
        for (role, user) in members_seeing(&project).await? {
            if role.approves_changes() && fills(role, &shortfalls) && runs::may_approve(run, &user).await? {
                people.push(user);
            }
        }
        let stored = StoredAssessment::from(assessment);
        let notice = run_notice(
            run,
            &project,
            NotificationEvent::RunAwaitingApproval,
            runs::describe(&shortfalls),
            Some(stored),
        )
        .await?;
        tell(notice, people).await
    };
    log(NotificationEvent::RunAwaitingApproval, result.await);
}

/// A run Tollgate started by itself waits for its person to start Claude Code on their
/// computer: tell them. Whoever started one themselves knows.
pub async fn person_wanted(run: &AgentRun) {
    let needed = match run.by_itself {
        Some(ByItself::MarkedTicket) => {
            "A marked ticket became this run. Read the task, then start Claude Code from the run's page."
        }
        Some(ByItself::FailedChecks) => {
            "Its checks failed, so Tollgate prepared another attempt that is told why. To go on, start Claude Code from the run's page."
        }
        Some(ByItself::AnsweredRequest) => {
            "Its pull request was answered, so Tollgate prepared another attempt that is told how. To go on, start Claude Code from the run's page."
        }
        None => return,
    };
    let event = NotificationEvent::RunWaitingForPerson;
    let result = async {
        let project = Project::find_or_fail(run.project_id).await?;
        let person = User::find_or_fail(run.requested_by_id).await?;
        let notice = run_notice(run, &project, event, needed.to_string(), None).await?;
        tell(notice, vec![person]).await
    };
    log(event, result.await);
}

/// The Claude Code that a run's person started from its page stopped before its work was done:
/// tell them why, and what they can do.
pub async fn claude_stopped(run: &AgentRun, stop: &Stop) {
    let reports = run.mode == RunMode::Analyze;
    let why = match stop.why {
        SessionEnd::SignedOut => {
            "it isn’t signed in on your computer. Open a terminal, start claude, type /login, and go on on the run's page"
        }
        SessionEnd::NothingLeft => "your Claude plan has nothing left for now. Go on on the run's page once it resets",
        SessionEnd::Refused if reports => {
            "files changed in a run that only reads, so its report doesn’t count. Start it again on the run's page"
        }
        SessionEnd::Nothing if reports => {
            "it ended without a report. Tell it more on the run's page, and start it again"
        }
        SessionEnd::TooLong if reports => {
            "it took longer than an agent may, and there is no report yet. Start it again on the run's page, with a smaller task"
        }
        _ if reports => {
            "something went wrong, and there is no report yet. Open the run to see what, and start it again"
        }
        SessionEnd::Refused => {
            "your rules refuse what it changed. Open the run to see why, and let it go on without that"
        }
        SessionEnd::Nothing => "it changed nothing. Open the run to read what it said, and answer it there",
        SessionEnd::TooLong => "it took longer than an agent may. What it did is kept, and it can go on",
        _ => "something went wrong. Open the run to see what. What it did is kept",
    };
    let which = match &stop.title {
        Some(title) => format!("Claude Code stopped at “{title}”"),
        None => "Claude Code stopped".to_string(),
    };
    let event = NotificationEvent::RunWaitingForPerson;
    let result = async {
        let project = Project::find_or_fail(run.project_id).await?;
        let person = User::find_or_fail(run.requested_by_id).await?;
        let notice = run_notice(run, &project, event, format!("{which}: {why}."), None).await?;
        tell(notice, vec![person]).await
    };
    log(event, result.await);
}

/// The plan a lead made waits for whoever started the run: tell them.
pub async fn plan_waiting(run: &AgentRun) {
    let event = NotificationEvent::RunWaitingForPerson;
    let result = async {
        let project = Project::find_or_fail(run.project_id).await?;
        let person = User::find_or_fail(run.requested_by_id).await?;
        let needed = "Read how the task is split, then start the team on the run's page.".to_string();
        let notice = run_notice(run, &project, event, needed, None).await?;
        tell(notice, vec![person]).await
    };
    log(event, result.await);
}

/// A run failed, broke a scope rule or had its delivery refused: tell the person who
/// started it, and for a refused delivery the chief engineers too.
pub async fn run_stopped(run: &AgentRun, status: RunStatus) {
    let (event, needed) = match status {
        RunStatus::Failed => (
            NotificationEvent::RunFailed,
            "Nothing will be delivered. Open the run to see what failed.",
        ),
        RunStatus::Rejected => (
            NotificationEvent::RunBlocked,
            "The change broke a scope rule, so nothing will be delivered.",
        ),
        RunStatus::Blocked => (
            NotificationEvent::RunBlocked,
            "Delivery stopped: the stored change no longer matches the one that was approved.",
        ),
        _ => return,
    };
    let result = async {
        let project = Project::find_or_fail(run.project_id).await?;
        let mut people = Vec::new();
        for (role, user) in members_seeing(&project).await? {
            let chief_hears = status == RunStatus::Blocked && role == Role::ChiefEngineer;
            if user.id == run.requested_by_id || chief_hears {
                people.push(user);
            }
        }
        let risk = run.review.as_ref().and_then(|review| review.risk.clone());
        let notice = run_notice(run, &project, event, needed.to_string(), risk).await?;
        tell(notice, people).await
    };
    log(event, result.await);
}

/// A rule version waits for a second admin: tell the members who approve rules, except
/// the one who proposed it.
pub async fn rule_version_waiting(set: &RuleSet, version: &RuleVersion) {
    let result = async {
        let organization = Organization::find_or_fail(set.organization_id).await?;
        let (scope, team, limited) = match set.level {
            RuleLevel::Org => ("Whole organization".to_string(), None, false),
            RuleLevel::Team => (
                format!("Team {}", set.team.as_deref().unwrap_or_default()),
                set.team.clone(),
                false,
            ),
            RuleLevel::Repo => match set.project_id {
                Some(id) => {
                    let project = Project::find_or_fail(id).await?;
                    (project.name, project.team, project.limited)
                }
                None => ("Project".to_string(), None, false),
            },
        };
        let mut people = Vec::new();
        for (role, user) in members(set.organization_id).await? {
            if role.approves_rules() && user.id != version.proposed_by_id {
                people.push(user);
            }
        }
        let name = ticket::headline(&set.name, TITLE_CHARS).unwrap_or_else(|| "Rules".to_string());
        let needed = if version.shadow {
            "Approval from a second admin, to run it in shadow mode"
        } else {
            "Approval from a second admin"
        };
        let notice = Notice {
            event: NotificationEvent::RuleVersionAwaitingApproval,
            organization_id: organization.id,
            organization: organization.name.clone(),
            team,
            limited,
            subject: Subject::RuleVersion { id: version.id },
            title: format!("{name}, version {}", version.number),
            project: scope,
            risk: None,
            tier: None,
            needed: needed.to_string(),
            url: format!("{}/rule-versions/{}", app_url(), version.id),
        };
        tell(notice, people).await
    };
    log(NotificationEvent::RuleVersionAwaitingApproval, result.await);
}

/// A proposal waits to be started: tell the members who start runs.
pub async fn proposal_waiting(project: &Project, improvement: &Improvement) {
    let result = async {
        let organization = Organization::find_or_fail(project.organization_id).await?;
        let mut people = Vec::new();
        for (role, user) in members_seeing(project).await? {
            if role.starts_runs() {
                people.push(user);
            }
        }
        let notice = Notice {
            event: NotificationEvent::ProposalWaiting,
            organization_id: organization.id,
            organization: organization.name.clone(),
            team: project.team.clone(),
            limited: project.limited,
            subject: Subject::Proposal { id: improvement.id },
            title: ticket::headline(&improvement.title, TITLE_CHARS)
                .unwrap_or_else(|| format!("Proposal #{}", improvement.id)),
            project: project.name.clone(),
            risk: None,
            tier: None,
            needed: "Someone to start it, or dismiss it".to_string(),
            url: format!("{}/improvements/{}", app_url(), improvement.id),
        };
        tell(notice, people).await
    };
    log(NotificationEvent::ProposalWaiting, result.await);
}

/// A limit of `person`'s own Claude plan is reached: tell them, and nobody else.
pub async fn plan_limit_reached(person: &User, reached: Reached) {
    let share = reached.used.percent();
    let resets = resets_in(reached.used);
    let detail = if reached.by_share {
        format!(
            "{share}% of it is used, and you set Tollgate to stop there. Runs on your computer go on once it resets {resets}, or as soon as you raise your limit. What Claude Code did so far is kept."
        )
    } else {
        format!(
            "All of it is used. It resets {resets}. What Claude Code did so far in your runs is kept, and you can hand it over now or go on later."
        )
    };
    tell_about_plan(
        person,
        PlanNotice {
            event: NotificationEvent::PlanLimitReached,
            heading: match reached.used.window() {
                Window::FiveHours => "Your Claude 5-hour limit is reached",
                Window::Week => "Your Claude weekly limit is reached",
            }
            .to_string(),
            detail,
            action: "See your plan".to_string(),
            url: format!("{}/accounts", app_url()),
        },
    )
    .await;
}

/// The limit `person` was told about has reset. `waiting` are the runs that wait for their
/// Claude Code.
pub async fn plan_limit_reset(person: &User, waiting: &[AgentRun]) {
    let (detail, action, url) = match waiting {
        [] => (
            "Runs on your computer can go on.".to_string(),
            "See your plan",
            format!("{}/accounts", app_url()),
        ),
        [run] => (
            format!("{} waits for your Claude Code.", run_title(run)),
            "Open the run",
            runs::run_url(run.id),
        ),
        runs => (
            format!("{} runs wait for your Claude Code.", runs.len()),
            "See what waits",
            format!("{}/dashboard", app_url()),
        ),
    };
    tell_about_plan(
        person,
        PlanNotice {
            event: NotificationEvent::PlanLimitReset,
            heading: "Your Claude limit has reset".to_string(),
            detail,
            action: action.to_string(),
            url,
        },
    )
    .await;
}

async fn tell_about_plan(user: &User, notice: PlanNotice) {
    let event = notice.event;
    let result = async {
        let person = Person::of(user).await?;
        if person.hears(event) {
            notification::to(&person).queue(notice).await?;
        }
        Ok(())
    };
    log(event, result.await);
}

/// The run's title: its tracker ticket's, as a reader sees it, or "Run #12". Never the
/// task the agent was given.
pub fn run_title(run: &AgentRun) -> String {
    run.ticket_source
        .as_ref()
        .and_then(|source| ticket::headline(&source.title, TITLE_CHARS))
        .unwrap_or_else(|| format!("Run #{}", run.id))
}

async fn run_notice(
    run: &AgentRun,
    project: &Project,
    event: NotificationEvent,
    needed: String,
    risk: Option<StoredAssessment>,
) -> laravel::Result<Notice> {
    let organization = Organization::find_or_fail(project.organization_id).await?;
    Ok(Notice {
        event,
        organization_id: organization.id,
        organization: organization.name.clone(),
        team: project.team.clone(),
        limited: project.limited,
        subject: Subject::Run { id: run.id },
        title: run_title(run),
        project: project.name.clone(),
        risk: risk.as_ref().map(|risk| risk.score),
        tier: risk.map(|risk| risk.tier),
        needed,
        url: runs::run_url(run.id),
    })
}

/// Whether someone with `role` could count toward something still needed.
fn fills(role: Role, shortfalls: &[Shortfall]) -> bool {
    let counts = role.counts_as();
    shortfalls.iter().any(|shortfall| {
        shortfall
            .requirement
            .role
            .as_deref()
            .is_none_or(|needed| counts.contains(&needed))
    })
}

/// The members who see `project`.
async fn members_seeing(project: &Project) -> laravel::Result<Vec<(Role, User)>> {
    let mut seeing = Vec::new();
    for (role, user) in members(project.organization_id).await? {
        if project.seen_by(&user, role).await? {
            seeing.push((role, user));
        }
    }
    Ok(seeing)
}

async fn members(organization_id: u64) -> laravel::Result<Vec<(Role, User)>> {
    let memberships = Membership::query()
        .filter(Membership::organization_id.eq(organization_id))
        .order_by(Membership::user_id.asc())
        .get()
        .await?;
    let mut members = Vec::new();
    for membership in memberships {
        if let Some(user) = User::find(membership.user_id).await? {
            members.push((membership.role, user));
        }
    }
    Ok(members)
}

/// Queues the notice for each person who chose a channel that reaches them, and for each
/// shared channel that hears about it. One recipient failing never stops the others.
async fn tell(notice: Notice, people: Vec<User>) -> laravel::Result<()> {
    for user in people {
        let person = Person::of(&user).await?;
        if person.hears(notice.event) {
            log(notice.event, notification::to(&person).queue(notice.clone()).await);
        }
    }
    let channels = NotificationChannel::query()
        .filter(NotificationChannel::organization_id.eq(notice.organization_id))
        .order_by(NotificationChannel::id.asc())
        .get()
        .await?;
    for channel in channels
        .iter()
        .filter(|channel| channel.hears(notice.event, notice.team.as_deref()))
        // A channel for everyone hears nothing about a project only some people see.
        .filter(|channel| !notice.limited || channel.team.is_some())
    {
        log(notice.event, notification::to(channel).queue(notice.clone()).await);
    }
    Ok(())
}

/// Requests redact their address, so the error says what failed without where.
fn log(event: NotificationEvent, result: laravel::Result<()>) {
    if let Err(error) = result {
        tracing::warn!(event = event.name(), error = %error, "a notification was not sent");
    }
}

pub fn app_url() -> String {
    laravel::config().app.url.trim_end_matches('/').to_string()
}
