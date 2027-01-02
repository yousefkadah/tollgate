//! Wishes that touch several projects. Someone says what they want. An agent that can change
//! nothing reads the projects and plans tasks for them: their own Claude Code after one press,
//! or in the sandbox the agent the rules name for studies. They correct the plan, and once they
//! say yes each task becomes an ordinary run of theirs, which starts when the ones it builds on
//! are merged.
//!
//! The trust core reads the plan and writes what each run is told (`tollgate_core::wish`). A yes
//! to a plan approves no change.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use laravel::console::Shutdown;
use laravel::db::{self, Builder, Json};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::{cache, task};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tollgate_core::hash::sha256;
use tollgate_core::request::Followed;
use tollgate_core::sandbox::Stop;
use tollgate_core::tree::remove_tree;
use tollgate_core::wish::{self, Before, Chosen, Context, Plan, Unnamed};

use crate::actions::agents::Agent;
use crate::actions::progress::StepState;
use crate::actions::reading::{self, Read, Reading};
use crate::actions::runs::{self, NewRun};
use crate::actions::studies::{self, About, Files};
use crate::actions::unattended::AtWork;
use crate::actions::{change_sets, claude_sessions, journal, merges, own_computer, people, rules, take_home};
use crate::integrations::TicketSource;
use crate::models::{
    AgentRun, CodeHost, Corrections, Organization, Project, ProjectPolicy, ReadingPlace, RunMode, StudiedProject,
    Study, User, Wish, WishFile, WishPolicy, WishTask,
};
use crate::support::apart;
use crate::support::awake::Awake;
use crate::support::meanwhile::{self, since};

/// How long a page waits for the program that reads to begin or to end.
const PATIENCE: Duration = Duration::from_secs(6);

/// How long that program may take to begin, and how long nothing is heard of it at work, before
/// it counts as gone.
const BEGINS_SECONDS: u64 = 20;
const SILENT_SECONDS: u64 = 30;

/// How long a task may take from being taken up to having its run.
const STARTS_SECONDS: u64 = 120;

/// The most files of a wish, and the most they hold together.
pub const MOST_FILES: usize = 8;
pub const MOST_BYTES: u64 = 16 * 1024 * 1024;

/// The longest title of a wish nobody read yet, in characters.
const LONGEST_TITLE: usize = 140;

/// The most kept of what an agent said last.
const LONGEST_WORDS: usize = 4000;

const STARTED: &str = "The tasks of this wish have started, so its plan stays as it is.";
const READS: &str = "An agent reads for this wish already.";
const CHANGED: &str = "The plan has changed since you read it. Look at it again.";
const MOVED: &str = "Something happened to this task meanwhile. Look at it again.";

/// Why a reading ended that nobody was told the end of.
pub const GONE: &str = "Nothing was heard of the agent any more, as when the computer was switched off.";

/// What someone wants.
pub struct NewWish {
    pub words: String,
    pub ticket_source: Option<TicketSource>,
    pub files: Vec<NewFile>,
    pub projects: Vec<Project>,
    pub place: ReadingPlace,
}

/// A file someone adds to what they want.
pub struct NewFile {
    /// What its person calls it.
    pub name: String,
    pub content: Vec<u8>,
    /// The ticket it holds the text of.
    pub ticket: Option<TicketSource>,
}

impl NewFile {
    /// The ticket `source` says `text`, without what it hides, as a file for the agent that reads.
    pub fn of(source: TicketSource, text: &str) -> NewFile {
        let (tracker, reference) = (source.provider.label(), &source.reference);
        NewFile {
            // All of it is the name, not only what stands behind the last slash.
            name: format!("{tracker} {reference}.md").replace('/', "-"),
            content: format!("The ticket {reference} from {tracker} belongs to this wish. It says:\n\n{text}\n")
                .into_bytes(),
            ticket: Some(source),
        }
    }
}

/// What a person says to a plan.
pub struct Reply {
    /// The [`digest`] of the plan they read.
    pub plan: String,
    pub chosen: Corrections,
}

/// What the program that reads does now, as it last said.
#[derive(Serialize, Deserialize)]
struct Kept {
    reads: Option<AtWork>,
    heard_at: Timestamp,
}

fn key(wish: &Wish) -> String {
    format!("wish.{}.{}", wish.id, wish.readings)
}

pub(crate) async fn find(id: u64) -> laravel::Result<Wish> {
    Wish::find_or_fail(id).await
}

/// Where the files of the wish with this `id` are kept, by number, until its tasks start.
fn files_dir(id: u64) -> PathBuf {
    runs::settings().work_dir().join("wishes").join(id.to_string())
}

fn refuse<T>(why: impl Into<String>) -> laravel::Result<T> {
    Err(laravel::abort_with(409, why.into()))
}

/// Why `user` can't have an agent read at `place` now, for them to read, if they can't.
pub async fn why_not(place: ReadingPlace, user: &User) -> laravel::Result<Option<String>> {
    match place {
        ReadingPlace::OwnComputer => claude_sessions::why_not(true, user).await,
        ReadingPlace::Sandbox => Ok(None),
    }
}

/// Keeps what `person` wants for `organization`, without having anyone read for it yet. Callers
/// authorize, and choose only projects an agent may read at that place.
pub async fn make(organization: &Organization, person: &User, new: NewWish) -> laravel::Result<Wish> {
    let made = create!(Wish {
        organization_id: organization.id,
        asked_by_id: person.id,
        words: new.words,
        ticket_source: new.ticket_source.map(Json),
        files: Json(named(&[], &new.files)),
        projects: Json(studies::folders(&new.projects)?),
        place: new.place,
        asked_at: laravel::now(),
        // Nobody reads for it until they are asked.
        ended_at: Some(laravel::now()),
    })
    .await?;
    keep_files(made.id, 0, new.files).await?;
    find(made.id).await
}

/// The files `there` are and the `new` ones, each under the name it is laid out with.
fn named(there: &[WishFile], new: &[NewFile]) -> Vec<WishFile> {
    let mut all = there.to_vec();
    for file in new {
        let taken: Vec<String> = all.iter().map(|file| file.name.clone()).collect();
        all.push(WishFile {
            name: wish::file_name(&file.name, &taken),
            bytes: file.content.len() as u64,
            ticket: file.ticket.clone(),
        });
    }
    all
}

