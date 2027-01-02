use laravel::http::UploadedFile;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;
use serde_json::{Value, json};
use tollgate_core::structure::MAX_PROJECTS;
use tollgate_core::{ticket, wish as plan};

use crate::actions::project_choice::Choice;
use crate::actions::wishes::{self, Far, Going, MOST_BYTES, MOST_FILES, NewFile, NewWish, Stands};
use crate::actions::{claude_sessions, own_computer, progress, rules, runs, studies, trackers};
use crate::integrations::{Connection, TicketSource, tickets};
use crate::models::{
    Membership, Organization, OrganizationPolicy, Project, Provider, ReadingPlace, User, Wish, WishFile, WishPolicy,
};

/// The ticket whose words start a wish, and the project its account belongs to.
#[laravel::query]
#[derive(Clone, Serialize)]
pub struct FromTicket {
    pub(super) project_id: Option<u64>,
    pub(super) provider: Option<Provider>,
    #[validate(max_length(255))]
    pub(super) reference: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct MakeWish {
    #[validate(required)]
    organization_id: u64,
    #[validate(required, max_length(20000))]
    words: String,
    /// The projects it may touch.
    #[serde(default)]
    projects: Vec<u64>,
    #[validate(required)]
    place: ReadingPlace,
    #[serde(default)]
    files: Vec<UploadedFile>,
    /// The ticket the words come from.
    ticket_project_id: Option<u64>,
    ticket_provider: Option<Provider>,
    #[validate(max_length(255))]
    ticket_reference: Option<String>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(from): Query<FromTicket>,
    request: Request,
) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let seen = Project::ids_seen_by(&user).await?;
    let mine: Vec<u64> = Membership::of(&user)
        .await?
        .iter()
        .map(|one| one.organization_id)
        .collect();
    let mut all = Wish::query()
        .filter(Wish::organization_id.is_in(mine))
        .latest(Wish::id)
        .limit(100)
        .get()
        .await?;
    all.retain(|wish| {
        let chosen = choice.id();
        wish.projects.iter().all(|one| seen.contains(&one.id))
            && chosen.is_none_or(|id| wish.projects.iter().any(|one| one.id == id))
    });
    let mut listed = Vec::new();
    for wish in &all {
        listed.push(in_short(wish).await?);
    }

    let projects = Project::startable_by(&user).await?;
    let mut organizations = Vec::new();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        if !user.can(OrganizationPolicy::study, &organization).await? {
            continue;
        }
        let among = |of: Vec<Project>| -> Vec<u64> {
            let ids = of.iter().map(|project| project.id);
            ids.filter(|id| projects.iter().any(|project| project.id == *id))
                .collect()
        };
        organizations.push(json!({
            "id": organization.id,
            "name": organization.name,
            "readable": among(studies::readable(&organization).await?),
            "sandboxed": among(studies::sandboxed(&organization).await?),
        }));
    }
    let (named, among) = (from.clone(), projects.clone());
    Ok(inertia::render(
        "Wishes/Index",
        props! {
            wishes => listed,
            organizations,
            trackers => trackers::of(&user, &projects, &request.origin()).await?,
            projects,
            from,
            // The page looks at its list every few seconds, and the tracker isn't asked each time.
            loaded => inertia::lazy(async move || loaded(&named, &among).await),
            claudeWaits => claude_sessions::why_not(true, &user).await?,
            mostProjects => MAX_PROJECTS,
            mostFiles => MOST_FILES,
            mostBytes => MOST_BYTES,
        },
    ))
}

/// The ticket the address names, for the page.
async fn loaded(from: &FromTicket, projects: &[Project]) -> laravel::Result<Option<Value>> {
    Ok(read_ticket(from, projects).await?.map(|read| match read {
        Ok((ticket, words)) => json!({ "ticket": ticket, "words": words, "error": null }),
        Err(why) => json!({ "ticket": null, "words": null, "error": why }),
    }))
}

