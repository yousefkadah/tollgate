//! Studies of how projects are built. A person asks for one, and an agent reads the projects
//! together with no way to change anything: their own Claude Code on their plan, or in the
//! sandbox the agent the rules name, as a run that only analyzes. It is told
//! how people linked them and what became of what it suggested before. The trust core reads
//! what it found (`structure::Structure`).
//!
//! A study decides nothing. A person starts a suggestion as an ordinary run, or turns it
//! down and says why.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::time::Duration;

use laravel::db::Json;
use laravel::model::{create, update};
use laravel::task;
use serde_json::{Value, json};
use tollgate_core::rules::{DataClass, EffectiveScope};
use tollgate_core::seal::Seal;
use tollgate_core::structure::{
    Earlier, MAX_PROJECTS, Structure, Studied, Suggestion as Suggested, kept_from_agents, structure_task,
};
use tollgate_core::tree::{Manifest, remove_tree};

use crate::actions::runs::{NewRun, RunDirs};
use crate::actions::{change_sets, guides, journal, own_computer, rules, runs};
use crate::integrations::OutcomeState;
use crate::models::{
    AgentRun, Organization, Project, ProjectUse, RunMode, RunStatus, StudiedProject, Study, SuggestedPlace, Suggestion,
    SuggestionState, User,
};

/// The longest a study may take: several projects are more to read than one change.
const PATIENCE: Duration = Duration::from_secs(30 * 60);

/// The most earlier suggestions a study is told of.
const REMEMBERED: u64 = 60;

/// The projects of `organization` a study may read: those whose rules let a person's own
/// Claude Code work on them.
pub async fn readable(organization: &Organization) -> laravel::Result<Vec<Project>> {
    let projects = Project::kept()
        .filter(Project::organization_id.eq(organization.id))
        .order_by(Project::name.asc())
        .get()
        .await?;
    let mut readable = Vec::new();
    for project in projects {
        if own_computer::may_read(&project).await? {
            readable.push(project);
        }
    }
    Ok(readable)
}

/// The projects of `organization` whose rules name an agent that studies them in the
/// sandbox.
pub async fn sandboxed(organization: &Organization) -> laravel::Result<Vec<Project>> {
    let projects = Project::kept()
        .filter(Project::organization_id.eq(organization.id))
        .order_by(Project::name.asc())
        .get()
        .await?;
    let mut named = Vec::new();
    for project in projects {
        let levels = rules::in_force(&project).await?;
        if rules::combine(&levels).is_ok_and(|rules| rules.study.is_some()) {
            named.push(project);
        }
    }
    Ok(named)
}

/// Asks for a study of `projects` on `person`'s own computer, in place of one they asked
/// for and didn't run. Callers authorize.
pub async fn ask_for(organization: &Organization, person: &User, projects: &[Project]) -> laravel::Result<Study> {
    let folders = folders(projects)?;
    keep(organization, person, folders, None).await
}

/// Has the agent the rules name study `projects` in the sandbox, now. Callers authorize.
pub async fn start(organization: &Organization, person: &User, projects: &[Project]) -> laravel::Result<Study> {
    let mut studied = folders(projects)?;
    for (one, project) in studied.iter_mut().zip(projects) {
        let levels = rules::in_force(project).await?;
        one.rule_version_ids = levels.iter().map(|(_, version)| version.id).collect();
    }
    // It is a run of the most sensitive project, so nothing sees them all that may not see
    // that one: not a model route and not a worker.
    let class = |project: &Project| DataClass::parse(&project.data_class).unwrap_or(DataClass::Restricted);
    let most = projects.iter().map(class).max();
    let Some(project) = projects.iter().find(|project| Some(class(project)) == most) else {
        return Err(laravel::Error::msg("a study reads at least one project"));
    };
    let Some(named) = rules::combine(&rules::in_force(project).await?)?.study else {
        return Err(laravel::abort_with(
            422,
            format!("The rules name no agent that studies {}.", project.name),
        ));
    };
    refuse_second(organization.id, person).await?;
    // Its title is in lists the run itself isn't shown in, so a project that is only for some
    // people isn't named there.
    let title = if projects.iter().any(|project| project.limited) && projects.len() > 1 {
        format!("Study the structure of {} projects", projects.len())
    } else {
        let names: Vec<&str> = projects.iter().map(|project| project.name.as_str()).collect();
        format!("Study the structure of {}", names.join(", "))
    };
    let (run, on_workers) = runs::record_study(
        project,
        person,
        NewRun {
            ticket: title,
            mode: RunMode::Analyze,
            agent: named.agent,
            base_ref: None,
            ticket_source: None,
            improvement: None,
            by_itself: None,
            team: None,
            tests_first: false,
        },
        &studied,
    )
    .await?;
    let read: Vec<Value> = studied
        .iter()
        .map(|one| json!({ "project": one.id, "rule_versions": one.rule_version_ids }))
        .collect();
    let study = keep(organization, person, studied, Some(run.id)).await?;
    journal::record(&run, "study", json!({ "study": study.id, "reads": read })).await?;
    runs::launch_beside(run, on_workers).await?;
    Ok(study)
}

