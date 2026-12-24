//! What runs learn about a project and pass on to the runs after them. The trust core reads
//! what an agent left and says when it counts; a person decides what is kept.

use std::collections::{BTreeMap, BTreeSet};

use laravel::auth::Authorizable;
use laravel::db::Builder;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;
use tollgate_core::lesson::{self as core, Left, MOST_OF_A_RUN, Proof, Where};
use tollgate_core::verify::Report;

use crate::actions::rules::Rules;
use crate::actions::{journal, rules, waiting};
use crate::integrations::OutcomeState;
use crate::models::{
    AgentRun, Lesson, LessonDoubt, LessonPolicy, LessonState, Project, ProjectPolicy, RunMode, RunStatus, ToldLesson,
    User,
};

/// The most lessons that are no longer passed on, and the most runs, a page looks back at.
const PUT_AWAY: u64 = 50;
const LOOKED_BACK: u64 = 100;

/// The most runs shown beside a lesson.
const SHOWN_RUNS: usize = 10;

/// What the next run on `project` is told, oldest first, so a new lesson doesn't renumber
/// the others.
pub async fn for_the_next_run(project_id: u64) -> laravel::Result<Vec<ToldLesson>> {
    Ok(in_state(project_id, LessonState::Kept)
        .await?
        .iter()
        // One kept before the trust core learned to refuse something in it isn't passed on.
        .filter(|lesson| of_text(&lesson.text, lesson.path.as_deref()).is_ok())
        .map(|lesson| ToldLesson {
            id: lesson.id,
            text: lesson.text.clone(),
            path: lesson.path.clone(),
        })
        .collect())
}

/// What the agents of `run` were told when it started. A part was told what its team was.
pub async fn told(run: &AgentRun) -> laravel::Result<Vec<ToldLesson>> {
    let whole = match run.team_run_id {
        Some(id) => AgentRun::find_or_fail(id).await?.lessons,
        None => run.lessons.clone(),
    };
    Ok(whole.map(|told| told.0).unwrap_or_default())
}

/// What `told` adds below a task.
pub fn brief(told: &[ToldLesson]) -> laravel::Result<String> {
    Ok(core::brief(&read(told)?))
}

/// What a run's journal says it was told: which lessons, and the hash of their text.
pub fn recorded(told: &[ToldLesson]) -> laravel::Result<serde_json::Value> {
    let ids: Vec<u64> = told.iter().map(|lesson| lesson.id).collect();
    Ok(json!({ "ids": ids, "hash": core::told(&read(told)?).to_hex() }))
}

fn read(told: &[ToldLesson]) -> laravel::Result<Vec<core::Lesson>> {
    told.iter()
        .map(|lesson| of_text(&lesson.text, lesson.path.as_deref()))
        .collect()
}

fn of_text(text: &str, path: Option<&str>) -> laravel::Result<core::Lesson> {
    core::Lesson::new(text, path).map_err(|why| laravel::abort_with(422, sentence(&why)))
}

/// Whether the agent of `run` is asked what it learned: it makes a change that is checked,
/// and its rules let lessons be passed on.
fn asked(run: &AgentRun, rules: &Rules) -> bool {
    rules.lessons && run.mode.core().verifies() && !run.team
}

/// What the agent of `run` is asked at the end of its task. Empty if it isn't.
pub async fn ask(run: &AgentRun, rules: &Rules, place: Where) -> laravel::Result<String> {
    if !asked(run, rules) {
        return Ok(String::new());
    }
    Ok(core::ask(place, told(run).await?.len()))
}

