use laravel::console::{Console, command};
use laravel::prelude::*;

use crate::actions::evidence::{self, SigningKey};
use crate::actions::projects::{self, NewProject, Settings, Signals};
use crate::actions::runs::{self, NewRun};
use crate::actions::teams::Wanted;
use crate::actions::{
    audits, connections, exports, improvements, journal, marked_tickets, merges, outside_checks, own_computer,
    policy_repository, request_follow_ups, tokens,
};
use crate::integrations::{accounts, datadog, pagerduty, sentry};
use crate::models::{
    AgentRun, CodeHost, Organization, Project, ProjectPolicy, RunMode, RunStatus, Scope, User, Worker, WorkerLocation,
};
use crate::workers::{coordinator, runner};
use tollgate_core::people::LONGEST_TOKEN_DAYS;
use tollgate_core::rules::DataClass;

/// Start an agent run on a project, as the given user.
#[command("tollgate:run")]
pub async fn run(
    /// The project's ID.
    project: u64,
    /// What the agent should do.
    #[arg(long)]
    ticket: String,
    /// The email address of the person starting the run.
    #[arg(long = "as")]
    requester: String,
    /// analyze, assist or build.
    #[arg(long, default_value = "build")]
    mode: String,
    /// The agent to run: `command`, `claude-code`, `codex`, `gemini`, `acp`, or
    /// `claude-code-local` for Claude Code on your own computer.
    #[arg(long, default_value = "command")]
    agent: String,
    /// The branch, tag or commit to start from. Defaults to the project's default branch.
    #[arg(long)]
    base: Option<String>,
    /// Have a team of agents share the task. Its plan waits on the run's page until someone
    /// starts it.
    #[arg(long)]
    team: bool,
    /// Let the team start without anyone having read its plan.
    #[arg(long, requires = "team")]
    start_at_once: bool,
    /// Have another agent write the tests first. Whoever writes the code can't touch them.
    #[arg(long)]
    tests_first: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(mode) = parse_mode(&mode) else {
        console.error(format!("Unknown mode `{mode}`: use analyze, assist or build."));
        return Ok(2);
    };
    let project = Project::find_or_fail(project).await?;
    let Some(user) = User::first_where(User::email.eq(requester.to_lowercase())).await? else {
        console.error(format!("No user has the email address `{requester}`."));
        return Ok(2);
    };
    if !user.can(ProjectPolicy::start_run, &project).await? {
        console.error(format!("{} may not start runs on {}.", user.email, project.name));
        return Ok(1);
    }

    let run = runs::submit(
        &project,
        &user,
        NewRun {
            ticket,
            mode,
            agent,
            base_ref: base,
            ticket_source: None,
            improvement: None,
            by_itself: None,
            team: team.then_some(Wanted {
                see_first: !start_at_once,
            }),
            tests_first,
            security: Vec::new(),
        },
    )
    .await?;

    console.success(format!("Run {} started.", run.id));
    console.line(run.id.to_string());
    Ok(0)
}