/// What the ticket says, for a wish to start with, or why it can't be read.
pub(super) async fn read_ticket(
    from: &FromTicket,
    projects: &[Project],
) -> laravel::Result<Option<Result<(TicketSource, String), String>>> {
    let (Some(project), Some(provider), Some(reference)) = (from.project_id, from.provider, &from.reference) else {
        return Ok(None);
    };
    let Some(project) = projects.iter().find(|one| one.id == project) else {
        return Ok(None);
    };
    let fetched = match Connection::for_ticket(project, provider, reference).await {
        Ok(connection) => tickets::fetch(&connection, reference).await,
        Err(error) => Err(error),
    };
    Ok(Some(match fetched {
        Ok(imported) => Ok((imported.source(), imported.agent_text())),
        Err(error) => Err(error.to_string()),
    }))
}

/// The projects of an organization that `user` may start runs on. What belongs to one organization
/// comes into no other's wishes.
pub(super) async fn startable_in(organization_id: u64, user: &User) -> laravel::Result<Vec<Project>> {
    let mut projects = Project::startable_by(user).await?;
    projects.retain(|project| project.organization_id == organization_id);
    Ok(projects)
}

/// A wish on a list: what it is, and where it stands.
async fn in_short(wish: &Wish) -> laravel::Result<Value> {
    let reads = matches!(wishes::stands(wish).await?, Stands::Reads(..));
    let plan = wishes::plan_of(wish)?;
    let going = wishes::how_far(wish).await?;
    Ok(json!({
        "id": wish.id,
        "title": wishes::title(wish),
        "state": state(wish, reads),
        "questions": plan.as_ref().map_or(0, |plan| plan.questions.len()),
        "tasks": match &plan {
            Some(plan) if wish.started_at.is_none() => plan.tasks.len(),
            _ => going.len(),
        },
        "going": going,
        "projects": wish.projects.iter().map(|one| one.id).collect::<Vec<_>>(),
        "at": wish.started_at.or(wish.ended_at).unwrap_or(wish.asked_at),
    }))
}

fn state(wish: &Wish, reads: bool) -> &'static str {
    match wish {
        _ if wish.finished_at.is_some() => "done",
        _ if wish.started_at.is_some() => "going",
        _ if reads => "reading",
        _ if wish.answer.is_some() => "plan",
        _ => "problem",
    }
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<MakeWish>,
) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(form.organization_id).await?;
    user.authorize(OrganizationPolicy::study, &organization).await?;
    let words = ticket::inspect(&form.words).visible.trim().to_string();
    if words.is_empty() {
        invalid!(words => "Say what you wish for.");
    }

    let startable = startable_in(organization.id, &user).await?;
    let mut projects = match form.place {
        ReadingPlace::OwnComputer => studies::readable(&organization).await?,
        ReadingPlace::Sandbox => studies::sandboxed(&organization).await?,
    };
    projects.retain(|project| form.projects.contains(&project.id) && startable.iter().any(|one| one.id == project.id));
    if projects.is_empty() || projects.len() != form.projects.len() || projects.len() > MAX_PROJECTS {
        invalid!(projects => match form.place {
            _ if form.projects.is_empty() || projects.len() > MAX_PROJECTS => format!("Pick between 1 and {MAX_PROJECTS} projects."),
            ReadingPlace::OwnComputer => "Pick only projects whose rules let Claude Code on your computer read them.".into(),
            ReadingPlace::Sandbox => "Pick only projects whose rules name an agent that studies them.".into(),
        });
    }

    let files = readable(&form.files, &[]).await?;
    let from = FromTicket {
        project_id: form.ticket_project_id,
        provider: form.ticket_provider,
        reference: form.ticket_reference,
    };
    let ticket_source = match read_ticket(&from, &startable).await? {
        Some(Ok((source, _))) => Some(source),
        _ => None,
    };
    if let Some(why) = wishes::why_not(form.place, &user).await? {
        invalid!(place => why);
    }
    let new = NewWish {
        words,
        ticket_source,
        files,
        projects,
        place: form.place,
    };
    // A page that is closed meanwhile takes nothing along.
    let made = runs::carry_out(async move {
        let mut wish = wishes::make(&organization, &user, new).await?;
        match wishes::read(&mut wish, &user, None, Vec::new()).await {
            Ok(()) => Ok(Ok(wish.id)),
            Err(error) if error.status().is_client_error() => {
                wishes::remove(wishes::find(wish.id).await?).await?;
                Ok(Err(error.to_string()))
            }
            Err(error) => Err(error),
        }
    });
    match made.await? {
        Ok(id) => Ok(Redirect::to(format!("/wishes/{id}"))),
        Err(why) => invalid!(place => why),
    }
}

