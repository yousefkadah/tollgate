//! `tollgate:claude` when no run waits: it asks for the project and the task and starts one,
//! by the same checks as the New run page.

use std::ops::ControlFlow::{self, Break, Continue};
use std::time::{Duration, Instant};

use laravel::console::{Choice, Console, PromptError};
use laravel::prelude::*;
use laravel::task;
use laravel::workflow;
use tollgate_core::ticket;

use super::claude::{PULSE, not_here, report};
use super::task_box;
use crate::actions::agents::Agent;
use crate::actions::notifications::app_url;
use crate::actions::own_computer;
use crate::actions::runs::{self, LONGEST_TASK, NewRun};
use crate::models::{AgentRun, Project, ProjectPolicy, RunMode, User};
use crate::workers::coordinator;

/// How long to stay while a queue elsewhere gets the code ready.
const STAYS: Duration = Duration::from_secs(120);

/// Starts a run from what its person answers. Continues with the run to open, or breaks
/// with the command's exit code.
pub(super) async fn start(console: &mut Console, person: Option<User>) -> laravel::Result<ControlFlow<u8, u64>> {
    let form = format!("{}/runs/create", app_url());
    let person = match person {
        Some(person) => person,
        // Whoever starts a run may not be the one who approves its change, so it never guesses.
        None => match &User::query().limit(2).get().await?[..] {
            [only] => only.clone(),
            [] => {
                console.info("Nobody has an account on this Tollgate yet. Run `tollgate:setup` first.");
                return Ok(Break(0));
            }
            _ => {
                console.info(format!("No run is waiting for you. Start one in the browser: {form}"));
                console.info("Or start one here: add --as and your email address, because several people have an account on this Tollgate.");
                return Ok(Break(0));
            }
        },
    };
    if own_computer::version().is_none() {
        return Ok(Break(not_here(console)));
    }
    let Some(project) = choose_project(console, &person, &form).await? else {
        return Ok(Break(0));
    };
    let Some(task) = ask_for_task(console, &project).await? else {
        return Ok(Break(0));
    };

    person.authorize(ProjectPolicy::start_run, &project).await?;
    let new = NewRun {
        ticket: task,
        mode: RunMode::Build,
        agent: Agent::OWN_COMPUTER.into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
        security: Vec::new(),
    };
    let ready = console.spinner("Getting the code ready…")?;
    let run = match runs::submit_beside(&project, &person, new, None).await {
        Ok(run) => run,
        // The rules, a missing check or a sandbox that isn't there. The page says it the same way.
        Err(error) if error.status().is_client_error() => {
            ready.fail(format!("No run was started. {error}"))?;
            return Ok(Break(1));
        }
        Err(error) => return Err(error),
    };
    let url = runs::run_url(run.id);
    match wait(run.id).await? {
        Got::Ready => {
            ready.finish(format!("Started. You can follow it in the browser: {url}"))?;
            Ok(Continue(run.id))
        }
        Got::Ended => {
            ready.fail("The code isn’t ready.")?;
            Ok(Break(report(console, &AgentRun::find_or_fail(run.id).await?)))
        }
        Got::Stuck(why) => {
            ready.fail(format!("Tollgate can't get the code ready: {why}"))?;
            console.info(format!(
                "It tries again by itself while `serve` runs. See how it goes, or stop it: {url}"
            ));
            Ok(Break(1))
        }
        Got::Nothing => {
            ready.cancel(format!(
                "Tollgate is still getting the code ready. Run this again in a minute: {url}"
            ))?;
            Ok(Break(0))
        }
    }
}