/// Keeps `files` for the wish with this `id`, which has `before` of them already.
async fn keep_files(id: u64, before: usize, files: Vec<NewFile>) -> laravel::Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let dir = files_dir(id);
    Ok(task::spawn_blocking(move || -> std::io::Result<()> {
        if before == 0 {
            // Another Tollgate may have left some for the same number here.
            let _ = fs::remove_dir_all(&dir);
        }
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
        for (index, file) in files.into_iter().enumerate() {
            fs::write(dir.join((before + index + 1).to_string()), file.content)?;
        }
        Ok(())
    })
    .await??)
}

/// The folder the files of `wish` are read in, which no project has.
fn files_folder(wish: &Wish) -> String {
    let taken = |name: &str| wish.projects.iter().any(|one| one.folder.to_lowercase() == name);
    let mut names = std::iter::once("attached".to_string()).chain((2..).map(|number| format!("attached-{number}")));
    names.find(|name| !taken(name)).unwrap_or_default()
}

fn file_paths(wish: &Wish) -> Vec<String> {
    let folder = files_folder(wish);
    wish.files
        .iter()
        .map(|file| format!("{folder}/{}", file.name))
        .collect()
}

/// Puts the files of `wish` beside its projects in `source`.
pub(crate) async fn lay_files(wish: &Wish, source: &Path) -> laravel::Result<()> {
    if wish.files.is_empty() {
        return Ok(());
    }
    let (kept, paths) = (files_dir(wish.id), file_paths(wish));
    let (folder, source) = (source.join(files_folder(wish)), source.to_path_buf());
    Ok(task::spawn_blocking(move || -> std::io::Result<()> {
        fs::create_dir(folder)?;
        for (index, path) in paths.iter().enumerate() {
            fs::copy(kept.join((index + 1).to_string()), source.join(path))?;
        }
        Ok(())
    })
    .await??)
}

/// What an agent that plans `wish` is asked about `studied`, its projects as they were laid out.
pub(crate) async fn brief(wish: &Wish, studied: &[StudiedProject]) -> laravel::Result<String> {
    let projects = studies::told(studied).await?;
    let files = file_paths(wish);
    let plan = plan_of(wish)?;
    let chosen = wish.chosen.as_ref().map(|chosen| Chosen::from(&chosen.0));
    let before = match (&wish.answer, &plan, &chosen) {
        (Some(answer), Some(plan), Some(chosen)) => Some(Before { answer, plan, chosen }),
        _ => None,
    };
    Ok(wish::plan_task(&wish::Asked {
        wish: &wish.words,
        projects: &projects,
        files: &files,
        before,
    }))
}

impl From<&Corrections> for Chosen {
    fn from(given: &Corrections) -> Chosen {
        Chosen {
            answers: given.answers.clone(),
            without: given.without.iter().copied().collect(),
            added: given.added.iter().copied().collect(),
            note: given.note.clone(),
        }
    }
}

/// The plan of `wish`, if there is one, with only the places that are there.
pub fn plan_of(wish: &Wish) -> laravel::Result<Option<Plan>> {
    let Some(answer) = &wish.answer else {
        return Ok(None);
    };
    let folders: Vec<&str> = wish.projects.iter().map(|one| one.folder.as_str()).collect();
    let mut plan = Plan::read(answer, &folders).map_err(laravel::Error::msg)?;
    let absent = wish.absent.as_ref().map_or(&[][..], |absent| &absent[..]);
    for task in &mut plan.tasks {
        let project = task.project.clone();
        task.builds_on.retain_mut(|found| {
            let inside = inside(&project, &found.place.path);
            let there = !absent.contains(&format!("{project}/{inside}"));
            found.place.path = inside;
            there
        });
    }
    Ok(Some(plan))
}

/// What tells the plan of `wish` from every other. A yes is to the one its person read.
pub fn digest(wish: &Wish) -> Option<String> {
    let answer = wish.answer.as_ref()?;
    Some(sha256(answer.as_bytes()).to_hex())
}

/// The wish in one sentence, or its first line until an agent said one.
pub fn title(wish: &Wish) -> String {
    let said = plan_of(wish).ok().flatten().map(|plan| plan.wish);
    said.unwrap_or_else(|| {
        let first = wish.words.lines().map(str::trim).find(|line| !line.is_empty());
        let first = first.unwrap_or_default();
        match first.chars().count() > LONGEST_TITLE {
            true => format!("{}…", first.chars().take(LONGEST_TITLE).collect::<String>().trim_end()),
            false => first.to_string(),
        }
    })
}

/// The path in its project, which agents name with and without the folder before it.
fn inside(project: &str, path: &str) -> String {
    let inside = path.strip_prefix(project).and_then(|rest| rest.strip_prefix('/'));
    inside.unwrap_or(path).to_string()
}

/// The reading `wish` is at, unless it ended or another took its place.
fn reading_of(wish: &Wish) -> Builder<Wish> {
    Wish::query().filter(Wish::id.eq(wish.id) & Wish::readings.eq(wish.readings) & Wish::ended_at.is_null())
}

/// Ends the reading `wish` is at without a plan. Returns whether it hadn't ended yet.
async fn end(wish: &Wish, problem: Option<String>, said: Option<String>) -> laravel::Result<bool> {
    let reading = reading_of(wish);
    let ended = update!(reading {
        ended_at: Some(laravel::now()),
        problem,
        said: said.as_deref().map(last_words),
    });
    Ok(ended.await? == 1)
}