/// Add a project: a repository agents may work on, and the image they run in.
#[command("tollgate:project")]
pub async fn project(
    /// The organization's slug.
    organization: String,
    /// A name for the project, unique in the organization.
    name: String,
    /// The path to a local Git repository, or the repository on the code host:
    /// `owner/name` on GitHub, `group/project` (subgroups allowed) on GitLab,
    /// `project/repository` on Azure DevOps and `workspace/repository` on Bitbucket.
    #[arg(long)]
    repo: String,
    /// Where the repository lives: local, github, gitlab, azure-devops or bitbucket.
    /// The organization needs the matching integration before runs can start.
    #[arg(long, default_value = "local")]
    host: String,
    /// The account on that code host its code goes through, such as `acme`, where the
    /// organization connected several and none of them owns the repository.
    #[arg(long)]
    account: Option<String>,
    /// The container image agents and checks run in, pinned by digest.
    #[arg(long)]
    image: String,
    /// The branch runs start from.
    #[arg(long, default_value = "main")]
    branch: String,
    /// The command that starts the agent, one argument per flag. A run naming `command`
    /// runs it with the task in `TOLLGATE_TICKET`; `acp` runs it as an Agent Client
    /// Protocol agent; `claude-code`, `codex` and `gemini` run it in place of the CLI's own program
    /// name (for example `--agent-arg claude`), with Tollgate's flags after it.
    #[arg(long = "agent-arg", required = true, allow_hyphen_values = true)]
    agent_command: Vec<String>,
    /// public, internal, confidential or restricted.
    #[arg(long, default_value = "internal")]
    data_class: String,
    /// The project's slug in the organization's Sentry. Tollgate reads its resolved
    /// errors to propose regression tests, where the rules give tests paths.
    #[arg(long)]
    sentry_project: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(organization) = Organization::first_where(Organization::slug.eq(&organization)).await? else {
        console.error(format!("No organization has the slug `{organization}`."));
        return Ok(2);
    };
    if tollgate_core::rules::DataClass::parse(&data_class).is_none() {
        console.error(format!(
            "Unknown data class `{data_class}`: use public, internal, confidential or restricted."
        ));
        return Ok(2);
    }
    if !image.contains("@sha256:") {
        console.error("Pin the image by digest, like busybox@sha256:…, so every run uses the same one.");
        return Ok(2);
    }
    if let Some(slug) = sentry_project.as_deref().filter(|slug| !sentry::is_slug(slug)) {
        console.error(format!(
            "`{slug}` is not a Sentry project slug: use lowercase letters, digits, - and _."
        ));
        return Ok(2);
    }
    let code_host = match host.as_str() {
        "local" => CodeHost::Local,
        "github" => CodeHost::Github,
        "gitlab" => CodeHost::Gitlab,
        "azure-devops" => CodeHost::AzureDevops,
        "bitbucket" => CodeHost::Bitbucket,
        _ => {
            console.error(format!(
                "Unknown host `{host}`: use local, github, gitlab, azure-devops or bitbucket."
            ));
            return Ok(2);
        }
    };
    let repo = match code_host {
        CodeHost::Local => std::fs::canonicalize(&repo)?.display().to_string(),
        _ if projects::hosted_repository(&repo, code_host) => repo,
        _ => {
            console.error(format!(
                "`{repo}` is not a repository path: {}",
                projects::REPOSITORY_FORMS
            ));
            return Ok(2);
        }
    };

    let integration_id = match account_on(&organization, code_host, &repo, account.as_deref()).await? {
        Ok(found) => found,
        Err(problem) => {
            console.error(problem);
            return Ok(2);
        }
    };

    let new = NewProject {
        name,
        code_host,
        integration_id,
        repo,
        default_branch: branch,
        data_class,
        image,
        agent_command,
        sentry_project,
    };
    let project = projects::add(&organization, new, None).await?;

    console.success(format!("Project {} added to {}.", project.name, organization.name));
    console.line(project.id.to_string());
    Ok(0)
}

/// Issue an API token for a user. The token is printed once and never stored.
#[command("tollgate:token")]
pub async fn token(
    /// The email address of the token's owner.
    email: String,
    /// A name to recognize the token by.
    #[arg(long, default_value = "cli")]
    name: String,
    /// runs:submit or runs:read. Repeat for both; both by default.
    #[arg(long = "scope")]
    scopes: Vec<String>,
    /// How many days it works, at most 365.
    #[arg(long, default_value_t = tokens::USUAL_DAYS)]
    days: u64,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(user) = User::first_where(User::email.eq(email.to_lowercase())).await? else {
        console.error(format!("No user has the email address `{email}`."));
        return Ok(2);
    };
    let mut granted = Vec::new();
    for scope in &scopes {
        let Some(parsed) = Scope::parse(scope) else {
            console.error(format!(
                "Unknown scope `{scope}`: tokens can only have runs:submit and runs:read."
            ));
            return Ok(2);
        };
        granted.push(parsed);
    }
    if granted.is_empty() {
        granted = vec![Scope::SubmitRuns, Scope::ReadRuns];
    }

    if days == 0 || days > LONGEST_TOKEN_DAYS {
        console.error(format!("A token works between 1 and {LONGEST_TOKEN_DAYS} days."));
        return Ok(2);
    }

    let (_, plain) = tokens::issue_by(None, &user, &name, granted, days).await?;
    console.success(format!("Token created, for {days} days. It is shown only now:"));
    console.line(plain);
    Ok(0)
}