/// Refuses a study while an agent still does the one `person` asked for before.
async fn refuse_second(organization_id: u64, person: &User) -> laravel::Result<()> {
    match waiting(organization_id, person).await? {
        Some(study) if study.agent_run_id.is_some() => Err(laravel::abort_with(
            422,
            "An agent still does the study you asked for before. Wait until it is done.",
        )),
        _ => Ok(()),
    }
}

/// The folder each of `projects` is read in.
fn folders(projects: &[Project]) -> laravel::Result<Vec<StudiedProject>> {
    if projects.is_empty() || projects.len() > MAX_PROJECTS {
        return Err(laravel::abort_with(
            422,
            format!("Pick between 1 and {MAX_PROJECTS} projects."),
        ));
    }
    let mut taken = BTreeSet::new();
    Ok(projects
        .iter()
        .map(|project| {
            let plain = own_computer::plain_name(&project.name);
            // Names may differ only in what a folder can't show, also in their case.
            let folder = match taken.insert(plain.to_lowercase()) {
                true => plain,
                false => format!("{plain}-{}", project.id),
            };
            StudiedProject {
                id: project.id,
                folder,
                commit: None,
                rule_version_ids: Vec::new(),
            }
        })
        .collect())
}

/// Keeps what `person` asked for, in place of what they asked for before and didn't run.
async fn keep(
    organization: &Organization,
    person: &User,
    folders: Vec<StudiedProject>,
    run: Option<u64>,
) -> laravel::Result<Study> {
    refuse_second(organization.id, person).await?;
    if let Some(mut waiting) = waiting(organization.id, person).await? {
        update!(waiting {
            projects: Json(folders),
            agent_run_id: run,
        })
        .await?;
        return Ok(waiting);
    }
    create!(Study {
        organization_id: organization.id,
        requested_by_id: person.id,
        projects: Json(folders),
        agent_run_id: run,
    })
    .await
}

/// The study `run` does, if it does one.
pub async fn done_by(run: &AgentRun) -> laravel::Result<Option<Study>> {
    if run.mode != RunMode::Analyze {
        return Ok(None);
    }
    Study::first_where(Study::agent_run_id.eq(run.id)).await
}

/// The study `person` asked for and hasn't run yet.
pub async fn waiting(organization_id: u64, person: &User) -> laravel::Result<Option<Study>> {
    Study::first_where(
        Study::organization_id.eq(organization_id)
            & Study::requested_by_id.eq(person.id)
            & Study::finished_at.is_null(),
    )
    .await
}

/// Why `study` can't be done on this computer now, if it can't.
pub async fn refusal(study: &Study) -> laravel::Result<Option<String>> {
    if study.finished_at.is_some() {
        return Ok(Some(format!(
            "Study {} is done. Ask for a new one on the Structure page.",
            study.id
        )));
    }
    if let Some(run) = study.agent_run_id {
        return Ok(Some(format!(
            "Study {} is done in the sandbox, by run #{run}.",
            study.id
        )));
    }
    for studied in study.projects.iter() {
        let project = Project::find(studied.id).await?;
        let Some(project) = project.filter(|project| project.removed_at.is_none()) else {
            return Ok(Some(
                "One of its projects is gone. Ask for a new study on the Structure page.".into(),
            ));
        };
        // The rules may have changed since it was asked for.
        if !own_computer::may_read(&project).await? {
            return Ok(Some(format!(
                "The rules don't let Claude Code on your computer read {}.",
                project.name
            )));
        }
    }
    own_computer::stopped(study.requested_by_id).await
}

/// Has Claude Code on this computer do `study`. Returns how many changes it suggests, or
/// why there is no study.
pub async fn run_here(mut study: Study) -> laravel::Result<Result<usize, String>> {
    if let Some(why) = refusal(&study).await? {
        return Err(laravel::abort_with(409, why));
    }
    let root = own_computer::study_folder(&study)?;
    remove_tree(&root)?;
    let answered = read_projects(&mut study, &root).await;
    remove_tree(&root)?;
    conclude(study, answered?).await
}