/// Keeps what an agent planned for `wish`, or why there is no plan. The one before stays until
/// there is another, and what comes after the reading ended counts for nothing. `read` holds the
/// projects with the commits it read.
pub(crate) async fn planned(
    wish: &Wish,
    read: &[StudiedProject],
    answered: Result<(String, Files), String>,
) -> laravel::Result<Result<(), String>> {
    let folders: Vec<&str> = wish.projects.iter().map(|one| one.folder.as_str()).collect();
    let planned = answered.map_err(|why| (why, None)).and_then(|(answer, files)| {
        Plan::read(&answer, &folders)
            .map(|plan| absent(&plan, &files))
            .map_err(|why| {
                let problem = format!("The agent wrote no plan that Tollgate can read: {why}.");
                (problem, Some(answer.clone()))
            })
            .map(|absent| (answer, absent))
    });
    let (answer, absent) = match planned {
        Ok(planned) => planned,
        Err((problem, said)) => {
            end(wish, Some(problem.clone()), said).await?;
            return Ok(Err(problem));
        }
    };
    let mut projects = wish.projects.0.clone();
    for one in &mut projects {
        one.commit = read
            .iter()
            .find(|read| read.id == one.id)
            .and_then(|read| read.commit.clone());
    }
    let reading = reading_of(wish);
    let kept = update!(reading {
        ended_at: Some(laravel::now()),
        problem: None::<String>,
        answer: Some(answer),
        absent: Some(Json(absent)),
        projects: Json(projects),
        chosen: None::<Json<Corrections>>,
    });
    Ok(match kept.await? {
        0 => Err("nobody waited for it any more".into()),
        _ => Ok(()),
    })
}

fn last_words(said: &str) -> String {
    said.chars().take(LONGEST_WORDS).collect()
}

/// The places `plan` names that aren't among `files`, nor a folder of theirs.
fn absent(plan: &Plan, files: &Files) -> Vec<String> {
    let places = plan.tasks.iter().flat_map(|task| {
        let found = task.builds_on.iter();
        found.map(|found| format!("{}/{}", task.project, inside(&task.project, &found.place.path)))
    });
    let is_there = |place: &str| {
        let below = format!("{}/", place.trim_end_matches('/'));
        files.contains(place) || files.iter().any(|file| file.starts_with(&below))
    };
    places.filter(|place| !is_there(place)).collect()
}

/// How the reading for a wish stands.
pub enum Stands {
    /// An agent reads: with what Claude Code does now, or as this run in the sandbox.
    Reads(Option<AtWork>, Option<Box<AgentRun>>),
    /// Nobody does any more, and there was no word of an end.
    Gone,
    Ended,
}

/// Whether an agent reads for `wish` now.
pub async fn stands(wish: &Wish) -> laravel::Result<Stands> {
    if wish.ended_at.is_some() {
        return Ok(Stands::Ended);
    }
    if wish.place == ReadingPlace::Sandbox {
        let study = Study::query()
            .filter(Study::wish_id.eq(wish.id) & Study::finished_at.is_null())
            .latest(Study::id)
            .first()
            .await?;
        return Ok(match study.and_then(|study| study.agent_run_id) {
            Some(run) => Stands::Reads(None, AgentRun::find(run).await?.map(Box::new)),
            None => Stands::Gone,
        });
    }
    if let Some(kept) = cache::get::<Kept>(&key(wish)).await? {
        return Ok(match since(kept.heard_at) < SILENT_SECONDS {
            true => Stands::Reads(kept.reads, None),
            false => Stands::Gone,
        });
    }
    let began = wish.began_at.unwrap_or(wish.asked_at);
    Ok(match since(began) < BEGINS_SECONDS {
        true => Stands::Reads(None, None),
        false => Stands::Gone,
    })
}

/// Notes that `person` wants an agent to read for `wish`, again if there is a plan, with what
/// they say to it, and with `files` beside those it has. Refuses it, for people to read, where
/// nobody may or one does already.
pub async fn ask(wish: &mut Wish, person: &User, reply: Option<Reply>, files: Vec<NewFile>) -> laravel::Result<()> {
    if wish.started_at.is_some() {
        return refuse(STARTED);
    }
    if matches!(stands(wish).await?, Stands::Reads(..)) {
        return refuse(READS);
    }
    if let Some(why) = why_not(wish.place, person).await? {
        return refuse(why);
    }
    for one in wish.projects.iter() {
        let project = Project::find(one.id).await?;
        let Some(project) = project.filter(|project| project.removed_at.is_none()) else {
            return refuse(format!("{} isn’t a project any more. Write the wish anew.", one.folder));
        };
        // The rules may have changed since.
        if wish.place == ReadingPlace::OwnComputer && !own_computer::may_read(&project).await? {
            return refuse(format!(
                "The rules don’t let Claude Code on your computer read {}.",
                project.name
            ));
        }
    }
    let chosen = match (plan_of(wish)?, reply) {
        (Some(plan), Some(reply)) => {
            check(wish, &plan, &reply)?;
            Some(reply.chosen)
        }
        // One came since they looked.
        (Some(_), None) => return refuse(CHANGED),
        (None, _) => None,
    };
    if wish.place == ReadingPlace::OwnComputer && task::spawn_blocking(own_computer::version).await?.is_none() {
        return refuse(claude_sessions::not_here());
    }

    // Of two presses at once, one counts.
    let (there, all) = (wish.files.0.clone(), named(&wish.files, &files));
    let open =
        Wish::query().filter(Wish::id.eq(wish.id) & Wish::readings.eq(wish.readings) & Wish::started_at.is_null());
    let asked = update!(open {
        readings: wish.readings + 1,
        files: Json(all),
        asked_at: laravel::now(),
        began_at: None::<Timestamp>,
        asked_to_stop_at: None::<Timestamp>,
        ended_at: None::<Timestamp>,
        problem: None::<String>,
        said: None::<String>,
        chosen: chosen.map(Json),
    });
    if asked.await? == 0 {
        return refuse(READS);
    }
    *wish = find(wish.id).await?;
    clean_up(wish).await;
    if let Err(error) = keep_files(wish.id, there.len(), files).await {
        let reading = reading_of(wish);
        update!(reading {
            ended_at: Some(laravel::now()),
            problem: Some(format!("Your files couldn’t be kept: {error}")),
            files: Json(there),
        })
        .await?;
        return Err(error);
    }
    Ok(())
}

/// Refuses a `reply` to another plan than the one of `wish`, which is `plan`.
fn check(wish: &Wish, plan: &Plan, reply: &Reply) -> laravel::Result<()> {
    let chosen = &reply.chosen;
    let fits = |numbers: &[usize], most: usize| numbers.iter().all(|number| (1..=most).contains(number));
    match digest(wish).is_some_and(|digest| digest == reply.plan)
        && chosen.answers.len() <= plan.questions.len()
        && fits(&chosen.without, plan.tasks.len())
        && fits(&chosen.added, plan.later.len())
    {
        true => Ok(()),
        false => refuse(CHANGED),
    }
}