/// Register a worker for an organization. Its token is printed once and never stored.
#[command("tollgate:add-worker")]
pub async fn add_worker(
    /// The organization's ID.
    organization: u64,
    /// A name to recognize the worker by, unique in the organization.
    #[arg(long)]
    name: String,
    /// local, private or cloud: where the machine runs.
    #[arg(long)]
    location: String,
    /// The most sensitive code it may see: public, internal, confidential or restricted.
    #[arg(long = "max-data-class")]
    max_data_class: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(location) = WorkerLocation::parse(&location) else {
        console.error(format!("Unknown location `{location}`: use local, private or cloud."));
        return Ok(2);
    };
    let Some(class) = DataClass::parse(&max_data_class) else {
        console.error(format!(
            "Unknown data class `{max_data_class}`: use public, internal, confidential or restricted."
        ));
        return Ok(2);
    };
    if name.trim().is_empty() || name.len() > 64 {
        console.error("Give the worker a name of 1 to 64 characters.");
        return Ok(2);
    }
    let organization = Organization::find_or_fail(organization).await?;
    let (worker, token) = coordinator::register(&organization, name.trim(), location, class).await?;
    console.success(format!(
        "Worker {} registered for {}. Its token is shown only now:",
        worker.id, organization.name
    ));
    console.line(token);
    Ok(0)
}

/// Remove a worker. Its token stops working at once, and a job it holds is never
/// answered, so its run stops when the job's time is up.
#[command("tollgate:remove-worker")]
pub async fn remove_worker(
    /// The worker's ID.
    worker: u64,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(found) = Worker::find(worker).await? else {
        console.error(format!("No worker has the ID {worker}."));
        return Ok(2);
    };
    let name = found.name.clone();
    found.delete().await?;
    console.success(format!("Worker {name} removed."));
    Ok(0)
}

/// Run this machine as a worker: ask the control plane for jobs and do them, in this
/// machine's sandbox. Needs TOLLGATE_COORDINATOR_URL and TOLLGATE_WORKER_TOKEN.
#[command("tollgate:worker", long_running)]
pub async fn worker(
    /// Stop when there is no job, rather than waiting for the next one.
    #[arg(long)]
    once: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let done = runner::work(once).await?;
    console.line(format!("Did {done} jobs."));
    Ok(0)
}

/// Check that run journals have not been edited.
#[command("tollgate:verify-journal")]
pub async fn verify_journal(
    /// Check only this run.
    run: Option<u64>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let ids = match run {
        Some(id) => vec![AgentRun::find_or_fail(id).await?.id],
        None => {
            AgentRun::query()
                .order_by(AgentRun::id.asc())
                .pluck(AgentRun::id)
                .await?
        }
    };

    let mut broken = 0;
    for id in &ids {
        match journal::verify(*id).await {
            Ok(head) => console.line(format!("run {id}: ok {head}")),
            Err(error) => {
                broken += 1;
                console.error(format!("run {id}: {error}"));
            }
        }
    }

    if broken > 0 {
        console.error(format!("{broken} of {} journals are broken.", ids.len()));
        return Ok(1);
    }
    console.success(format!("{} journals verified.", ids.len()));
    Ok(0)
}

/// Start the tickets people marked, for each project whose rules let Tollgate do that and
/// where someone switched it on. `serve` does this every minute by itself.
#[command("tollgate:start-marked")]
pub async fn start_marked(console: &mut Console) -> laravel::Result<u8> {
    let checked = marked_tickets::check_all().await?;
    for failure in &checked.failed {
        console.error(failure);
    }
    console.line(format!(
        "Started {} marked tickets; {} projects' tickets could not be read.",
        checked.started,
        checked.failed.len()
    ));
    Ok(0)
}

/// Ask the code host what became of delivered pull and merge requests that are still
/// open. The scheduler runs this every fifteen minutes.
#[command("tollgate:check-merges")]
pub async fn check_merges(console: &mut Console) -> laravel::Result<u8> {
    let checked = merges::check().await?;
    for (run, error) in &checked.failed {
        console.error(format!("run {run}: {error}"));
    }
    console.line(format!(
        "Asked about {} delivered requests: {} merged, {} closed, {} could not be checked.",
        checked.asked,
        checked.merged,
        checked.closed,
        checked.failed.len()
    ));
    Ok(0)
}

/// Read the checks other services ran on open pull and merge requests, and set Tollgate's
/// own status there once the ones the rules name passed or failed. The scheduler runs this
/// every minute.
#[command("tollgate:check-requests")]
pub async fn check_requests(console: &mut Console) -> laravel::Result<u8> {
    let looked = outside_checks::check().await?;
    for (run, error) in &looked.failed {
        console.error(format!("run {run}: {error}"));
    }
    console.line(format!(
        "Read the checks of {} open requests, {} could not be read.",
        looked.asked - looked.failed.len(),
        looked.failed.len()
    ));
    Ok(0)
}

