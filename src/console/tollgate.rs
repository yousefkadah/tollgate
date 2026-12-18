use laravel::console::{Console, command};
use laravel::model::create;
use laravel::prelude::*;

use crate::actions::runs::{self, NewRun};
use crate::actions::{journal, tokens};
use crate::models::{AgentRun, CodeHost, Organization, Project, ProjectPolicy, RunMode, Scope, User};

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
    /// The agent to run.
    #[arg(long, default_value = "command")]
    agent: String,
    /// The branch, tag or commit to start from. Defaults to the project's default branch.
    #[arg(long)]
    base: Option<String>,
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
    /// The path to a local Git repository.
    #[arg(long)]
    repo: String,
    /// The container image agents and checks run in, pinned by digest.
    #[arg(long)]
    image: String,
    /// The branch runs start from.
    #[arg(long, default_value = "main")]
    branch: String,
    /// The command that runs the agent, one argument per flag.
    #[arg(long = "agent-arg", required = true, allow_hyphen_values = true)]
    agent_command: Vec<String>,
    /// public, internal, confidential or restricted.
    #[arg(long, default_value = "internal")]
    data_class: String,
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
    let repo = std::fs::canonicalize(&repo)?.display().to_string();

    let project = create!(Project {
        organization_id: organization.id,
        name: &name,
        code_host: CodeHost::Local,
        repo,
        default_branch: branch,
        data_class,
        image,
        agent_command,
    })
    .await?;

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

    let (_, plain) = tokens::issue(&user, &name, granted).await?;
    console.success("Token created. It is shown only now:");
    console.line(plain);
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

fn parse_mode(mode: &str) -> Option<RunMode> {
    match mode {
        "analyze" => Some(RunMode::Analyze),
        "assist" => Some(RunMode::Assist),
        "build" => Some(RunMode::Build),
        _ => None,
    }
}