/// Keeps what `run` found once it ended, if it did a study.
pub async fn run_ended(run: &AgentRun) -> laravel::Result<()> {
    let Some(study) = done_by(run).await? else {
        return Ok(());
    };
    if study.finished_at.is_some() {
        return Ok(());
    }
    let answered = match (&run.failure, run.status) {
        (None, RunStatus::Completed) => read_by(&study, run).await.map_err(|error| error.to_string()),
        (Some(why), _) => Err(why.trim_end_matches('.').to_string()),
        (None, _) => Err("its run stopped".into()),
    };
    conclude(study, answered).await.map(drop)
}

/// What a finished run answered, with the files it was given.
async fn read_by(study: &Study, run: &AgentRun) -> laravel::Result<(String, Files)> {
    let dirs = RunDirs::of(run.id);
    let sealed = runs::sealed(run)?;
    let seal = task::spawn_blocking(move || runs::load_seal(&dirs, &sealed)).await??;
    let inside = |path: &str| {
        study
            .projects
            .iter()
            .any(|one| path.starts_with(&format!("{}/", one.folder)))
    };
    let files = seal
        .manifest
        .iter()
        .map(|(path, _)| path.to_string())
        .filter(|path| inside(path))
        .collect();
    Ok((run.findings.clone().unwrap_or_default(), files))
}

/// Reads an answer and keeps what it suggests, or why there is no study.
async fn conclude(
    mut study: Study,
    answered: Result<(String, Files), String>,
) -> laravel::Result<Result<usize, String>> {
    let folders: Vec<&str> = study.projects.iter().map(|studied| studied.folder.as_str()).collect();
    let read = match &answered {
        Ok((answer, _)) => Structure::read(answer, &folders),
        Err(why) => Err(why.clone()),
    };
    let (read, seen) = match (read, answered) {
        (Ok(read), Ok(answered)) => (read, answered),
        (Err(why), _) | (_, Err(why)) => {
            update!(study {
                failure: Some(why.clone()),
                finished_at: Some(laravel::now()),
            })
            .await?;
            return Ok(Err(why));
        }
    };
    let (answer, files) = seen;
    keep_suggestions(&study, &read.suggestions, &files).await?;
    update!(study {
        answer: Some(answer),
        finished_at: Some(laravel::now()),
    })
    .await?;
    Ok(Ok(read.suggestions.len()))
}

/// The files of each studied project, by its folder's name and a slash.
type Files = BTreeSet<String>;

/// Lays the projects out in `root` and asks about them. Keeps which commits were read.
async fn read_projects(study: &mut Study, root: &Path) -> laravel::Result<Result<(String, Files), String>> {
    // Source code, so for this person's eyes only.
    fs::DirBuilder::new().recursive(true).mode(0o700).create(root)?;
    let source = root.join("source");
    fs::create_dir(&source)?;
    let (studied, files, _) = lay_out(&study.projects, root, &source).await?;
    let task = brief(&studied).await?;
    let at = root.join("task");
    task::spawn_blocking(move || fs::write(at, task)).await??;
    update!(study {
        projects: Json(studied)
    })
    .await?;
    Ok(guides::ask(root, &source, PATIENCE)
        .await?
        .map(|answer| (answer, files)))
}

/// Lays each project's source out in its own folder of `source`, at the commit its default
/// branch is at, by way of `root`. Returns them with those commits, every file, and every
/// link to another repository.
async fn lay_out(
    projects: &[StudiedProject],
    root: &Path,
    source: &Path,
) -> laravel::Result<(Vec<StudiedProject>, Files, Vec<String>)> {
    let mut studied = projects.to_vec();
    let (mut files, mut submodules) = (Files::new(), Vec::new());
    for one in &mut studied {
        let project = Project::find_or_fail(one.id).await?;
        let seal = runs::seal_source(
            &project,
            &project.default_branch,
            None,
            root.join("fetched"),
            source.join(&one.folder),
        )
        .await?;
        files.extend(seal.manifest.iter().map(|(path, _)| format!("{}/{path}", one.folder)));
        submodules.extend(seal.submodules.iter().map(|path| format!("{}/{path}", one.folder)));
        one.commit = Some(seal.base_commit);
    }
    submodules.sort();
    Ok((studied, files, submodules))
}