/// Has an agent read for `wish` apart from whatever asked for it, as [`ask`] says. What keeps it
/// from starting is the problem of the wish.
pub async fn read(wish: &mut Wish, person: &User, reply: Option<Reply>, files: Vec<NewFile>) -> laravel::Result<()> {
    ask(wish, person, reply, files).await?;
    let problem = match wish.place {
        ReadingPlace::Sandbox => in_the_sandbox(wish, person).await?,
        ReadingPlace::OwnComputer => {
            let begun = match apart::start(&["tollgate:read-wish", &wish.id.to_string()]) {
                Ok(mut program) => {
                    let begun = has_begun(&mut program, wish.id).await;
                    apart::look_after(program);
                    begun?
                }
                Err(error) => Err(format!("Tollgate couldn’t start its program for it: {error}.")),
            };
            begun.err()
        }
    };
    if problem.is_some() {
        end(wish, problem, None).await?;
    }
    Ok(())
}

/// Has the agent the rules name for studies read for `wish`. Returns why it doesn't, if so.
async fn in_the_sandbox(wish: &Wish, person: &User) -> laravel::Result<Option<String>> {
    let organization = Organization::find_or_fail(wish.organization_id).await?;
    let mut projects = Vec::new();
    for one in wish.projects.iter() {
        projects.push(Project::find_or_fail(one.id).await?);
    }
    match studies::start(&organization, person, &projects, About::Wish(wish.id)).await {
        Ok(_) => Ok(None),
        Err(error) if error.status().is_client_error() => Ok(Some(error.to_string())),
        Err(error) => Err(error),
    }
}

/// Waits a moment until `program` begins to read for the wish with this `id`.
async fn has_begun(program: &mut Child, id: u64) -> laravel::Result<Result<(), String>> {
    let asked = Instant::now();
    loop {
        let ended = program.try_wait()?.is_some();
        match Wish::find(id).await? {
            Some(wish) if ended && wish.began_at.is_none() => {
                return Ok(Err(format!(
                    "Tollgate’s program for it ended before it began. {} says why.",
                    apart::log_path().display()
                )));
            }
            Some(wish) if wish.began_at.is_none() && asked.elapsed() < PATIENCE => {
                task::sleep(Duration::from_millis(50)).await;
            }
            _ => return Ok(Ok(())),
        }
    }
}

/// Stops the agent that reads for `wish`, and waits a moment until it did.
pub async fn stop(wish: &Wish, person: &User) -> laravel::Result<()> {
    match stands(wish).await? {
        Stands::Ended => return Ok(()),
        Stands::Reads(_, Some(run)) => match runs::stop(&run, person).await {
            // Tollgate was stopped after the run was over, before the wish heard of it.
            Err(error) if error.status().as_u16() == 409 => {}
            stopped => stopped?,
        },
        Stands::Reads(..) => {
            let reading = reading_of(wish);
            update!(reading {
                asked_to_stop_at: Some(laravel::now())
            })
            .await?;
            let since = Instant::now();
            while since.elapsed() < PATIENCE && reading_of(wish).count().await? > 0 {
                task::sleep(Duration::from_millis(100)).await;
            }
            return Ok(());
        }
        Stands::Gone => {}
    }
    let open = Study::query().filter(Study::wish_id.eq(wish.id) & Study::finished_at.is_null());
    update!(open {
        finished_at: Some(laravel::now()),
        failure: Some("its person stopped it".to_string()),
    })
    .await?;
    let now = find(wish.id).await?;
    let reading =
        Wish::query().filter(Wish::id.eq(wish.id) & Wish::readings.eq(wish.readings) & Wish::started_at.is_null());
    update!(reading {
        ended_at: Some(laravel::now()),
        problem: stopped(&now),
    })
    .await
    .map(drop)
}

/// What the page says of a reading its person stopped. Nothing, if the plan before is there.
fn stopped(wish: &Wish) -> Option<String> {
    wish.answer
        .is_none()
        .then(|| "You stopped it before there was a plan.".into())
}

/// Takes `wish` away, with its files. One whose tasks started stays.
pub async fn remove(wish: Wish) -> laravel::Result<()> {
    if wish.started_at.is_some() {
        return refuse("The tasks of this wish have started, so it stays.");
    }
    if matches!(stands(&wish).await?, Stands::Reads(..)) {
        return refuse("An agent reads for this wish. Stop it first.");
    }
    remove_files(wish.id).await?;
    remove_folders(&wish).await?;
    wish.delete().await
}

async fn remove_files(id: u64) -> laravel::Result<()> {
    let dir = files_dir(id);
    Ok(task::spawn_blocking(move || remove_tree(&dir)).await??)
}

/// What the folders begin with that Claude Code reads in for `wish`. Another Tollgate on this
/// computer may have one with the same number.
fn folders_of(wish: &Wish) -> String {
    format!("wish-{}-{}-", wish.id, wish.created_at.as_second())
}

/// Where Claude Code reads for `wish` now.
fn root(wish: &Wish) -> laravel::Result<PathBuf> {
    Ok(own_computer::own_dir()?.join(format!("{}{}", folders_of(wish), wish.readings)))
}

/// Removes every folder Claude Code read in for `wish`. Each goes once its reading ends, unless
/// the program that read was killed.
async fn remove_folders(wish: &Wish) -> laravel::Result<()> {
    let (dir, start) = (own_computer::own_dir()?, folders_of(wish));
    Ok(task::spawn_blocking(move || -> std::io::Result<()> {
        let Ok(listing) = fs::read_dir(dir) else {
            return Ok(());
        };
        for item in listing.flatten() {
            if item.file_name().to_string_lossy().starts_with(&start) {
                remove_tree(&item.path())?;
            }
        }
        Ok(())
    })
    .await??)
}

/// [`remove_folders`], for when something more important waits.
async fn clean_up(wish: &Wish) {
    if let Err(error) = remove_folders(wish).await {
        tracing::warn!(%error, wish = wish.id, "could not remove what was read for a wish");
    }
}