/// Keeps what an agent left at the end of `answer` as proposals, which count for nothing
/// until its change is delivered. Returns the rest of the answer.
pub async fn take(run: &AgentRun, rules: &Rules, answer: &str) -> laravel::Result<String> {
    if !asked(run, rules) {
        return Ok(answer.to_string());
    }
    let told = told(run).await?;
    let left = match Left::read(answer, told.len()) {
        Ok(left) if left.is_nothing() => return Ok(left.rest),
        Ok(left) => left,
        Err(why) => {
            journal::record(run, "lessons.unread", json!({ "reason": why })).await?;
            return Ok(answer.to_string());
        }
    };
    let whole = run.team_run_id.unwrap_or(run.id);
    let part = run.team_run_id.map(|_| run.id);
    // The step may run twice, and the last answer is the one that holds.
    let mine = match part {
        Some(part) => Lesson::part_run_id.eq(part),
        None => Lesson::agent_run_id.eq(whole) & Lesson::part_run_id.is_null(),
    };
    Lesson::query().filter(mine).delete().await?;
    let mine = match part {
        Some(part) => LessonDoubt::part_run_id.eq(part),
        None => LessonDoubt::agent_run_id.eq(whole) & LessonDoubt::part_run_id.is_null(),
    };
    LessonDoubt::query().filter(mine).delete().await?;

    let known: Vec<core::Lesson> = Lesson::query()
        .filter(Lesson::project_id.eq(run.project_id))
        .filter(Lesson::state.ne(LessonState::Proposed) | Lesson::agent_run_id.eq(whole))
        .get()
        .await?
        .iter()
        .filter_map(|lesson| core::Lesson::new(&lesson.text, None).ok())
        .collect();
    let mut room = MOST_OF_A_RUN.saturating_sub(
        usize::try_from(Lesson::query().filter(Lesson::agent_run_id.eq(whole)).count().await?).unwrap_or(usize::MAX),
    );
    let mut hashes = Vec::new();
    for lesson in &left.lessons {
        if room == 0 || known.iter().any(|other| other.same_as(lesson)) {
            continue;
        }
        create!(Lesson {
            project_id: run.project_id,
            agent_run_id: Some(whole),
            part_run_id: part,
            text: lesson.text(),
            path: lesson.path().map(String::from),
            state: LessonState::Proposed,
        })
        .await?;
        room -= 1;
        hashes.push(lesson.hash().to_hex());
    }
    let mut doubted = Vec::new();
    for doubt in &left.doubts {
        // The core read each number against what this run was told.
        let Some(lesson) = told.get(doubt.number - 1) else {
            continue;
        };
        if Lesson::find(lesson.id).await?.is_none() {
            continue;
        }
        create!(LessonDoubt {
            lesson_id: lesson.id,
            agent_run_id: whole,
            part_run_id: part,
            why: &doubt.why,
        })
        .await?;
        doubted.push(lesson.id);
    }
    if hashes.is_empty() && doubted.is_empty() && left.refused.is_empty() {
        return Ok(left.rest);
    }
    journal::record(
        run,
        "lessons.left",
        json!({ "lessons": hashes, "outdated": doubted, "refused": left.refused }),
    )
    .await?;
    Ok(left.rest)
}

/// How the change of `run` did, for what its agents learned on it.
pub fn proof(run: &AgentRun) -> laravel::Result<Proof> {
    let checks_passed = match &run.report {
        Some(report) => Report::try_from(&report.0)?.passed(),
        None => false,
    };
    let closed = run
        .outcome
        .as_ref()
        .is_some_and(|outcome| outcome.state == OutcomeState::Closed);
    let reverted = run.audit.as_ref().is_some_and(|audit| audit.fate == "reverted");
    Ok(Proof {
        checks_passed,
        delivered: run.status == RunStatus::Delivered,
        undone: closed || reverted,
    })
}

/// Whether what the agents of `run` learned counts, or why it doesn't.
pub fn counts(run: &AgentRun) -> laravel::Result<Result<(), core::Unproven>> {
    Ok(core::proven(&proof(run)?))
}

/// The lessons in `projects` whose change was delivered and that nobody decided about yet.
pub fn open(projects: Vec<u64>) -> Builder<Lesson> {
    let delivered = AgentRun::query()
        .filter(AgentRun::project_id.is_in(projects.clone()) & AgentRun::status.eq(RunStatus::Delivered))
        .select_column(AgentRun::id);
    Lesson::query()
        .filter(Lesson::project_id.is_in(projects) & Lesson::state.eq(LessonState::Proposed))
        .filter(Lesson::agent_run_id.is_in(delivered))
        .latest(Lesson::id)
}

/// The runs `lessons` came from, by ID.
pub async fn sources(lessons: &[Lesson]) -> laravel::Result<BTreeMap<u64, AgentRun>> {
    let ids: BTreeSet<u64> = lessons.iter().filter_map(|lesson| lesson.agent_run_id).collect();
    Ok(AgentRun::query()
        .filter(AgentRun::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|run| (run.id, run))
        .collect())
}