/// Seals the source of every project `study` reads as one tree, for `run` to do it. The
/// seal carries the commit of the run's own project; the study keeps every one's.
pub async fn seal(mut study: Study, run: &AgentRun, dirs: &RunDirs) -> laravel::Result<Seal> {
    let (root, sealed) = (dirs.root.clone(), dirs.sealed.clone());
    task::spawn_blocking(move || -> laravel::Result<()> {
        runs::fresh(&root)?;
        Ok(fs::create_dir(&sealed)?)
    })
    .await??;
    let (studied, _, submodules) = lay_out(&study.projects, &dirs.root, &dirs.sealed).await?;
    let base_commit = studied
        .iter()
        .find(|one| one.id == run.project_id)
        .and_then(|one| one.commit.clone())
        .ok_or_else(|| laravel::Error::msg("the study leaves out its run's own project"))?;
    update!(study {
        projects: Json(studied)
    })
    .await?;
    let (fetched, sealed) = (dirs.root.join("fetched"), dirs.sealed.clone());
    task::spawn_blocking(move || -> laravel::Result<Seal> {
        runs::remove(&fetched)?;
        Ok(Seal {
            base_commit,
            included: Vec::new(),
            manifest: Manifest::scan(&sealed)?,
            submodules,
            dir: sealed,
        })
    })
    .await?
}

/// What an agent that studies `studied` is asked.
pub async fn brief(studied: &[StudiedProject]) -> laravel::Result<String> {
    Ok(structure_task(&told(studied).await?, &earlier(studied).await?))
}

/// The projects with the links people drew between them.
async fn told(studied: &[StudiedProject]) -> laravel::Result<Vec<Studied>> {
    let ids: Vec<u64> = studied.iter().map(|one| one.id).collect();
    let links = ProjectUse::query()
        .filter(ProjectUse::project_id.is_in(ids))
        .order_by(ProjectUse::id.asc())
        .get()
        .await?;
    let folder = |id: u64| studied.iter().find(|one| one.id == id).map(|one| one.folder.clone());
    let mut told = Vec::new();
    for one in studied {
        let project = Project::find_or_fail(one.id).await?;
        told.push(Studied {
            name: one.folder.clone(),
            scope: rules::combine(&rules::in_force(&project).await?)?.scope,
            uses: links
                .iter()
                .filter(|link| link.project_id == one.id)
                .filter_map(|link| Some((folder(link.used_project_id)?, link.how.clone())))
                .collect(),
        });
    }
    Ok(told)
}

/// What became of the latest suggestions for these projects.
async fn earlier(studied: &[StudiedProject]) -> laravel::Result<Vec<Earlier>> {
    let ids: Vec<u64> = studied.iter().map(|one| one.id).collect();
    let suggestions = Suggestion::query()
        .filter(Suggestion::project_id.is_in(ids) & Suggestion::state.ne(SuggestionState::Replaced))
        .latest(Suggestion::id)
        .limit(REMEMBERED)
        .get()
        .await?;
    let mut earlier = Vec::new();
    for suggestion in suggestions {
        let Some(project) = studied.iter().find(|one| one.id == suggestion.project_id) else {
            continue;
        };
        let outcome = match suggestion.state {
            SuggestionState::TurnedDown => match &suggestion.reason {
                Some(reason) => format!("turned down: {reason}"),
                None => "turned down".into(),
            },
            SuggestionState::Started => match latest_run(&suggestion).await? {
                Some(run) if merged(&run) => "done and merged".into(),
                Some(run) if stopped(&run) => "started, but its change was not accepted".into(),
                _ => "being worked on".into(),
            },
            SuggestionState::Open | SuggestionState::Replaced => "still open".into(),
        };
        earlier.push(Earlier {
            project: project.folder.clone(),
            title: suggestion.title,
            outcome,
        });
    }
    Ok(earlier)
}

