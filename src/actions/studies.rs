//! Studies of how projects are built. A person asks for one, and their own Claude Code
//! reads the projects together, on their plan, with no way to change anything. It is told
//! how people linked them and what became of what it suggested before. The trust core reads
//! what it found (`structure::Structure`).
//!
//! A study decides nothing. A person starts a suggestion as an ordinary run, or turns it
//! down and says why.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::time::Duration;

use laravel::db::Json;
use laravel::model::{create, update};
use laravel::task;
use serde_json::{Value, json};
use tollgate_core::structure::{Earlier, MAX_PROJECTS, Structure, Studied, Suggestion as Suggested, structure_task};
use tollgate_core::tree::remove_tree;

use crate::actions::{change_sets, guides, own_computer, rules, runs};
use crate::integrations::OutcomeState;
use crate::models::{
    AgentRun, Organization, Project, ProjectUse, RunStatus, StudiedProject, Study, SuggestedPlace, Suggestion,
    SuggestionState, User,
};

/// The longest a study may take: several projects are more to read than one change.
const PATIENCE: Duration = Duration::from_secs(30 * 60);

/// The most earlier suggestions a study is told of.
const REMEMBERED: u64 = 60;

/// The projects of `organization` a study may read: those whose rules let a person's own
/// Claude Code work on them.
pub async fn readable(organization: &Organization) -> laravel::Result<Vec<Project>> {
    let projects = Project::query()
        .filter(Project::organization_id.eq(organization.id))
        .order_by(Project::name.asc())
        .get()
        .await?;
    let mut readable = Vec::new();
    for project in projects {
        if allowed(&project).await? {
            readable.push(project);
        }
    }
    Ok(readable)
}

async fn allowed(project: &Project) -> laravel::Result<bool> {
    let levels = rules::in_force(project).await?;
    Ok(rules::combine(&levels).is_ok_and(|rules| rules.own_computer))
}

/// Asks for a study of `projects`, in place of one `person` asked for and didn't run.
/// Callers authorize.
pub async fn ask_for(organization: &Organization, person: &User, projects: &[Project]) -> laravel::Result<Study> {
    if projects.is_empty() || projects.len() > MAX_PROJECTS {
        return Err(laravel::abort_with(
            422,
            format!("Pick between 1 and {MAX_PROJECTS} projects."),
        ));
    }
    let mut taken = BTreeSet::new();
    let folders: Vec<StudiedProject> = projects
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
            }
        })
        .collect();
    if let Some(mut waiting) = waiting(organization.id, person).await? {
        update!(waiting {
            projects: Json(folders)
        })
        .await?;
        return Ok(waiting);
    }
    create!(Study {
        organization_id: organization.id,
        requested_by_id: person.id,
        projects: Json(folders),
    })
    .await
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
    for studied in study.projects.iter() {
        let Some(project) = Project::find(studied.id).await? else {
            return Ok(Some(
                "One of its projects is gone. Ask for a new study on the Structure page.".into(),
            ));
        };
        // The rules may have changed since it was asked for.
        if !allowed(&project).await? {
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
    let answered = answered?;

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
    let mut studied = study.projects.0.clone();
    let mut files = Files::new();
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
        one.commit = Some(seal.base_commit);
    }
    let task = structure_task(&told(&studied).await?, &earlier(&studied).await?);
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

/// The projects with the links people drew between them.
async fn told(studied: &[StudiedProject]) -> laravel::Result<Vec<Studied>> {
    let ids: Vec<u64> = studied.iter().map(|one| one.id).collect();
    let links = ProjectUse::query()
        .filter(ProjectUse::project_id.is_in(ids))
        .order_by(ProjectUse::id.asc())
        .get()
        .await?;
    let folder = |id: u64| studied.iter().find(|one| one.id == id).map(|one| one.folder.clone());
    Ok(studied
        .iter()
        .map(|one| Studied {
            name: one.folder.clone(),
            uses: links
                .iter()
                .filter(|link| link.project_id == one.id)
                .filter_map(|link| Some((folder(link.used_project_id)?, link.how.clone())))
                .collect(),
        })
        .collect())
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
                files
                    .iter()
                    .any(|file| *file == whole || file.starts_with(&format!("{whole}/")))
                    .then(|| SuggestedPlace {
                        path: path.to_string(),
                        line: place.line,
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
        RunStatus::Rejected | RunStatus::Failed | RunStatus::Blocked | RunStatus::Declined
    ) || run
        .outcome
        .as_ref()
        .is_some_and(|outcome| outcome.0.state == OutcomeState::Closed)
}

/// Whether a person may still start `suggestion`: it is open, or what it was started as
/// came to nothing.
pub async fn startable(suggestion: &Suggestion) -> laravel::Result<bool> {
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
        task.push_str("\nWhere it shows:\n");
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

/// The latest study of `organization` that can be read, as its page draws it.
pub async fn latest(organization: &Organization) -> laravel::Result<Option<Value>> {
    let study = Study::query()
        .filter(Study::organization_id.eq(organization.id) & Study::answer.is_not_null())
        .latest(Study::id)
        .first()
        .await?;
    let Some(study) = study else {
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
    let mut shown = Vec::new();
    for suggestion in suggestions {
        let run = latest_run(&suggestion).await?;
        let startable = startable(&suggestion).await?;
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
            "run": run.as_ref().map(|run| json!({ "id": run.id, "status": run.status, "merged": merged(run) })),
        }));
    }
    Ok(shown)
}