/// Tell people whose Claude limit has reset since they were told it was reached. The
/// scheduler runs this every minute.
#[command("tollgate:check-limits")]
pub async fn check_limits(console: &mut Console) -> laravel::Result<u8> {
    let told = own_computer::tell_resets().await?;
    console.line(format!(
        "Told {told} {} that their limit has reset.",
        if told == 1 { "person" } else { "people" }
    ));
    Ok(0)
}

/// Look at open pull and merge requests: where the rules allow it, a check that failed there
/// or a comment from the team starts another attempt. The scheduler runs this every five
/// minutes.
#[command("tollgate:follow-up-requests")]
pub async fn follow_up_requests(console: &mut Console) -> laravel::Result<u8> {
    let looked = request_follow_ups::check().await?;
    for (run, error) in &looked.failed {
        console.error(format!("run {run}: {error}"));
    }
    console.line(format!(
        "Looked at {} open requests: {} attempts started, {} could not be read.",
        looked.asked,
        looked.started,
        looked.failed.len()
    ));
    Ok(0)
}

/// Ask each connected service whether its token still works, once a day. The scheduler
/// runs this hourly.
#[command("tollgate:check-connections")]
pub async fn check_connections(console: &mut Console) -> laravel::Result<u8> {
    let checked = connections::check_due().await?;
    console.line(format!(
        "Asked {} services: {} no longer accept their token.",
        checked.asked, checked.broken
    ));
    Ok(0)
}

/// Audit merged changes two weeks after their merge: whether each approved change is
/// still on its branch, was reworked, or was reverted. The scheduler runs this hourly.
#[command("tollgate:audit-deliveries")]
pub async fn audit_deliveries(console: &mut Console) -> laravel::Result<u8> {
    let audited = audits::check().await?;
    for (run, error) in &audited.failed {
        console.error(format!("run {run}: {error}"));
    }
    console.line(format!(
        "Audited {} merged changes: {} kept, {} reworked, {} reverted, {} could not be read.",
        audited.audited,
        audited.kept,
        audited.reworked,
        audited.reverted,
        audited.failed.len()
    ));
    Ok(0)
}

/// Ask the source of each started proposal, two weeks after its change merged, whether
/// its signal came back. The scheduler runs this hourly.
#[command("tollgate:follow-up-proposals")]
pub async fn follow_up_proposals(console: &mut Console) -> laravel::Result<u8> {
    let followed = improvements::follow_up().await?;
    for failure in &followed.failed {
        console.error(failure);
    }
    console.line(format!(
        "Followed up {} proposals: {} came back, {} could not be read.",
        followed.followed_up,
        followed.came_back,
        followed.failed.len()
    ));
    Ok(0)
}

/// The account a project's code goes through: the one `named`, or else the one that is
/// meant. None while nothing is connected there, which a connection made later changes.
async fn account_on(
    organization: &Organization,
    host: CodeHost,
    repo: &str,
    named: Option<&str>,
) -> laravel::Result<Result<Option<u64>, String>> {
    let Some(provider) = host.provider() else {
        return Ok(match named {
            Some(_) => Err("A repository on this computer goes through no account.".to_string()),
            None => Ok(None),
        });
    };
    let mut there = accounts::of_organization(organization.id).await?;
    there.retain(|one| one.provider == provider);
    let chose = match named {
        Some(name) => {
            let found: Vec<_> = there.iter().filter(|one| one.goes_by(name)).collect();
            match found.as_slice() {
                [account] => Some(account.id),
                [] => return Ok(Err(format!("{name} isn't connected on {}.", provider.label()))),
                several => return Ok(Err(format!("Say which one: {}.", accounts::listed(several)))),
            }
        }
        None if there.is_empty() => return Ok(Ok(None)),
        None => None,
    };
    Ok(accounts::for_repository(&there, host, repo, chose)
        .map(|account| Some(account.id))
        .map_err(|problem| match named {
            Some(_) => problem,
            None => format!("{problem} Name it with --account."),
        }))
}

/// The project `project` names in the organization with the slug `organization`.
async fn named(organization: &str, project: &str, console: &mut Console) -> laravel::Result<Option<Project>> {
    let Some(organization) = Organization::first_where(Organization::slug.eq(organization)).await? else {
        console.error(format!("No organization has the slug `{organization}`."));
        return Ok(None);
    };
    let found = Project::first_where(Project::organization_id.eq(organization.id) & Project::name.eq(project)).await?;
    if found.is_none() {
        console.error(format!("{} has no project named `{project}`.", organization.name));
    }
    Ok(found)
}