/// What later runs said no longer holds, by lesson. As with a lesson, only a run whose change
/// was delivered counts.
pub async fn doubts(lessons: &[Lesson]) -> laravel::Result<BTreeMap<u64, Vec<LessonDoubt>>> {
    let doubts = LessonDoubt::query()
        .filter(LessonDoubt::lesson_id.is_in(lessons.iter().map(|lesson| lesson.id).collect::<Vec<_>>()))
        .order_by(LessonDoubt::id.asc())
        .get()
        .await?;
    let runs = AgentRun::query()
        .filter(AgentRun::id.is_in(doubts.iter().map(|doubt| doubt.agent_run_id).collect::<Vec<_>>()))
        .get()
        .await?;
    let mut counted = BTreeSet::new();
    for run in &runs {
        if counts(run)?.is_ok() {
            counted.insert(run.id);
        }
    }
    let mut of: BTreeMap<u64, Vec<LessonDoubt>> = BTreeMap::new();
    for doubt in doubts {
        if counted.contains(&doubt.agent_run_id) {
            of.entry(doubt.lesson_id).or_default().push(doubt);
        }
    }
    Ok(of)
}

/// A lesson for its page.
#[derive(Debug, Serialize)]
pub struct Shown {
    pub id: u64,
    pub project_id: u64,
    pub project: String,
    pub text: String,
    pub path: Option<String>,
    pub state: LessonState,
    pub edited: bool,
    /// The run it came from.
    pub from: Option<Source>,
    pub written_by: Option<String>,
    pub decided_by: Option<String>,
    pub decided_at: Option<Timestamp>,
    pub created_at: Timestamp,
    /// Whether the change it came from was closed or reverted since.
    pub undone: bool,
    /// What later runs said no longer holds.
    pub doubts: Vec<Doubted>,
    /// The latest runs that were told it, newest first.
    pub told: Vec<ToldRun>,
    /// Whether whoever reads the page may keep it or put it away.
    pub may_decide: bool,
}

#[derive(Debug, Serialize)]
pub struct Source {
    pub run: u64,
    pub title: String,
}

#[derive(Debug, Serialize)]
pub struct Doubted {
    pub run: u64,
    pub why: String,
    pub at: Timestamp,
}

#[derive(Debug, Serialize)]
pub struct ToldRun {
    pub run: u64,
    pub status: RunStatus,
}

/// How lessons stand in one project.
#[derive(Debug, Serialize)]
pub struct Standing {
    pub id: u64,
    pub name: String,
    /// Whether its rules let agents leave lessons. `None` if they can't be read.
    pub on: Option<bool>,
    /// Whether whoever reads the page may write one.
    pub may_write: bool,
    /// What the next agent reads below its task, word for word.
    pub brief: String,
    /// The first attempts that were told lessons, and those that weren't.
    pub with: FirstTime,
    pub without: FirstTime,
}

/// How many first attempts passed their checks, of those that got that far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct FirstTime {
    pub passed: usize,
    pub of: usize,
}

/// A run whose lessons wait for its change to be decided about.
#[derive(Debug, Serialize)]
pub struct OnTheWay {
    pub run: u64,
    pub title: String,
    pub project_id: u64,
    pub lessons: usize,
}

/// The lessons of `projects` for `user`: those to decide about first, then the kept ones, then
/// some of those put away.
pub async fn shown(user: &User, projects: &[Project]) -> laravel::Result<Vec<Shown>> {
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let mut lessons = countable(open(ids.clone()).get().await?).await?;
    // As their runs left them, the oldest first.
    lessons.sort_by_key(|lesson| lesson.id);
    lessons.extend(
        Lesson::query()
            .filter(Lesson::project_id.is_in(ids.clone()) & Lesson::state.eq(LessonState::Kept))
            .order_by(Lesson::id.asc())
            .get()
            .await?,
    );
    lessons.extend(
        Lesson::query()
            .filter(
                Lesson::project_id.is_in(ids.clone())
                    & Lesson::state.is_in([LessonState::Dismissed, LessonState::Retired]),
            )
            .latest(Lesson::decided_at)
            .limit(PUT_AWAY)
            .get()
            .await?,
    );
    let told = AgentRun::whole()
        .filter(AgentRun::project_id.is_in(ids) & AgentRun::lessons.is_not_null())
        .latest(AgentRun::id)
        .limit(LOOKED_BACK)
        .get()
        .await?;
    dressed(user, projects, lessons, &told).await
}