/// Whether nobody reads any more in the `folder` of this name, one that was made for a wish.
pub(crate) async fn is_left_behind(folder: &str) -> laravel::Result<bool> {
    let Some(id) = folder.split('-').nth(1).and_then(|id| id.parse::<u64>().ok()) else {
        return Ok(false);
    };
    let Some(wish) = Wish::find(id).await? else {
        return Ok(false);
    };
    let Some(reading) = folder.strip_prefix(&folders_of(&wish)) else {
        return Ok(false);
    };
    Ok(reading != wish.readings.to_string() || !matches!(stands(&wish).await?, Stands::Reads(..)))
}

/// Has Claude Code read for the wish with this `id`, as its person asked. Does nothing if nobody
/// did, or if a program had it before.
pub async fn carry_out(id: u64, shutdown: &Shutdown) -> laravel::Result<()> {
    let waiting = Wish::query().filter(Wish::id.eq(id) & Wish::began_at.is_null() & Wish::ended_at.is_null());
    if update!(waiting {
        began_at: Some(laravel::now())
    })
    .await?
        == 0
    {
        return Ok(());
    }
    let wish = find(id).await?;
    let _awake = Awake::hold();
    let stop = Stop::new();
    let reading = wish.readings;
    let watching = task::spawn(reading::watch(shutdown.clone(), stop.clone(), async move || {
        let now = Wish::find(id).await?;
        // A computer that slept may find that its person went on without it.
        let waited = now.filter(|now| now.readings == reading && now.ended_at.is_none());
        Ok(waited.is_none_or(|now| now.asked_to_stop_at.is_some()))
    }));
    let board: Arc<Mutex<Option<AtWork>>> = Arc::default();
    let stands = || board.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let says = || Kept {
        reads: stands(),
        heard_at: laravel::now().timestamp(),
    };
    let tells = |does| *board.lock().unwrap_or_else(PoisonError::into_inner) = does;
    let root = root(&wish)?;
    let work = async {
        let read = read_here(&wish, &root, &stop, tells).await;
        keep(&wish, read).await
    };
    let kept = meanwhile::told(&key(&wish), stands, says, work).await;
    watching.abort();
    // It takes a while for big projects, and what came of it is kept already.
    if let Err(error) = remove_tree(&root) {
        tracing::warn!(%error, wish = id, "could not remove what was read for a wish");
    }
    kept
}

/// Keeps what came of a reading for `wish`.
async fn keep(wish: &Wish, read: laravel::Result<(Read, Vec<StudiedProject>, Files)>) -> laravel::Result<()> {
    let (problem, said) = match read {
        Ok((Read::Answered(answer), studied, files)) => {
            return planned(wish, &studied, Ok((answer, files))).await.map(drop);
        }
        Ok((Read::Stopped, ..)) => {
            let now = Wish::find(wish.id).await?;
            let problem = match now.is_some_and(|wish| wish.asked_to_stop_at.is_some()) {
                true => stopped(wish),
                false => Some("Tollgate’s program for it was stopped.".into()),
            };
            (problem, None)
        }
        Ok((Read::Nothing { problem, said }, ..)) => (Some(problem), said),
        // Its person is nowhere near the log.
        Err(error) => {
            tracing::error!(%error, wish = wish.id, "could not read for a wish");
            (Some(format!("Something went wrong: {error}")), None)
        }
    };
    end(wish, problem, said).await.map(drop)
}

/// Lays the projects of `wish` and its files out in `root` and has Claude Code plan. Returns the
/// projects with their commits, and every file, as well.
async fn read_here(
    wish: &Wish,
    root: &Path,
    stop: &Stop,
    tells: impl Fn(Option<AtWork>),
) -> laravel::Result<(Read, Vec<StudiedProject>, Files)> {
    remove_tree(root)?;
    // Source code, so for this person's eyes only.
    fs::DirBuilder::new().recursive(true).mode(0o700).create(root)?;
    let source = root.join("source");
    fs::create_dir(&source)?;
    let (studied, files, _) = studies::lay_out(&wish.projects, root, &source).await?;
    lay_files(wish, &source).await?;
    if stop.asked() {
        return Ok((Read::Stopped, studied, files));
    }
    let task = root.join("task");
    fs::write(&task, brief(wish, &studied).await?)?;
    let reading = Reading {
        id: wish.id,
        person: wish.asked_by_id,
        source: &source,
        task: &task,
    };
    Ok((reading.carry_out(stop, tells).await?, studied, files))
}

