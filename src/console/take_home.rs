//! The way of an approved change from the folder to the merge, in one command. It asks before each
//! step and then runs what the run's page shows for it, so it does nothing its owner didn't say
//! yes to. Where nobody can answer, it does nothing.

use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use laravel::console::{Choice, Console, PromptError, Signal, command};
use laravel::task;

use crate::actions::own_computer;
use crate::actions::progress::StepState;
use crate::actions::runs::run_url;
use crate::actions::take_home::{Left, Next, Way, is_for, left as look};
use crate::models::{AgentRun, CodeHost, Project, RunStatus};

/// How often it looks whether the change was approved.
const LOOKS: Duration = Duration::from_millis(500);

/// Take a run's change home once you approved it: into your folder, committed, pushed and on to
/// the merge. It asks before each step, and goes on where you left it.
#[command("tollgate:take-home")]
pub async fn take_home(
    /// The run's ID.
    run: u64,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(found) = AgentRun::find(run).await? else {
        console.error(format!("There is no run {run}."));
        return Ok(1);
    };
    let project = Project::find_or_fail(found.project_id).await?;
    if project.code_host != CodeHost::Local {
        console.info(format!(
            "Tollgate delivers the changes of {} itself, once they are approved: {}",
            project.name,
            run_url(run)
        ));
        return Ok(0);
    }
    if found.status == RunStatus::AwaitingApproval {
        console.info(format!("Read the change and approve it: {}", run_url(run)));
    }
    follow(console, found, &project).await
}

/// Waits until the change of `run` is approved, and then goes along with it.
pub(super) async fn follow(console: &mut Console, run: AgentRun, project: &Project) -> laravel::Result<u8> {
    let Some(run) = approved(console, run).await? else {
        return Ok(0);
    };
    if !is_for(&run, project) {
        let why = match run.status {
            RunStatus::Declined => "The change was declined, so there is nothing to take home.",
            RunStatus::SentBack => "The change was sent back to its agent, so there is nothing to take home yet.",
            _ => "The run has no approved change to take home.",
        };
        console.error(format!("{why} {}", run_url(run.id)));
        return Ok(1);
    }
    // How far it was when Git was last asked to do something.
    let mut before = None;
    // What they went on with once isn't asked again at the next step.
    let mut seen: Vec<String> = Vec::new();
    // Whoever comes back for the last step was told to once it is merged.
    let mut usual = Some(Way::Look);
    loop {
        let looking = console.spinner("Looking how far the change is…")?;
        let Some(left) = look(&run, project, true).await? else {
            looking.fail(format!("This change can't be followed. {}", run_url(run.id)))?;
            return Ok(1);
        };
        if let Some(why) = &left.unread {
            looking.fail(format!("Tollgate can't look in the folder: {}", why.escape_debug()))?;
            return Ok(1);
        }
        let step = left
            .steps
            .iter()
            .find(|step| step.state == StepState::Current)
            .map(|step| step.key);
        looking.finish(so_far(&left, step))?;
        let Some((step, next)) = step.zip(left.next.as_ref()) else {
            return finish(console, &left).await;
        };
        let now: Vec<_> = left.steps.iter().map(|step| (step.key, step.state)).collect();
        if before.as_ref() == Some(&now) {
            console.error(format!(
                "Git did that, and the change still isn't there as it was approved. See the run's page: {}",
                run_url(run.id)
            ));
            return Ok(1);
        }
        // Once it is pushed, what goes on is decided on the code host.
        if next.fetch.is_none() && left.unlike.iter().any(|file| !seen.contains(file)) {
            if !as_they_are(console, &left.unlike).await? {
                return later(console, &run);
            }
            seen.clone_from(&left.unlike);
        }
        let Some(command) = ask(console, &left, next, step, usual).await? else {
            return later(console, &run);
        };
        match command {
            Go::Run(command) => {
                if !git(console, &command).await? {
                    console.error("Git stopped, so the change goes no further. Nothing after that was done.");
                    return Ok(1);
                }
                before = Some(now);
                usual = None;
            }
            // Creating and merging it there takes a while, or no time for someone who works alone.
            Go::Open(url) => {
                open(console, &url, &left);
                usual = Some(Way::Look);
            }
            Go::Look(fetch) => {
                if !git(console, &fetch).await? {
                    console.error("Git couldn't ask. Your folder is as it was.");
                    return Ok(1);
                }
                let merged = look(&run, project, true).await?.is_some_and(|left| left.next.is_none());
                if !merged {
                    console.info(format!("It isn't merged yet, as far as {} says.", there(&left)));
                    return later(console, &run);
                }
            }
        }
    }
}