/// Change a project's name, branch, data class or image. What is left out stays as it is,
/// and runs under way keep the image they started with.
#[command("tollgate:change-project")]
pub async fn change_project(
    /// The organization's slug.
    organization: String,
    /// The project's name now.
    project: String,
    /// Its new name.
    #[arg(long)]
    name: Option<String>,
    /// The branch runs start from.
    #[arg(long)]
    branch: Option<String>,
    /// The container image agents and checks run in. Without a digest, it is pinned to the
    /// one it has now.
    #[arg(long)]
    image: Option<String>,
    /// public, internal, confidential or restricted.
    #[arg(long)]
    data_class: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(mut found) = named(&organization, &project, console).await? else {
        return Ok(2);
    };
    if let Some(class) = data_class.as_deref().filter(|class| DataClass::parse(class).is_none()) {
        console.error(format!(
            "Unknown data class `{class}`: use public, internal, confidential or restricted."
        ));
        return Ok(2);
    }
    if let Some(branch) = branch.as_deref().filter(|branch| !projects::is_branch(branch)) {
        console.error(format!("`{branch}` is not a branch's name."));
        return Ok(2);
    }
    let image = match image {
        Some(image) => match projects::pin(&image).await? {
            Ok(image) => Some(image),
            Err(problem) => {
                console.error(problem);
                return Ok(2);
            }
        },
        None => None,
    };
    let now = Settings::of(&found);
    let settings = Settings {
        name: name.unwrap_or(now.name),
        default_branch: branch.unwrap_or(now.default_branch),
        data_class: data_class.unwrap_or(now.data_class),
        image: image.unwrap_or(now.image),
    };
    match projects::change(&mut found, settings, None).await? {
        Ok(true) => console.success(format!("{} is changed. It runs in {}.", found.name, found.image)),
        Ok(false) => console.line("Nothing changed: it was set to that already."),
        Err(refused) => {
            console.error(refused.reason());
            return Ok(1);
        }
    }
    Ok(0)
}

/// Remove a project, or bring one back. Nothing starts in a removed project; its runs,
/// rules and journal stay.
#[command("tollgate:remove-project")]
pub async fn remove_project(
    /// The organization's slug.
    organization: String,
    /// The project's name.
    project: String,
    /// Bring it back instead.
    #[arg(long)]
    undo: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(mut found) = named(&organization, &project, console).await? else {
        return Ok(2);
    };
    if undo {
        projects::restore(&mut found, None).await?;
        console.success(format!("{project} is back."));
        return Ok(0);
    }
    if let Err(problem) = projects::remove(&mut found, None).await? {
        console.error(problem);
        return Ok(1);
    }
    console.success(format!("{project} is removed. Bring it back with --undo."));
    Ok(0)
}

/// Say where a project's production signals come from. A source left out is no longer
/// read for the project. Proposals still need rules that give their kind paths.
#[command("tollgate:signals")]
pub async fn signals(
    /// The organization's slug.
    organization: String,
    /// The project's name.
    project: String,
    /// The project's slug in the organization's Sentry.
    #[arg(long)]
    sentry: Option<String>,
    /// The ID of the project's PagerDuty service, such as PT4KHLK.
    #[arg(long)]
    pagerduty: Option<String>,
    /// The tag that marks the project's Datadog monitors, such as service:api.
    #[arg(long)]
    datadog: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(mut found) = named(&organization, &project, console).await? else {
        return Ok(2);
    };
    if let Some(slug) = sentry.as_deref().filter(|slug| !sentry::is_slug(slug)) {
        console.error(format!(
            "`{slug}` is not a Sentry project slug: use lowercase letters, digits, - and _."
        ));
        return Ok(2);
    }
    if let Some(service) = pagerduty.as_deref().filter(|service| !pagerduty::is_id(service)) {
        console.error(format!(
            "`{service}` is not a PagerDuty service ID: use the capital letters and digits from the service's address."
        ));
        return Ok(2);
    }
    if let Some(tag) = datadog.as_deref().filter(|tag| !datadog::is_tag(tag)) {
        console.error(format!(
            "`{tag}` is not a Datadog tag: use lowercase letters, digits, _, -, :, . and /, such as service:api."
        ));
        return Ok(2);
    }
    let before = Signals::of(&found);
    let signals = Signals {
        sentry: sentry.clone(),
        pagerduty_name: before.pagerduty_name.filter(|_| before.pagerduty == pagerduty),
        pagerduty: pagerduty.clone(),
        datadog: datadog.clone(),
    };
    projects::hear_from(&mut found, signals, None).await?;
    let mut read = Vec::new();
    if let Some(slug) = &sentry {
        read.push(format!("the errors Sentry project {slug} resolved"));
    }
    if let Some(service) = &pagerduty {
        read.push(format!("the incidents PagerDuty service {service} resolved"));
    }
    if let Some(tag) = &datadog {
        read.push(format!("the Datadog monitors tagged {tag}"));
    }
    if read.is_empty() {
        console.success(format!("{project} no longer reads production signals."));
    } else {
        console.success(format!("{project} reads {}.", read.join(", ")));
    }
    Ok(0)
}