/// Starts the tasks of `wish` as `person` corrected them, each as their run with `agent` once
/// those it waits for are merged. Callers authorize that they may decide about the wish.
pub async fn begin(wish: &Wish, person: &User, reply: Reply, agent: &str) -> laravel::Result<()> {
    let Some(plan) = plan_of(wish)? else {
        return refuse("There is no plan to start yet.");
    };
    let stands = stands(wish).await?;
    if matches!(stands, Stands::Reads(..)) {
        return refuse("An agent is making the plan again. Wait for it, or stop it.");
    }
    check(wish, &plan, &reply)?;
    let chosen = reply.chosen;
    let mut projects = BTreeMap::new();
    for one in wish.projects.iter() {
        projects.insert(one.folder.clone(), Project::find(one.id).await?);
    }
    let limited = projects
        .iter()
        .filter(|(_, project)| project.as_ref().is_none_or(|one| one.limited));
    let unnamed = limited.map(|(folder, project)| Unnamed {
        project: folder,
        name: project.as_ref().map_or(folder, |project| &project.name),
    });
    let unnamed: Vec<Unnamed<'_>> = unnamed.collect();
    let context = Context {
        wish: &wish.words,
        unnamed: &unnamed,
    };
    let unusable = |why: String| laravel::abort_with(422, why);
    let jobs = plan.jobs(&Chosen::from(&chosen), &context).map_err(unusable)?;
    let mut ids = Vec::new();
    for job in &jobs {
        let project = projects.get(&job.project).and_then(Option::as_ref);
        let Some(project) = project.filter(|project| project.removed_at.is_none()) else {
            return Err(unusable(format!(
                "{} isn’t a project any more. Take its tasks out.",
                job.project
            )));
        };
        if !person.can(ProjectPolicy::start_run, project).await? {
            return Err(unusable(format!(
                "You can’t start runs in {}. Take its tasks out.",
                project.name
            )));
        }
        if let Some(why) = unfit(project, agent).await? {
            return Err(unusable(why));
        }
        ids.push(project.id);
    }

    // The plan from before holds if nobody makes another any more.
    if matches!(stands, Stands::Gone) && !end(wish, Some(GONE.into()), None).await? {
        return refuse(CHANGED);
    }
    let started = laravel::now();
    db::transaction(async |_tx| {
        let open = Wish::query().filter(
            Wish::id.eq(wish.id)
                & Wish::readings.eq(wish.readings)
                & Wish::started_at.is_null()
                & Wish::ended_at.is_not_null(),
        );
        let claimed = update!(open {
            started_at: Some(started),
            started_by_id: Some(person.id),
            agent: Some(agent.to_string()),
            chosen: Some(Json(chosen)),
            // Why there was no better plan doesn't matter any more.
            problem: None::<String>,
            said: None::<String>,
        })
        .await?;
        if claimed == 0 {
            return refuse("Something happened to this wish meanwhile. Look at it again.");
        }
        for (index, (job, project_id)) in jobs.into_iter().zip(ids).enumerate() {
            create!(WishTask {
                wish_id: wish.id,
                project_id,
                number: number(index + 1),
                title: job.title,
                task: job.task,
                waits_for: Json(job.waits_for.into_iter().map(number).collect()),
            })
            .await?;
        }
        let tasks = WishTask::query().filter(WishTask::wish_id.eq(wish.id)).count().await?;
        journal::record_organization(
            wish.organization_id,
            "wish.started",
            json!({ "wish": wish.id, "tasks": tasks, "agent": agent, "by": people::named(person) }),
        )
        .await
        .map(drop)
    })
    .await?;
    // No agent reads them again.
    if let Err(error) = remove_files(wish.id).await {
        tracing::warn!(%error, wish = wish.id, "could not remove the files of a wish");
    }
    clean_up(wish).await;
    go_on_beside(wish.id).await
}

/// Why no run of `agent` would start in `project` however often it is tried, for people to read,
/// if so. The task's page would only say it later, one task at a time.
async fn unfit(project: &Project, agent: &str) -> laravel::Result<Option<String>> {
    let rules = rules::combine(&rules::in_force(project).await?)?;
    let name = &project.name;
    Ok(match Agent::named(agent) {
        None => Some("Choose who writes the changes.".into()),
        Some(Agent::Acp | Agent::Command) if project.agent_command.is_empty() => Some(format!(
            "{name} has no command that starts an agent. Choose another agent."
        )),
        Some(Agent::OwnComputer) if !rules.own_computer => Some(format!(
            "The rules of {name} don’t let Claude Code on your computer work there. Choose another agent."
        )),
        Some(_) if !rules.allows_agent(agent) => {
            Some(format!("The rules of {name} don’t allow this agent. Choose another."))
        }
        Some(_) if rules.checks.is_empty() => Some(format!(
            "{name} has no required checks, so no change to it could be verified. Add one to its rules first."
        )),
        Some(_) => None,
    })
}

/// Starts the tasks of the wish with this `id` whose turn it is, beside a page that gives up on
/// its answer sooner than several may start.
async fn go_on_beside(id: u64) -> laravel::Result<()> {
    let start = async move {
        let mut wish = find(id).await?;
        go_on(&mut wish).await.map(drop)
    };
    runs::beside(start, PATIENCE).await
}

fn number(place: usize) -> i32 {
    i32::try_from(place).unwrap_or(i32::MAX)
}

/// The tasks of `wish`, in the order they are merged.
pub async fn tasks_of(wish: &Wish) -> laravel::Result<Vec<WishTask>> {
    WishTask::query()
        .filter(WishTask::wish_id.eq(wish.id))
        .order_by(WishTask::number.asc())
        .get()
        .await
}

/// How far a task is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Far {
    /// The ones it builds on aren't merged yet, or it starts any moment.
    Waits,
    /// It didn't start.
    Problem,
    /// Its run goes on.
    Open,
    /// Its change was declined, closed or never came to be.
    Stopped,
    /// Its change is where the next run of its project starts from.
    Merged,
    /// Its person went on without it.
    LeftOut,
}

/// A task and how far it is, with the latest attempt at its change.
pub struct Going {
    pub task: WishTask,
    pub project: Project,
    pub far: Far,
    pub run: Option<AgentRun>,
}

/// How far each task of `wish` is.
pub async fn going(wish: &Wish) -> laravel::Result<Vec<Going>> {
    let mut all = Vec::new();
    for task in tasks_of(wish).await? {
        let project = Project::find_or_fail(task.project_id).await?;
        let (far, run) = match look_at(&task).await? {
            (Far::Merged, Some(run)) if task.merged_at.is_none() => (is_in(&run, &project).await?, Some(run)),
            looked => looked,
        };
        all.push(Going {
            task,
            project,
            far,
            run,
        });
    }
    Ok(all)
}

/// How far each task of `wish` was when Tollgate last looked, for a list of many.
pub async fn how_far(wish: &Wish) -> laravel::Result<Vec<Far>> {
    let mut all = Vec::new();
    for task in tasks_of(wish).await? {
        all.push(match settled(&task) {
            Some(far) => far,
            None => match look_at(&task).await?.0 {
                Far::Merged => Far::Open,
                far => far,
            },
        });
    }
    Ok(all)
}

/// How far `task` is for good, if it is.
fn settled(task: &WishTask) -> Option<Far> {
    match task {
        _ if task.left_out_at.is_some() => Some(Far::LeftOut),
        _ if task.merged_at.is_some() => Some(Far::Merged),
        _ => None,
    }
}