/// The project to work on: the only one the rules allow this in, or a choice.
async fn choose_project(console: &mut Console, person: &User, form: &str) -> laravel::Result<Option<Project>> {
    let mut projects = Project::startable_by(person).await?;
    if projects.is_empty() {
        console.info(format!(
            "No run is waiting for you, and there is no project you may start one on. Add one in the browser: {}/projects",
            app_url()
        ));
        return Ok(None);
    }
    projects = own_computer::allowed_in(projects).await?;
    if projects.is_empty() {
        console.info(format!(
            "No run is waiting for you, and your rules don't allow Claude Code on your own computer. Turn on “Claude Code on people’s own computers” in them: {}/rule-sets",
            app_url()
        ));
        return Ok(None);
    }
    console.info(format!(
        "No run is waiting for you, so start one here. Or in the browser: {form}"
    ));
    if projects.len() == 1 {
        return Ok(projects.pop());
    }
    let last = AgentRun::query()
        .filter(AgentRun::requested_by_id.eq(person.id))
        .order_by(AgentRun::id.desc())
        .first()
        .await?
        .map(|run| run.project_id);
    let usual = projects
        .iter()
        .map(|project| project.id)
        .find(|id| Some(*id) == last)
        .unwrap_or(projects[0].id);
    let choices: Vec<Choice<u64>> = projects
        .iter()
        .map(|project| Choice::new(project.id, &project.name).hint(&project.repo))
        .collect();
    let chosen = console.choice("Which project?", choices).default(usual).await?;
    Ok(projects.into_iter().find(|project| project.id == chosen))
}

/// The task in the person's words, without what a reader wouldn't see. `None` if there is
/// nobody to ask, or they thought better of it.
async fn ask_for_task(console: &mut Console, project: &Project) -> laravel::Result<Option<String>> {
    let question = "What should Claude Code do?";
    console.info(format!("Describe the task for {}, or paste it.", project.name));
    let text = if console.is_interactive() {
        let example = "The total ignores the discount. Fix it, and add a test.";
        match task::spawn_blocking(move || task_box::ask(question, example, wrong_with)).await?? {
            Some(text) => text,
            None => return Err(PromptError::Cancelled.into()),
        }
    } else {
        match console.ask(question).validate(|text: &String| wrong_with(text)).await {
            Err(PromptError::NonInteractive(_)) => return Ok(None),
            answer => answer?,
        }
    };
    let inspected = ticket::inspect(&text);
    if inspected.has_hidden() {
        console.warn("This text has parts a reader would not see. Claude Code won't get them:");
        for hidden in &inspected.hidden {
            console.line(format!("  {}", hidden.describe()));
        }
        if !console
            .confirm("Start the run without what is hidden?")
            .default(false)
            .await?
        {
            console.info("No run was started.");
            return Ok(None);
        }
    }
    Ok(Some(inspected.visible))
}

/// Says what keeps `text` from being a task.
fn wrong_with(text: &str) -> Result<(), String> {
    if ticket::inspect(text).visible.trim().is_empty() {
        return Err("Describe the task first.".into());
    }
    if text.chars().count() > LONGEST_TASK {
        return Err(format!("Keep the task under {LONGEST_TASK} characters."));
    }
    Ok(())
}

/// How getting the code ready went.
enum Got {
    /// The run waits for its person.
    Ready,
    /// It ended before that.
    Ended,
    /// It failed, for this reason, and is tried again later.
    Stuck(String),
    /// Nothing happened yet.
    Nothing,
}

async fn wait(id: u64) -> laravel::Result<Got> {
    let since = Instant::now();
    loop {
        let run = AgentRun::find_or_fail(id).await?;
        // A team's command waits by itself, once the source is sealed.
        let sealed = run.has_parts() && run.seal_hash.is_some();
        if sealed || coordinator::persons_job(&run).await?.is_some() {
            return Ok(Got::Ready);
        }
        if runs::is_finished(run.status) {
            return Ok(Got::Ended);
        }
        let workflow = match run.workflow_run_id {
            Some(workflow) => workflow::find(workflow).await?,
            None => None,
        };
        let failed = workflow.and_then(|run| run.steps().iter().find_map(|step| step.error().map(String::from)));
        if let Some(why) = failed {
            return Ok(Got::Stuck(why));
        }
        if since.elapsed() > STAYS {
            return Ok(Got::Nothing);
        }
        task::sleep(PULSE).await;
    }
}