/// How far the change is, when `step` is next.
fn so_far(left: &Left, step: Option<&str>) -> String {
    let done = |key: &str| {
        left.steps
            .iter()
            .any(|step| step.key == key && step.state == StepState::Done)
    };
    let into = || left.target.as_deref().map(|target| format!("It is in {target}."));
    match step {
        Some("folder") => "It isn't in your folder yet.".into(),
        Some("committed") if left.unstaged => {
            "It is in your folder, but not all of it is staged. The commit stages it as it was approved.".into()
        }
        Some("committed") => format!("It is in your folder, on the branch {}.", left.branch),
        _ if done("merged") => into().unwrap_or_default(),
        _ if done("pushed") => format!("It is pushed to {}.", there(left)),
        _ => "It is committed.".into(),
    }
}

/// What someone said yes to.
enum Go {
    Run(String),
    /// Opens the form at this address.
    Open(String),
    /// Fetches with this command.
    Look(String),
}

/// The run once it was approved or came to an end. `None` if whoever sits here left before.
async fn approved(console: &mut Console, mut run: AgentRun) -> laravel::Result<Option<AgentRun>> {
    let waits = |run: &AgentRun| matches!(run.status, RunStatus::AwaitingApproval | RunStatus::Approved);
    if !waits(&run) {
        return Ok(Some(run));
    }
    let leaves = Arc::new(AtomicBool::new(false));
    let pressed = Arc::clone(&leaves);
    console.trap(Signal::Interrupt, move |_| pressed.store(true, Ordering::Relaxed))?;
    let waiting = console.spinner("Once it is approved, it goes on here. Ctrl+C leaves.")?;
    while waits(&run) {
        if leaves.load(Ordering::Relaxed) {
            waiting.cancel("The change waits for its approval without this terminal.")?;
            console.info(format!(
                "Go on after that with {}",
                own_computer::typed("tollgate:take-home", &run)?
            ));
            return Ok(None);
        }
        task::sleep(LOOKS).await;
        run = AgentRun::find_or_fail(run.id).await?;
    }
    match run.status {
        RunStatus::Delivered => waiting.finish("It is approved.")?,
        _ => waiting.cancel("It isn't waiting any more.")?,
    }
    Ok(Some(run))
}

/// Asks what to do at `step`, where Enter takes `usual` or else the first way there is. `None` is
/// for later.
async fn ask(
    console: &mut Console,
    left: &Left,
    next: &Next,
    step: &str,
    usual: Option<Way>,
) -> laravel::Result<Option<Go>> {
    let there = there(left);
    let target = left.target.as_deref().unwrap_or_default();
    if let ("folder", Some(command)) = (step, &next.command) {
        let asked = format!("Put the change in your folder, on the branch {}?", left.branch);
        return Ok(yes(console, asked, true).await?.then(|| Go::Run(command.clone())));
    }
    if let Some(commit) = &next.commit {
        let here = console.is_interactive();
        let mut prompt = console
            .ask("What does the change do? This is its line in the project's history.")
            .validate(|words: &String| match words.trim().is_empty() {
                true => Err("Say it in a few words."),
                false => Ok(()),
            });
        if here {
            prompt = prompt.default(&commit.usual);
        }
        let words = prompt.await;
        return Ok(answered(console, words)?.map(|words| Go::Run(commit.saying(words.trim()))));
    }
    // One way to go is a question, and more than one a choice.
    if let (Some(command), None) = (&next.command, &next.merge) {
        let asked = match step {
            "pushed" => format!("Push {target} to {there}?"),
            _ => format!("Merge it into {target}?"),
        };
        return Ok(yes(console, asked, true).await?.then(|| Go::Run(command.clone())));
    }

    let mut ways: Vec<(Way, String, &str, Go)> = Vec::new();
    if let Some(command) = &next.command {
        let label = format!("Push the branch to {there}");
        ways.push((Way::Push, label, "Nothing is merged by that", Go::Run(command.clone())));
    }
    if let Some(page) = &next.open {
        let label = format!("Open the form for the {} on {there}", request(left));
        ways.push((Way::Open, label, "You create it there", Go::Open(page.url.clone())));
    }
    if let Some(fetch) = &next.fetch {
        let label = format!("It's merged on {there}: look");
        ways.push((Way::Look, label, "Runs git fetch", Go::Look(fetch.clone())));
    }
    if let Some(merge) = &next.merge {
        let label = format!("Merge it into {target} in your folder");
        ways.push((Way::MergeHere, label, "If you work alone", Go::Run(merge.clone())));
    }
    let here = console.is_interactive();
    let mut choices: Vec<Choice<Way>> = ways
        .iter()
        .map(|(way, label, hint, _)| Choice::new(*way, label).hint(*hint))
        .collect();
    choices.push(Choice::new(Way::Later, "Leave it for later"));
    let mut prompt = console.choice("What next?", choices);
    if here {
        let there = |way: &Way| ways.iter().any(|(one, ..)| one == way);
        let first = ways.first().map_or(Way::Later, |(way, ..)| *way);
        prompt = prompt.default(usual.filter(there).unwrap_or(first));
    }
    let chosen = prompt.await;
    let chosen = answered(console, chosen)?;
    Ok(ways
        .into_iter()
        .find(|(way, ..)| Some(*way) == chosen)
        .map(|(.., go)| go))
}