/// How far `task` is, with the latest attempt at its change. One counts as merged here once its
/// change was handed over for good, which [`is_in`] looks into.
async fn look_at(task: &WishTask) -> laravel::Result<(Far, Option<AgentRun>)> {
    let run = match task.agent_run_id {
        Some(id) => AgentRun::find(id).await?,
        None => None,
    };
    let Some(run) = run else {
        let far = match settled(task) {
            Some(far) => far,
            None if task.problem.is_some() || died(task) => Far::Problem,
            None => Far::Waits,
        };
        return Ok((far, None));
    };
    let attempts = change_sets::attempts(&run).await?;
    let far = settled(task).unwrap_or_else(|| match change_sets::standing(&attempts) {
        Followed::Merged => Far::Merged,
        Followed::Open => Far::Open,
        Followed::Stopped => Far::Stopped,
    });
    Ok((far, attempts.into_iter().next_back()))
}

/// Whether Tollgate was stopped in the middle of starting `task`.
fn died(task: &WishTask) -> bool {
    task.agent_run_id.is_none() && task.claimed_at.is_some_and(|at| since(at) > STARTS_SECONDS)
}

/// `task` as it was read, unless something happened to it since.
fn as_read(task: &WishTask) -> Builder<WishTask> {
    let same = WishTask::id.eq(task.id) & WishTask::left_out_at.is_null();
    let same = match task.agent_run_id {
        Some(run) => same & WishTask::agent_run_id.eq(run),
        None => same & WishTask::agent_run_id.is_null(),
    };
    WishTask::query().filter(match task.claimed_at {
        Some(at) => same & WishTask::claimed_at.eq(at),
        None => same & WishTask::claimed_at.is_null(),
    })
}

/// Whether the change of `run`, which was delivered, is where the next run of `project` starts
/// from. A code host says so itself. What was handed over as a patch is looked for in the folder.
async fn is_in(run: &AgentRun, project: &Project) -> laravel::Result<Far> {
    if project.code_host != CodeHost::Local {
        return Ok(Far::Merged);
    }
    let is_done = |left: take_home::Left| match left.steps.iter().find(|step| step.key == "merged") {
        Some(merged) => merged.state == StepState::Done && left.here,
        // There is no branch it could be merged into.
        None => left
            .steps
            .iter()
            .any(|step| step.key == "committed" && step.state == StepState::Done),
    };
    Ok(match take_home::left(run, project, false).await?.is_some_and(is_done) {
        true => Far::Merged,
        false => Far::Open,
    })
}

/// The numbers of the tasks that nothing has to wait for any more: the merged ones, and those
/// left out once what they waited for is in.
fn passed(all: &[Going]) -> BTreeSet<i32> {
    let mut passed = BTreeSet::new();
    // Each waits only for those before it.
    for one in all {
        let free = one.task.waits_for.iter().all(|number| passed.contains(number));
        if one.far == Far::Merged || (one.far == Far::LeftOut && free) {
            passed.insert(one.task.number);
        }
    }
    passed
}

/// Starts the tasks of `wish` whose turn it is. Returns how many it started.
pub async fn go_on(wish: &mut Wish) -> laravel::Result<usize> {
    if wish.started_at.is_none() || wish.finished_at.is_some() {
        return Ok(0);
    }
    let mut all = going(wish).await?;
    for one in &mut all {
        let task = &mut one.task;
        if one.far == Far::Merged && task.merged_at.is_none() {
            // Nobody has to look again, in a folder least of all.
            update!(task {
                merged_at: Some(laravel::now())
            })
            .await?;
        } else if one.far == Far::Problem && take_up(wish, task).await? {
            one.far = Far::Open;
        }
    }
    let passed = passed(&all);
    if all.iter().all(|one| passed.contains(&one.task.number)) {
        update!(wish {
            finished_at: Some(laravel::now())
        })
        .await?;
        return Ok(0);
    }
    let mut started = 0;
    for one in all {
        let turn = one.task.waits_for.iter().all(|number| passed.contains(number));
        if one.far == Far::Waits && one.task.claimed_at.is_none() && turn {
            started += usize::from(start(wish, one.task, &one.project).await?);
        }
    }
    Ok(started)
}

/// Starts the run of `task`, unless another program does. Why it doesn't start is said on the
/// page of the wish.
async fn start(wish: &Wish, mut task: WishTask, project: &Project) -> laravel::Result<bool> {
    let open = WishTask::query().filter(
        WishTask::id.eq(task.id)
            & WishTask::claimed_at.is_null()
            & WishTask::agent_run_id.is_null()
            & WishTask::left_out_at.is_null(),
    );
    if update!(open {
        claimed_at: Some(laravel::now())
    })
    .await?
        == 0
    {
        return Ok(false);
    }
    let problem = match submit(wish, &task, project).await {
        Ok(Ok((run, person))) => {
            update!(task {
                agent_run_id: Some(run.id),
                problem: None::<String>,
            })
            .await?;
            journal::record(&run, "run.from_wish", json!({ "wish": wish.id, "task": task.number })).await?;
            if run.on_own_computer() {
                // The run is there either way, and its page has the button.
                let why = claude_sessions::start(&run, &person, claude_sessions::Asked::default()).await;
                if let Some(why) = why?.err() {
                    update!(task { problem: Some(why) }).await?;
                }
            }
            return Ok(true);
        }
        Ok(Err(why)) => why,
        Err(error) if error.status().is_client_error() => error.to_string(),
        Err(error) => {
            tracing::error!(%error, wish = wish.id, task = task.number, "could not start a task of a wish");
            format!("Something went wrong: {error}")
        }
    };
    update!(task {
        claimed_at: None::<Timestamp>,
        problem: Some(problem),
    })
    .await?;
    Ok(false)
}

/// Gives `task` the run that was recorded for it when Tollgate was stopped in the middle of
/// starting it, so that it gets no second one. Returns whether there is one.
async fn take_up(wish: &Wish, task: &WishTask) -> laravel::Result<bool> {
    let (true, Some(person), Some(claimed)) = (died(task), wish.started_by_id, task.claimed_at) else {
        return Ok(false);
    };
    let recorded = AgentRun::query()
        .filter(
            AgentRun::project_id.eq(task.project_id)
                & AgentRun::requested_by_id.eq(person)
                & AgentRun::ticket.eq(task.task.clone())
                & AgentRun::previous_run_id.is_null()
                & AgentRun::created_at.ge(claimed),
        )
        .order_by(AgentRun::id.asc())
        .first()
        .await?;
    let Some(run) = recorded else {
        return Ok(false);
    };
    if WishTask::query()
        .filter(WishTask::agent_run_id.eq(run.id))
        .exists()
        .await?
    {
        return Ok(false);
    }
    let waiting = as_read(task);
    let taken = update!(waiting {
        agent_run_id: Some(run.id),
        problem: None::<String>,
    });
    if taken.await? == 0 {
        return Ok(false);
    }
    journal::record(&run, "run.from_wish", json!({ "wish": wish.id, "task": task.number })).await?;
    Ok(true)
}