/// Read production signals and propose improvements: a regression test for each error
/// Sentry resolved, an alert for each PagerDuty incident a person opened, and a runbook
/// for each incident monitoring opened and each Datadog monitor that fired, for projects
/// whose rules give that kind paths. The scheduler runs this
/// hourly; a person starts each proposal from the console.
#[command("tollgate:collect-signals")]
pub async fn collect_signals(console: &mut Console) -> laravel::Result<u8> {
    let collected = improvements::collect().await?;
    for failure in &collected.failed {
        console.error(failure.clone());
    }
    console.line(format!(
        "Proposed {} improvements; {} sources could not be read.",
        collected.proposed,
        collected.failed.len()
    ));
    Ok(0)
}

/// Read each organization's policy repository and draft the rules that changed. The
/// scheduler runs this every five minutes; drafts take effect only once one admin
/// proposes them and a second approves.
#[command("tollgate:check-policy-repositories")]
pub async fn check_policy_repositories(console: &mut Console) -> laravel::Result<u8> {
    let failed = policy_repository::check_all().await?;
    for failure in &failed {
        console.error(failure.clone());
    }
    console.line(format!("{} policy repositories could not be read.", failed.len()));
    Ok(0)
}

/// Deliver each organization's record to its export destinations. The scheduler runs
/// this every minute; a destination that fails is tried again later, and runs never
/// wait for it.
#[command("tollgate:export")]
pub async fn export(console: &mut Console) -> laravel::Result<u8> {
    for exported in exports::export_due().await? {
        match exported.failure {
            Some(reason) => console.error(format!("{}: {reason}", exported.name)),
            None if exported.records > 0 => {
                console.line(format!("{}: {} records sent.", exported.name, exported.records))
            }
            None => {}
        }
    }
    Ok(0)
}

/// Make a key for signing evidence. Prints it once; Tollgate never stores it.
#[command("tollgate:evidence-key")]
pub async fn evidence_key(console: &mut Console) -> laravel::Result<u8> {
    let key = SigningKey::generate()?;
    let id = SigningKey::parse(&key)?.keyid();
    console.line("Add this to the server's environment and keep it secret:");
    console.line(format!("TOLLGATE_EVIDENCE_KEY={key}"));
    console.line(format!("Its key ID is {id}."));
    Ok(0)
}

/// Check delivered runs' evidence: signed by this deployment's key, and matching the run.
#[command("tollgate:verify-evidence")]
pub async fn verify_evidence(
    /// Check only this run.
    run: Option<u64>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(key) = SigningKey::configured()? else {
        console.error("TOLLGATE_EVIDENCE_KEY is not set, so there is no key to check against.");
        return Ok(1);
    };
    let runs = match run {
        Some(id) => vec![AgentRun::find_or_fail(id).await?],
        None => {
            AgentRun::query()
                .filter(AgentRun::status.eq(RunStatus::Delivered))
                .order_by(AgentRun::id.asc())
                .get()
                .await?
        }
    };

    let mut failed = 0;
    for run in &runs {
        let problems = evidence::check(run, key.public_key()).await?;
        if problems.is_empty() {
            console.line(format!("run {}: ok", run.id));
        } else {
            failed += 1;
            console.error(format!("run {}: {}", run.id, problems.join("; ")));
        }
    }
    if failed > 0 {
        console.error(format!("{failed} of {} runs' evidence failed.", runs.len()));
        return Ok(1);
    }
    console.success(format!("{} runs' evidence verified.", runs.len()));
    Ok(0)
}

fn parse_mode(mode: &str) -> Option<RunMode> {
    match mode {
        "analyze" => Some(RunMode::Analyze),
        "assist" => Some(RunMode::Assist),
        "build" => Some(RunMode::Build),
        _ => None,
    }
}