/// Keeps what a study suggests, in place of what was still open for the same projects.
async fn keep_suggestions(study: &Study, suggestions: &[Suggested], files: &Files) -> laravel::Result<()> {
    let ids: Vec<u64> = study.projects.iter().map(|one| one.id).collect();
    let open = Suggestion::query()
        .filter(Suggestion::project_id.is_in(ids) & Suggestion::state.eq(SuggestionState::Open))
        .get()
        .await?;
    for mut suggestion in open {
        update!(suggestion {
            state: SuggestionState::Replaced
        })
        .await?;
    }
    for suggestion in suggestions {
        let Some(project) = study.projects.iter().find(|one| one.folder == suggestion.project) else {
            continue;
        };
        // Agents do name files that aren't there. A person can't look at those.
        let places: Vec<SuggestedPlace> = suggestion
            .places
            .iter()
            .filter_map(|place| {
                let inside = place.path.strip_prefix(&format!("{}/", project.folder));
                let path = inside.unwrap_or(&place.path);
                let whole = format!("{}/{path}", project.folder);
                let folder = !files.contains(&whole);
                let there = !folder || files.iter().any(|file| file.starts_with(&format!("{whole}/")));
                there.then(|| SuggestedPlace {
                    path: path.to_string(),
                    line: place.line,
                    folder,
                })
            })
            .collect();
        create!(Suggestion {
            study_id: study.id,
            project_id: project.id,
            title: &suggestion.title,
            why: &suggestion.why,
            change: &suggestion.change,
            size: suggestion.size.as_str(),
            places: Json(places),
            state: SuggestionState::Open,
        })
        .await?;
    }
    Ok(())
}

/// The latest attempt of the run `suggestion` was started as.
async fn latest_run(suggestion: &Suggestion) -> laravel::Result<Option<AgentRun>> {
    let Some(id) = suggestion.agent_run_id else {
        return Ok(None);
    };
    let Some(run) = AgentRun::find(id).await? else {
        return Ok(None);
    };
    Ok(change_sets::attempts(&run).await?.pop())
}

fn merged(run: &AgentRun) -> bool {
    run.outcome
        .as_ref()
        .is_some_and(|outcome| outcome.0.state == OutcomeState::Merged)
}

/// Whether nothing more can come of `run`.
fn stopped(run: &AgentRun) -> bool {
    matches!(
        run.status,
        RunStatus::Rejected | RunStatus::Failed | RunStatus::Blocked | RunStatus::Declined | RunStatus::Stopped
    ) || run
        .outcome
        .as_ref()
        .is_some_and(|outcome| outcome.0.state == OutcomeState::Closed)
}

/// Whether a person may still start `suggestion` as a run: it is undecided, and the rules
/// in force let an agent change every file it would edit.
pub async fn startable(suggestion: &Suggestion) -> laravel::Result<bool> {
    let project = Project::find_or_fail(suggestion.project_id).await?;
    Ok(undecided(suggestion).await? && kept(suggestion, scope_of(&project).await?.as_ref()).is_empty())
}

/// What the rules in force let an agent change in `project`, if they can be read.
async fn scope_of(project: &Project) -> laravel::Result<Option<EffectiveScope>> {
    let levels = rules::in_force(project).await?;
    Ok(rules::combine(&levels).ok().map(|rules| rules.scope))
}

/// The places of `suggestion` that `scope` keeps from agents, so a person has to make the
/// change.
fn kept(suggestion: &Suggestion, scope: Option<&EffectiveScope>) -> Vec<String> {
    let Some(scope) = scope else { return Vec::new() };
    suggestion
        .places
        .iter()
        .filter(|place| kept_from_agents(scope, &place.path, place.folder))
        .map(|place| place.path.clone())
        .collect()
}

/// Whether `suggestion` is open, or what it was started as came to nothing.
async fn undecided(suggestion: &Suggestion) -> laravel::Result<bool> {
    Ok(match suggestion.state {
        SuggestionState::Open => true,
        SuggestionState::Started => latest_run(suggestion).await?.is_none_or(|run| stopped(&run)),
        SuggestionState::TurnedDown | SuggestionState::Replaced => false,
    })
}

/// The task that carries `suggestion` out, for a person to read, change and start.
pub async fn task(suggestion: &Suggestion) -> laravel::Result<String> {
    let project = Project::find_or_fail(suggestion.project_id).await?;
    let others = Project::query()
        .filter(Project::organization_id.eq(project.organization_id) & Project::id.ne(project.id))
        .get()
        .await?;
    // The first line names the request on the code host, which may be public.
    let title = suggestion.title.to_lowercase();
    let names_another = others.iter().any(|other| title.contains(&other.name.to_lowercase()));
    let mut task = match names_another {
        true => format!("Improve the structure\n\n{}\n\n", suggestion.title),
        false => format!("{}\n\n", suggestion.title),
    };
    task.push_str(&format!(
        "Why: {}\nWhat to change: {}\n",
        suggestion.why, suggestion.change
    ));
    if !suggestion.places.is_empty() {
        task.push_str("\nFiles it would change:\n");
        for place in suggestion.places.iter() {
            match place.line {
                Some(line) => task.push_str(&format!("- {}, line {line}\n", place.path)),
                None => task.push_str(&format!("- {}\n", place.path)),
            }
        }
    }
    task.push_str(
        "\nThis changes how the code is arranged, not what it does. First check that the reason still holds. Keep the change as small as it can be, and leave everything else as it is.",
    );
    Ok(task)
}

