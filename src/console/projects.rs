use std::path::PathBuf;

use laravel::console::{Console, command};
use laravel::task;
use serde_json::json;
use tollgate_core::sandbox::Stop;
use tollgate_core::solo::Source;

use crate::actions::notifications::app_url;
use crate::actions::{claude_code, project_suggestions};
use crate::models::{CameTo, Organization, Trial, TrialStep};
use crate::support::docker;

/// The most links to other repositories named for one project.
const SUBMODULES_SHOWN: usize = 20;

/// Try the projects your own Claude Code prepared with the add-to-tollgate skill, and keep
/// them on the Projects page. Nothing is added until you read it there and add it.
#[command("tollgate:suggest-projects")]
pub async fn suggest_projects(
    /// The file the skill wrote.
    file: Option<String>,
    /// Print the projects that wait to be added, as such a file, with what came of each try.
    #[arg(long)]
    show: bool,
    /// Only the project with this name.
    #[arg(long)]
    only: Option<String>,
    /// The organization's slug, if there is more than one.
    #[arg(long)]
    organization: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(organization) = named_or_only(organization.as_deref()).await? else {
        console.error("Name the organization with --organization and its slug.");
        return Ok(2);
    };
    if let Err(refusal) = organization.may_add_project(Source::Folder).await? {
        console.error(refusal.to_string());
        return Ok(1);
    }
    if show {
        return shown(&organization, only.as_deref(), console).await;
    }
    let Some(file) = file else {
        console.error("Name the file the skill wrote.");
        return Ok(2);
    };
    let text = match std::fs::read_to_string(PathBuf::from(&file)) {
        Ok(text) => text,
        Err(error) => {
            console.error(format!("{file} can't be read: {error}"));
            return Ok(2);
        }
    };
    let projects = match project_suggestions::read(&text) {
        Ok(projects) => projects,
        Err(problem) => {
            console.error(problem);
            return Ok(2);
        }
    };
    if let Some(problem) = docker::unavailable().await {
        console.error(format!("{problem} Tollgate tries the checks in it."));
        return Ok(1);
    }

    let mut wrong = false;
    let mut kept = Vec::new();
    // One on its own takes the place it had.
    let ordered = projects.len() > 1;
    for (index, project) in projects.into_iter().enumerate() {
        if only.as_ref().is_some_and(|only| *only != project.name) {
            continue;
        }
        let name = project.name.clone();
        match project_suggestions::keep(&organization, ordered.then_some(index + 1), project).await? {
            Ok(suggestion) => kept.push(suggestion),
            Err(problem) => {
                wrong = true;
                console.line(format!("{name}: {problem}"));
            }
        }
    }
    if kept.is_empty() && !wrong {
        console.error("The file has no project with that name.");
        return Ok(2);
    }

    // Stopped half-way, the containers and the copies of the code are still cleaned up.
    let shutdown = console.trap_shutdown()?;
    let stop = Stop::new();
    let watching = {
        let (shutdown, stop) = (shutdown.clone(), stop.clone());
        task::spawn(async move {
            shutdown.wait().await;
            stop.ask();
        })
    };
    let count = kept.len();
    for (index, suggestion) in kept.iter_mut().enumerate() {
        console.line(format!(
            "\n{} of {count}: {} ({})",
            index + 1,
            suggestion.name,
            suggestion.branch
        ));
        let trial = project_suggestions::try_out(suggestion, &stop, |step| {
            console.line(match step {
                TrialStep::Image => "  Building the image…",
                TrialStep::Checks => "  Trying the checks…",
                TrialStep::BrokenCode => "  Seeing whether they notice broken code…",
            });
        })
        .await?;
        let Some(trial) = trial else {
            console.line("Stopped.");
            return Ok(130);
        };
        wrong |= !trial.passed();
        for line in told(&trial) {
            console.line(line);
        }
    }
    watching.abort();
    if count > 0 {
        console.line(format!(
            "\n{} on the Projects page: {}/projects. Nothing is added until its owner adds it there.",
            if count == 1 { "It is" } else { "They are" },
            app_url()
        ));
    }
    if wrong {
        console.line(format!(
            "What failed can be fixed and tried again, as the {} skill says.",
            claude_code::ADD
        ));
    }
    Ok(u8::from(wrong))
}

async fn shown(organization: &Organization, only: Option<&str>, console: &mut Console) -> laravel::Result<u8> {
    let mut waiting = project_suggestions::open(organization).await?;
    waiting.retain(|suggestion| only.is_none_or(|only| only == suggestion.name));
    if waiting.is_empty() {
        console.error("No such project waits on the Projects page.");
        return Ok(1);
    }
    let projects: Vec<_> = waiting.iter().map(project_suggestions::as_file).collect();
    console.line(serde_json::to_string_pretty(&json!({ "projects": projects }))?);
    for suggestion in &waiting {
        console.line(format!("\n{}:", suggestion.name));
        match &suggestion.trial {
            Some(trial) => {
                for line in told(trial) {
                    console.line(line);
                }
            }
            None => console.line("  Tollgate hasn't tried it yet."),
        }
    }
    Ok(0)
}

pub async fn named_or_only(slug: Option<&str>) -> laravel::Result<Option<Organization>> {
    if let Some(slug) = slug {
        return Organization::first_where(Organization::slug.eq(slug)).await;
    }
    let mut all = Organization::query().limit(2).get().await?;
    Ok(if all.len() == 1 { all.pop() } else { None })
}

/// What came of a trial, line by line.
fn told(trial: &Trial) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(problem) = &trial.problem {
        lines.push(format!("  ✗ {problem}"));
        lines.extend(trial.printed.iter().map(|printed| indented(printed)));
    }
    for check in &trial.checks {
        let name = &check.name;
        let time = match check.seconds {
            0 => "under a second".to_string(),
            seconds => format!("{seconds}s"),
        };
        lines.push(match check.came_to {
            CameTo::Passed => format!("  ✓ {name} passed in {time}"),
            CameTo::Failed => format!("  ✗ {name} failed after {time}"),
            CameTo::TimedOut => format!("  ✗ {name} was still going after {time}, and was stopped"),
            CameTo::ProvesNothing => {
                format!("  ! {name} passes even with every file an agent may change broken, so it proves nothing")
            }
        });
        if !check.printed.is_empty() {
            lines.push(indented(&check.printed));
        }
    }
    if !trial.submodules.is_empty() {
        lines.push("  Links to other repositories, left out of every copy and closed to agents:".to_string());
        let paths = trial.submodules.iter().take(SUBMODULES_SHOWN);
        lines.extend(paths.map(|path| format!("    {}", path.escape_debug())));
        if let more @ 1.. = trial.submodules.len().saturating_sub(SUBMODULES_SHOWN) {
            lines.push(format!("    and {more} more"));
        }
        if trial.stray_submodules {
            lines.push(
                "  No .gitmodules says where they lead, so they were probably committed by accident.".to_string(),
            );
        }
    }
    lines
}

fn indented(text: &str) -> String {
    text.lines()
        .map(|line| format!("    {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}