/// `lessons` with what a page says about each.
async fn dressed(
    user: &User,
    projects: &[Project],
    lessons: Vec<Lesson>,
    told: &[AgentRun],
) -> laravel::Result<Vec<Shown>> {
    let runs = sources(&lessons).await?;
    let mut doubts = doubts(&lessons).await?;
    let people: BTreeSet<u64> = lessons
        .iter()
        .flat_map(|lesson| [lesson.written_by_id, lesson.decided_by_id])
        .flatten()
        .collect();
    let people: BTreeMap<u64, String> = User::query()
        .filter(User::id.is_in(people))
        .get()
        .await?
        .into_iter()
        .map(|user| (user.id, user.name))
        .collect();
    let named = |id: Option<u64>| id.and_then(|id| people.get(&id).cloned());
    let mut may_decide: BTreeMap<u64, bool> = BTreeMap::new();
    let mut shown = Vec::new();
    for lesson in lessons {
        let may_decide = match may_decide.get(&lesson.project_id) {
            Some(may) => *may,
            None => {
                let may = user.can(LessonPolicy::decide, &lesson).await?;
                may_decide.insert(lesson.project_id, may);
                may
            }
        };
        let run = lesson.agent_run_id.and_then(|id| runs.get(&id));
        let undone = match run {
            Some(run) => proof(run)?.undone,
            None => false,
        };
        shown.push(Shown {
            project: projects
                .iter()
                .find(|project| project.id == lesson.project_id)
                .map(|project| project.name.clone())
                .unwrap_or_default(),
            from: run.map(|run| Source {
                run: run.id,
                title: waiting::title(run),
            }),
            written_by: named(lesson.written_by_id),
            decided_by: named(lesson.decided_by_id),
            undone,
            doubts: doubts
                .remove(&lesson.id)
                .unwrap_or_default()
                .into_iter()
                .map(|doubt| Doubted {
                    run: doubt.agent_run_id,
                    why: doubt.why,
                    at: doubt.created_at,
                })
                .collect(),
            told: told
                .iter()
                .filter(|run| {
                    run.lessons
                        .iter()
                        .any(|told| told.iter().any(|one| one.id == lesson.id))
                })
                .take(SHOWN_RUNS)
                .map(|run| ToldRun {
                    run: run.id,
                    status: run.status,
                })
                .collect(),
            may_decide,
            id: lesson.id,
            project_id: lesson.project_id,
            text: lesson.text,
            path: lesson.path,
            state: lesson.state,
            edited: lesson.edited,
            decided_at: lesson.decided_at,
            created_at: lesson.created_at,
        });
    }
    Ok(shown)
}

/// Those of `lessons` that count, going by the runs they came from.
pub async fn countable(mut lessons: Vec<Lesson>) -> laravel::Result<Vec<Lesson>> {
    let runs = sources(&lessons).await?;
    let mut counted = BTreeSet::new();
    for run in runs.values() {
        if counts(run)?.is_ok() {
            counted.insert(run.id);
        }
    }
    lessons.retain(|lesson| lesson.agent_run_id.is_some_and(|run| counted.contains(&run)));
    Ok(lessons)
}

/// How lessons stand in each of `projects`.
pub async fn standings(user: &User, projects: &[Project]) -> laravel::Result<Vec<Standing>> {
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let first = AgentRun::whole()
        .filter(AgentRun::project_id.is_in(ids) & AgentRun::mode.eq(RunMode::Build))
        .filter(AgentRun::attempt.eq(1) & AgentRun::report.is_not_null())
        .latest(AgentRun::id)
        .limit(2 * LOOKED_BACK)
        .get()
        .await?;
    let mut standings = Vec::new();
    for project in projects {
        let (mut with, mut without) = (FirstTime::default(), FirstTime::default());
        for run in first.iter().filter(|run| run.project_id == project.id) {
            let side = if run.lessons.is_some() { &mut with } else { &mut without };
            side.of += 1;
            side.passed += usize::from(proof(run)?.checks_passed);
        }
        standings.push(Standing {
            id: project.id,
            name: project.name.clone(),
            on: on(project).await?,
            may_write: user.can(ProjectPolicy::write_lessons, project).await?,
            brief: brief(&for_the_next_run(project.id).await?)?.trim().to_string(),
            with,
            without,
        });
    }
    Ok(standings)
}