/// Makes `task` a run of whoever said yes to the plan, if they may still start it.
async fn submit(wish: &Wish, task: &WishTask, project: &Project) -> laravel::Result<Result<(AgentRun, User), String>> {
    let person = match wish.started_by_id {
        Some(id) => User::find(id).await?,
        None => None,
    };
    let Some(person) = person else {
        return Ok(Err("Whoever said yes to this plan isn’t here any more.".into()));
    };
    if project.removed_at.is_some() {
        return Ok(Err(format!("{} isn’t a project any more.", project.name)));
    }
    // One that a person can't look at any more goes no further for them either.
    if !person.can(ProjectPolicy::start_run, project).await? || !person.can(WishPolicy::decide, wish).await? {
        return Ok(Err(format!(
            "{} can’t start runs in {} any more.",
            person.name, project.name
        )));
    }
    let new = NewRun {
        ticket: task.task.clone(),
        mode: RunMode::Build,
        agent: wish.agent.clone().unwrap_or_default(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
        security: Vec::new(),
    };
    let run = runs::submit_beside(project, &person, new, None).await?;
    Ok(Ok((run, person)))
}

/// Starts every task whose turn it is, in all wishes. Asks the code hosts first about the
/// requests that a task waits for. Returns how many it started.
pub async fn go_on_with_all() -> laravel::Result<usize> {
    let open = Wish::query()
        .filter(Wish::started_at.is_not_null() & Wish::finished_at.is_null())
        .order_by(Wish::id.asc())
        .get()
        .await?;
    let mut started = 0;
    for mut wish in open {
        // One that can't go on keeps no other.
        let went = async {
            hear_of_merges(&wish).await?;
            go_on(&mut wish).await
        }
        .await;
        match went {
            Ok(more) => started += more,
            Err(error) => tracing::warn!(%error, wish = wish.id, "could not go on with a wish"),
        }
    }
    Ok(started)
}

async fn hear_of_merges(wish: &Wish) -> laravel::Result<()> {
    let mut all = Vec::new();
    for task in tasks_of(wish).await? {
        let (far, run) = look_at(&task).await?;
        all.push((task, far, run));
    }
    let awaited: BTreeSet<i32> = all
        .iter()
        .filter(|(_, far, _)| *far == Far::Waits)
        .flat_map(|(task, ..)| task.waits_for.iter().copied())
        .collect();
    for (task, _, run) in all {
        if let Some(run) = run
            && awaited.contains(&task.number)
            && merges::is_open(&run)
            && let Err(error) = merges::ask(run).await
        {
            tracing::warn!(%error, wish = wish.id, "could not ask whether a task's change is merged");
        }
    }
    Ok(())
}

/// Has the task of `wish` with this `number`, which didn't start, try again.
pub async fn start_again(wish: &Wish, number: i32) -> laravel::Result<()> {
    let all = going(wish).await?;
    let Some(one) = all.into_iter().find(|one| one.task.number == number) else {
        return Err(laravel::abort(404));
    };
    if one.far != Far::Problem {
        return refuse("This task has started, or it waits for its turn.");
    }
    if !take_up(wish, &one.task).await? {
        let waiting = as_read(&one.task);
        let cleared = update!(waiting {
            claimed_at: None::<Timestamp>,
            problem: None::<String>,
        });
        if cleared.await? == 0 {
            return refuse(MOVED);
        }
    }
    go_on_beside(wish.id).await
}

/// Goes on without the task of `wish` with this `number`, or without any that has no run yet.
/// What waited for one of them waits for what that one waited for.
pub async fn leave_out(wish: &Wish, number: Option<i32>) -> laravel::Result<()> {
    for one in going(wish).await? {
        if number.is_some_and(|number| number != one.task.number) {
            continue;
        }
        let may = match one.far {
            // Its run is there any moment.
            Far::Waits => one.task.claimed_at.is_none(),
            Far::Problem => true,
            Far::Stopped => number.is_some(),
            Far::LeftOut => continue,
            Far::Open | Far::Merged => false,
        };
        let task = as_read(&one.task);
        let left_out = may
            && update!(task {
                left_out_at: Some(laravel::now())
            })
            .await?
                == 1;
        if !left_out && number.is_some() {
            return refuse(match may {
                true => MOVED,
                false => "This task is under way. Stop or decline its run first.",
            });
        }
    }
    go_on_beside(wish.id).await
}

/// Notes that `run`, which tries the task of `earlier` again, does it for the same wish.
pub async fn carried_over(earlier: &AgentRun, run: &AgentRun) -> laravel::Result<()> {
    let attempts = change_sets::attempts(earlier).await?;
    let ids: Vec<u64> = attempts.iter().map(|attempt| attempt.id).collect();
    let theirs = WishTask::agent_run_id.is_in(ids) & WishTask::left_out_at.is_null();
    let Some(task) = WishTask::first_where(theirs).await? else {
        return Ok(());
    };
    let same = as_read(&task);
    let carried = update!(same {
        agent_run_id: Some(run.id),
        problem: None::<String>,
    });
    if carried.await? == 0 {
        return Ok(());
    }
    let said = json!({ "wish": task.wish_id, "task": task.number });
    journal::record(run, "run.from_wish", said).await.map(drop)
}

/// The wish `run` does a task of, and which.
pub async fn of_run(run: &AgentRun) -> laravel::Result<Option<(Wish, WishTask)>> {
    let attempts = change_sets::attempts(run).await?;
    let ids: Vec<u64> = attempts.iter().map(|attempt| attempt.id).collect();
    let Some(task) = WishTask::first_where(WishTask::agent_run_id.is_in(ids)).await? else {
        return Ok(None);
    };
    Ok(Some((find(task.wish_id).await?, task)))
}