/// Asks a yes or no question. Only a person's own yes counts as one: with nobody to ask it is no,
/// and Enter is `usual`.
async fn yes(console: &mut Console, asked: String, usual: bool) -> laravel::Result<bool> {
    let here = console.is_interactive();
    let mut prompt = console.confirm(asked);
    if here {
        prompt = prompt.default(usual);
    }
    let answer = prompt.await;
    Ok(answered(console, answer)?.unwrap_or(false))
}

/// What a person answered. `None` if there is nobody, or they pressed Ctrl+C.
fn answered<T>(console: &mut Console, answer: Result<T, PromptError>) -> laravel::Result<Option<T>> {
    match answer {
        Ok(answer) => Ok(Some(answer)),
        Err(PromptError::Cancelled) => Ok(None),
        Err(PromptError::NonInteractive(_)) => {
            console.info("Nobody is here to answer. Nothing was changed.");
            Ok(None)
        }
        Err(error) => Err(error.into()),
    }
}

/// Names the files nobody approved like this, and asks whether to go on. Usually not.
async fn as_they_are(console: &mut Console, unlike: &[String]) -> laravel::Result<bool> {
    console.warn("These files aren't as they were approved. Nobody read the difference:");
    for file in unlike.iter().take(20) {
        // A name can hold what would steer the terminal.
        console.warn(format!("  {}", file.escape_debug()));
    }
    if unlike.len() > 20 {
        console.warn(format!("  and {} more", unlike.len() - 20));
    }
    yes(console, "Go on with them as they are?".into(), false).await
}

/// Runs one of the page's commands as its person would, with the repository's own hooks and their
/// own sign-in. Tollgate's settings hold keys, and a hook is the repository's program, so it
/// doesn't get to see them. Returns whether it worked.
async fn git(console: &mut Console, command: &str) -> laravel::Result<bool> {
    console.line(format!("  {command}"));
    let mut shell = Command::new("sh");
    shell.args(["-c", command]);
    for name in own_computer::withheld().await? {
        shell.env_remove(name);
    }
    if console.is_interactive() {
        return Ok(task::spawn_blocking(move || shell.status()).await??.success());
    }
    let done = task::spawn_blocking(move || shell.stdin(Stdio::null()).output()).await??;
    for said in [&done.stdout, &done.stderr] {
        for line in String::from_utf8_lossy(said).lines() {
            console.line(format!("  {line}"));
        }
    }
    Ok(done.status.success())
}

/// Opens a page in the person's browser, or says where it is.
fn open(console: &mut Console, url: &str, left: &Left) {
    let opens = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let opened = console.is_interactive()
        && Command::new(opens)
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
    let request = request(left);
    console.info(match opened {
        true => format!("The form is open in your browser. There is no {request} until you create it there."),
        false => format!("Create the {request} here: {url}"),
    });
}

/// Nothing is left but the folder itself, which is still on the run's branch.
async fn finish(console: &mut Console, left: &Left) -> laravel::Result<u8> {
    let target = left.target.as_deref().unwrap_or("its branch");
    if let Some(back) = &left.back {
        let asked = match &back.switch {
            Some(_) => format!(
                "Take the folder back to {target} and remove the branch {}?",
                left.branch
            ),
            None => format!("Remove the branch {}? Its change is in {target}.", left.branch),
        };
        if yes(console, asked, true).await? {
            if let Some(switch) = &back.switch
                && !git(console, switch).await?
            {
                console.error(format!(
                    "The change is in {target}, but the folder couldn't follow. Git says why."
                ));
                return Ok(1);
            }
            // Git keeps a branch with work it doesn't find elsewhere, and that is fine.
            if !git(console, &back.remove).await? {
                console.info(format!("Git kept the branch {}.", left.branch));
            }
        } else {
            console.info(format!(
                "The change is in {target}, and the branch {} stays.",
                left.branch
            ));
            return Ok(0);
        }
    }
    console.success("Nothing is left to do.");
    Ok(0)
}

fn later(console: &mut Console, run: &AgentRun) -> laravel::Result<u8> {
    console.info(format!(
        "Go on whenever you like with {}",
        own_computer::typed("tollgate:take-home", run)?
    ));
    Ok(0)
}

/// Where a push goes, in words.
fn there(left: &Left) -> &str {
    match left.host {
        Some(CodeHost::Github) => "GitHub",
        Some(CodeHost::Gitlab) => "GitLab",
        Some(CodeHost::Bitbucket) => "Bitbucket",
        Some(CodeHost::AzureDevops) => "Azure DevOps",
        Some(CodeHost::Local) | None => left.remote.as_deref().unwrap_or("the remote"),
    }
}

fn request(left: &Left) -> &'static str {
    match left.host {
        Some(CodeHost::Gitlab) => "merge request",
        _ => "pull request",
    }
}