/// Whether the rules of `project` pass lessons on, if they can be read.
pub async fn on(project: &Project) -> laravel::Result<Option<bool>> {
    Ok(rules::combine(&rules::in_force(project).await?)
        .ok()
        .map(|rules| rules.lessons))
}

/// The runs in `projects` that left lessons and whose change waits for approval.
pub async fn on_the_way(projects: &[Project]) -> laravel::Result<Vec<OnTheWay>> {
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let runs = AgentRun::whole()
        .filter(AgentRun::project_id.is_in(ids))
        .filter(AgentRun::status.is_in([RunStatus::AwaitingApproval, RunStatus::Approved]))
        .latest(AgentRun::id)
        .limit(LOOKED_BACK)
        .get()
        .await?;
    let left = Lesson::query()
        .filter(Lesson::agent_run_id.is_in(runs.iter().map(|run| run.id).collect::<Vec<_>>()))
        .filter(Lesson::state.eq(LessonState::Proposed))
        .pluck(Lesson::agent_run_id)
        .await?;
    Ok(runs
        .iter()
        .map(|run| OnTheWay {
            run: run.id,
            title: waiting::title(run),
            project_id: run.project_id,
            lessons: left.iter().filter(|id| **id == Some(run.id)).count(),
        })
        .filter(|run| run.lessons > 0)
        .collect())
}

/// What a run's page says about lessons: what its agents were told, what they left, and why
/// that doesn't count yet, if it doesn't.
pub async fn of_run(run: &AgentRun, project: &Project, user: &User) -> laravel::Result<serde_json::Value> {
    let left = Lesson::query()
        .filter(Lesson::agent_run_id.eq(run.id) | Lesson::part_run_id.eq(run.id))
        .order_by(Lesson::id.asc())
        .get()
        .await?;
    let whole = match run.team_run_id {
        Some(id) => AgentRun::find_or_fail(id).await?,
        None => run.clone(),
    };
    Ok(json!({
        "told": told(run).await?,
        "left": dressed(user, std::slice::from_ref(project), left, &[]).await?,
        "refusal": counts(&whole)?.err().map(|why| why.to_string()),
    }))
}

async fn in_state(project_id: u64, state: LessonState) -> laravel::Result<Vec<Lesson>> {
    Lesson::query()
        .filter(Lesson::project_id.eq(project_id) & Lesson::state.eq(state))
        .order_by(Lesson::id.asc())
        .get()
        .await
}

/// Keeps `lesson` with these words, so the next run is told it. Someone who keeps one that was
/// already kept says it still holds. Fails with 422 if the words can't be passed on.
pub async fn keep(lesson: &Lesson, by: &User, text: &str, path: Option<&str>) -> laravel::Result<()> {
    let words = of_text(text, path)?;
    if lesson.state != LessonState::Kept && lesson.written_by_id.is_none() {
        let run = match lesson.agent_run_id {
            Some(id) => AgentRun::find(id).await?,
            None => None,
        };
        let counted = match &run {
            Some(run) => counts(run)?,
            None => Err(core::Unproven::NotDelivered),
        };
        counted.map_err(|why| laravel::abort_with(409, why.to_string()))?;
    }
    let others = in_state(lesson.project_id, LessonState::Kept).await?;
    may_add(&others, Some(lesson), &words)?;

    let edited = lesson.edited || (lesson.written_by_id.is_none() && !is(lesson, &words));
    decide(lesson, by, LessonState::Kept, Some(&words), edited).await?;
    LessonDoubt::query()
        .filter(LessonDoubt::lesson_id.eq(lesson.id))
        .delete()
        .await?;
    Ok(())
}

/// Stops passing `lesson` on, or never starts.
pub async fn turn_down(lesson: &Lesson, by: &User) -> laravel::Result<LessonState> {
    let next = match lesson.state {
        LessonState::Proposed => LessonState::Dismissed,
        LessonState::Kept => LessonState::Retired,
        LessonState::Dismissed | LessonState::Retired => return Err(already_decided()),
    };
    let words = of_text(&lesson.text, lesson.path.as_deref()).ok();
    decide(lesson, by, next, words.as_ref(), lesson.edited).await?;
    Ok(next)
}