/// Notes that `person` started `suggestion` as `run`.
pub async fn started(mut suggestion: Suggestion, run: &AgentRun, person: &User) -> laravel::Result<()> {
    update!(suggestion {
        state: SuggestionState::Started,
        agent_run_id: Some(run.id),
        decided_by_id: Some(person.id),
        decided_at: Some(laravel::now()),
    })
    .await?;
    Ok(())
}

/// Turns `suggestion` down. The next study is told `reason`.
pub async fn turn_down(mut suggestion: Suggestion, reason: Option<String>, person: &User) -> laravel::Result<()> {
    if suggestion.state != SuggestionState::Open {
        return Err(laravel::abort_with(
            409,
            "Someone already decided about this suggestion.",
        ));
    }
    update!(suggestion {
        state: SuggestionState::TurnedDown,
        reason: reason,
        decided_by_id: Some(person.id),
        decided_at: Some(laravel::now()),
    })
    .await?;
    Ok(())
}

/// The latest study of `organization` that can be read, as its page draws it. One that read
/// a project beyond those in `seen` says something about it, so it isn't shown.
pub async fn latest(organization: &Organization, seen: &[u64]) -> laravel::Result<Option<Value>> {
    let study = Study::query()
        .filter(Study::organization_id.eq(organization.id) & Study::answer.is_not_null())
        .latest(Study::id)
        .first()
        .await?;
    let Some(study) = study.filter(|study| study.projects.iter().all(|one| seen.contains(&one.id))) else {
        return Ok(None);
    };
    let folders: Vec<&str> = study.projects.iter().map(|one| one.folder.as_str()).collect();
    let Ok(found) = Structure::read(study.answer.as_deref().unwrap_or_default(), &folders) else {
        return Ok(None);
    };
    let projects: Vec<Value> = found
        .projects
        .iter()
        .filter_map(|mapped| {
            let studied = study.projects.iter().find(|one| one.folder == mapped.project)?;
            let parts: Vec<Value> = mapped
                .parts
                .iter()
                .map(|part| json!({ "name": part.name, "does": part.does, "path": part.path, "uses": part.uses }))
                .collect();
            Some(json!({ "id": studied.id, "commit": studied.commit, "about": mapped.about, "parts": parts }))
        })
        .collect();
    let by = User::find(study.requested_by_id).await?.map(|user| user.name);
    Ok(Some(json!({
        "id": study.id,
        "summary": found.summary,
        "at": study.finished_at,
        "by": by,
        "projects": projects,
    })))
}

/// The suggestions of `organization` that are open or were decided, the open ones first in
/// the order the study gave them.
pub async fn suggestions(projects: &[Project]) -> laravel::Result<Vec<Value>> {
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let mut suggestions = Suggestion::query()
        .filter(Suggestion::project_id.is_in(ids) & Suggestion::state.ne(SuggestionState::Replaced))
        .latest(Suggestion::id)
        .limit(REMEMBERED)
        .get()
        .await?;
    suggestions.sort_by_key(|one| (one.state != SuggestionState::Open, one.id));
    let mut scopes = BTreeMap::new();
    for project in projects {
        scopes.insert(project.id, scope_of(project).await?);
    }
    let mut shown = Vec::new();
    for suggestion in suggestions {
        let run = latest_run(&suggestion).await?;
        let scope = scopes.get(&suggestion.project_id).and_then(Option::as_ref);
        let kept = kept(&suggestion, scope);
        let startable = kept.is_empty() && undecided(&suggestion).await?;
        let decided_by = match suggestion.decided_by_id {
            Some(id) => User::find(id).await?.map(|user| user.name),
            None => None,
        };
        shown.push(json!({
            "id": suggestion.id,
            "project_id": suggestion.project_id,
            "title": suggestion.title,
            "why": suggestion.why,
            "change": suggestion.change,
            "size": suggestion.size,
            "places": suggestion.places,
            "state": suggestion.state,
            "reason": suggestion.reason,
            "decided_by": decided_by,
            "startable": startable,
            "kept_from_agents": kept,
            "run": run.as_ref().map(|run| json!({ "id": run.id, "status": run.status, "merged": merged(run) })),
        }));
    }
    Ok(shown)
}