/// The name and content of each of `files`, if an agent can read them and they aren't too many or
/// too large beside those `there` are.
pub(super) async fn readable(files: &[UploadedFile], there: &[WishFile]) -> laravel::Result<Vec<NewFile>> {
    let bytes = files
        .iter()
        .map(UploadedFile::size)
        .chain(there.iter().map(|file| file.bytes));
    if files.len() + there.len() > MOST_FILES || bytes.sum::<u64>() > MOST_BYTES {
        invalid!(files => format!("Attach at most {MOST_FILES} files, and {} MB in all.", MOST_BYTES / 1024 / 1024));
    }
    let mut read = Vec::new();
    for file in files {
        let (name, content) = (file.client_name().to_string(), file.bytes().await?.to_vec());
        if !plan::can_be_read(&content) {
            invalid!(files => format!(
                "{} can’t be read. Attach text, pictures (PNG, JPEG, GIF or WebP) and PDFs. Save a Word or Excel file as a PDF first.",
                plan::file_name(&name, &[])
            ));
        }
        read.push(NewFile {
            name,
            content,
            ticket: None,
        });
    }
    Ok(read)
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    wish: Wish,
    Query(from): Query<FromTicket>,
    request: Request,
) -> laravel::Result<Page> {
    user.authorize(WishPolicy::view, &wish).await?;
    let stands = wishes::stands(&wish).await?;
    let (reads, run) = match &stands {
        Stands::Reads(doing, run) => (Some(doing), run.as_ref()),
        _ => (None, None),
    };
    let asked_by = User::find_or_fail(wish.asked_by_id).await?;
    let mut projects = Vec::new();
    let mut own_computer_allowed = Vec::new();
    for one in wish.projects.iter() {
        let project = Project::find_or_fail(one.id).await?;
        let rules = rules::combine(&rules::in_force(&project).await?);
        if rules.is_ok_and(|rules| rules.own_computer) {
            own_computer_allowed.push(project.id);
        }
        projects.push(json!({
            "id": project.id,
            "name": project.name,
            "folder": one.folder,
            "code_host": project.code_host,
            "command": !project.agent_command.is_empty(),
        }));
    }
    let gone = matches!(stands, Stands::Gone).then(|| wishes::GONE.to_string());
    let told = json!({
        "id": wish.id,
        "title": wishes::title(&wish),
        "words": wish.words,
        "ticket": wish.ticket_source.as_ref().map(|source| named(source)),
        "files": wish.files.iter().map(|file| json!({
            "name": file.name,
            "bytes": file.bytes,
            "ticket": file.ticket.as_ref().map(named),
        })).collect::<Vec<_>>(),
        "by": asked_by.name,
        "asked_at": wish.asked_at,
        "place": wish.place,
        "state": state(&wish, reads.is_some()),
        "agents": Vec::from_iter(reads.and_then(Clone::clone)),
        "stopping": wish.asked_to_stop_at.is_some() && reads.is_some(),
        "run": run.map(|run| run.id),
        "again": reads.is_some() && wish.answer.is_some(),
        "problem": gone.or_else(|| wish.problem.clone()),
        "said": wish.said,
        "chosen": wish.chosen,
        "started_at": wish.started_at,
        "finished_at": wish.finished_at,
    });
    let may_decide = user.can(WishPolicy::decide, &wish).await?;
    // While the plan can be made again, a ticket can still be added.
    let mut tickets_of = Vec::new();
    if may_decide && reads.is_none() && wish.started_at.is_none() {
        tickets_of = startable_in(wish.organization_id, &user).await?;
    }
    let among = tickets_of.clone();
    Ok(inertia::render(
        "Wishes/Show",
        props! {
            trackers => trackers::of(&user, &tickets_of, &request.origin()).await?,
            ticketsOf => tickets_of,
            from => from.clone(),
            loaded => inertia::lazy(async move || loaded(&from, &among).await),
            wish => told,
            projects,
            plan => wishes::plan_of(&wish)?.map(|plan| planned(&plan, wishes::digest(&wish))),
            tasks => on_their_way(wishes::going(&wish).await?).await?,
            mayDecide => may_decide,
            ownComputer => own_computer_allowed,
            claudeWaits => claude_sessions::why_not(true, &user).await?,
            mostFiles => MOST_FILES,
            mostBytes => MOST_BYTES,
        },
    ))
}