/// Keeps a lesson a person wrote themselves.
pub async fn write(project: &Project, by: &User, text: &str, path: Option<&str>) -> laravel::Result<Lesson> {
    let words = of_text(text, path)?;
    may_add(&in_state(project.id, LessonState::Kept).await?, None, &words)?;
    let lesson = create!(Lesson {
        project_id: project.id,
        text: words.text(),
        path: words.path().map(String::from),
        state: LessonState::Kept,
        written_by_id: Some(by.id),
        decided_by_id: Some(by.id),
        decided_at: Some(laravel::now().timestamp()),
    })
    .await?;
    tell(&lesson, by, "lesson.written", Some(&words)).await?;
    settle_twins(&lesson, by, &words).await?;
    Ok(lesson)
}

/// Whether the project that keeps `kept` may keep `words` as `lesson`, or as a new one.
fn may_add(kept: &[Lesson], lesson: Option<&Lesson>, words: &core::Lesson) -> laravel::Result<()> {
    let others: Vec<&Lesson> = kept
        .iter()
        .filter(|other| lesson.is_none_or(|lesson| lesson.id != other.id))
        .collect();
    if others.iter().any(|other| says_the_same(other, words)) {
        return Err(laravel::abort_with(422, "This project keeps that one already."));
    }
    core::room(others.len()).map_err(|full| laravel::abort_with(422, full.to_string()))
}

async fn decide(
    lesson: &Lesson,
    by: &User,
    state: LessonState,
    words: Option<&core::Lesson>,
    edited: bool,
) -> laravel::Result<()> {
    let (text, path) = match words {
        Some(words) => (words.text(), words.path()),
        None => (lesson.text.as_str(), lesson.path.as_deref()),
    };
    // Someone else may have decided since the page was opened.
    let decided = update!(Lesson::query().filter(Lesson::id.eq(lesson.id) & Lesson::state.eq(lesson.state)) {
        text: text,
        path: path.map(String::from),
        state: state,
        edited: edited,
        decided_by_id: Some(by.id),
        decided_at: Some(laravel::now().timestamp()),
    })
    .await?;
    if decided != 1 {
        return Err(already_decided());
    }
    let kind = match state {
        LessonState::Kept => "lesson.kept",
        LessonState::Dismissed => "lesson.dismissed",
        LessonState::Retired => "lesson.retired",
        LessonState::Proposed => return Ok(()),
    };
    tell(lesson, by, kind, words).await?;
    match words {
        Some(words) => settle_twins(lesson, by, words).await,
        None => Ok(()),
    }
}

/// Several runs may have left the same lesson. Whoever decides about one decides about all.
async fn settle_twins(lesson: &Lesson, by: &User, words: &core::Lesson) -> laravel::Result<()> {
    let twins: Vec<u64> = in_state(lesson.project_id, LessonState::Proposed)
        .await?
        .iter()
        .filter(|other| other.id != lesson.id && says_the_same(other, words))
        .map(|other| other.id)
        .collect();
    if twins.is_empty() {
        return Ok(());
    }
    update!(Lesson::query().filter(Lesson::id.is_in(twins)) {
        state: LessonState::Dismissed,
        decided_by_id: Some(by.id),
        decided_at: Some(laravel::now().timestamp()),
    })
    .await
    .map(drop)
}

/// Records in the organization's journal who decided what agents are told. It holds the
/// lesson's hash, not its words, which may say something about the code.
async fn tell(lesson: &Lesson, by: &User, kind: &str, words: Option<&core::Lesson>) -> laravel::Result<()> {
    let project = Project::find_or_fail(lesson.project_id).await?;
    journal::record_organization(
        project.organization_id,
        kind,
        json!({
            "project": { "id": project.id, "name": project.name },
            "lesson": lesson.id,
            "run": lesson.agent_run_id,
            "hash": words.map(|words| words.hash().to_hex()),
            "by": { "id": by.id, "name": by.name },
        }),
    )
    .await
    .map(drop)
}

fn is(lesson: &Lesson, words: &core::Lesson) -> bool {
    lesson.text == words.text() && lesson.path.as_deref() == words.path()
}

fn says_the_same(lesson: &Lesson, words: &core::Lesson) -> bool {
    core::Lesson::new(&lesson.text, None).is_ok_and(|other| other.same_as(words))
}

fn already_decided() -> laravel::Error {
    laravel::abort_with(409, "Someone already decided about this lesson.")
}

/// A reason of the trust core as a sentence of its own.
pub(crate) fn sentence(why: &str) -> String {
    let mut chars = why.chars();
    match chars.next() {
        Some(first) => format!("{}{}.", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}