/// A ticket as the page names it.
fn named(source: &TicketSource) -> Value {
    json!({ "provider": source.provider, "reference": source.reference, "url": source.url })
}

fn planned(plan: &plan::Plan, digest: Option<String>) -> Value {
    json!({
        "digest": digest,
        "wish": plan.wish,
        "first": plan.first,
        "missing": plan.missing,
        "questions": plan.questions.iter().map(|one| json!({
            "question": one.question, "answers": one.answers, "why": one.why,
        })).collect::<Vec<_>>(),
        "tasks": plan.tasks.iter().map(|one| json!({
            "project": one.project,
            "title": one.title,
            "what": one.what,
            "done_when": one.done_when,
            "keep": one.keep,
            "builds_on": one.builds_on.iter().map(|found| json!({
                "what": found.what, "path": found.place.path, "line": found.place.line,
            })).collect::<Vec<_>>(),
            "waits_for": one.waits_for,
        })).collect::<Vec<_>>(),
        "unchanged": plan.unchanged.iter().map(|one| json!({ "project": one.project, "why": one.why })).collect::<Vec<_>>(),
        "by_hand": plan.by_hand,
        "later": plan.later.iter().map(|one| json!({
            "project": one.project, "title": one.title, "what": one.what,
        })).collect::<Vec<_>>(),
    })
}

/// The tasks that were started, each with its run and the steps of it.
async fn on_their_way(going: Vec<Going>) -> laravel::Result<Vec<Value>> {
    let runs: Vec<_> = going.iter().filter_map(|one| one.run.clone()).collect();
    let hosts = going
        .iter()
        .map(|one| (one.project.id, one.project.code_host))
        .collect();
    let mut steps = progress::of_each(&runs, &hosts).await?;
    let alone = own_computer::left_alone_among(&runs).await?;
    Ok(going
        .into_iter()
        .map(|one| {
            let run = one.run.as_ref();
            json!({
                "id": one.task.id,
                "number": one.task.number,
                "project": one.project.id,
                "title": one.task.title,
                "task": one.task.task,
                "waits_for": one.task.waits_for,
                "far": one.far,
                "problem": one.task.problem.clone().or_else(|| (one.far == Far::Problem).then(|| {
                    "Tollgate was stopped in the middle of starting it.".into()
                })),
                "run": run.map(|run| json!({
                    "id": run.id,
                    "status": run.status,
                    "failure": run.failure,
                    "attempt": run.attempt,
                    "left_alone": alone.contains(&run.id),
                    "steps": steps.remove(&run.id),
                })),
            })
        })
        .collect())
}

/// Takes a wish away whose tasks nobody started.
pub async fn destroy(Authenticated(user): Authenticated<User>, wish: Wish) -> laravel::Result<Redirect> {
    user.authorize(WishPolicy::decide, &wish).await?;
    wishes::remove(wish).await?;
    Ok(Redirect::to("/wishes").with("status", "The wish is removed."))
}
