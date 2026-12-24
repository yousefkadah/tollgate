use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tollgate_core::structure::MAX_PROJECTS;

use crate::actions::project_choice::Choice;
use crate::actions::studies::About;
use crate::actions::{own_computer, studies};
use crate::models::{Membership, Organization, OrganizationPolicy, Project, Study, StudyKind, User};

#[laravel::input]
#[validate(authenticated)]
pub struct AskForStudy {
    #[validate(required)]
    organization_id: u64,
    /// The projects to read together. All that may be read, if none are named.
    #[serde(default)]
    projects: Vec<u64>,
    /// Where the agent reads them.
    #[serde(default)]
    place: StudyPlace,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum StudyPlace {
    /// With the person's own Claude Code.
    #[default]
    OwnComputer,
    /// With the agent the rules name.
    Sandbox,
}

pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let mut organizations = Vec::new();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        if choice
            .project
            .as_ref()
            .is_some_and(|project| project.organization_id != organization.id)
        {
            continue;
        }
        let mut projects = Project::kept_of(&user).await?;
        projects.retain(|project| project.organization_id == organization.id);
        let seen: Vec<u64> = Project::all_of(&user).await?.iter().map(|project| project.id).collect();
        let among = |of: Vec<Project>| -> Vec<u64> {
            of.iter()
                .map(|project| project.id)
                .filter(|id| seen.contains(id))
                .collect()
        };
        let readable = among(studies::readable(&organization).await?);
        let sandboxed = among(studies::sandboxed(&organization).await?);
        let kind = StudyKind::Structure;
        organizations.push(json!({
            "id": organization.id,
            "name": organization.name,
            "suggestions": studies::suggestions(&choice.among(projects.clone()), kind).await?,
            "projects": projects,
            "readable": readable,
            "sandboxed": sandboxed,
            "study": studies::latest(&organization, &seen).await?,
            "waiting": waiting(organization.id, &user, kind).await?,
            "failed": failed(organization.id, &user, kind).await?,
            "may_study": user.can(OrganizationPolicy::study, &organization).await?,
        }));
    }
    Ok(inertia::render(
        "Structure/Index",
        props! { organizations, mostProjects => MAX_PROJECTS },
    ))
}

/// The study of `kind` that `user` asked for and nobody did yet, for its page.
pub(super) async fn waiting(organization_id: u64, user: &User, kind: StudyKind) -> laravel::Result<Option<Value>> {
    let Some(study) = studies::waiting(organization_id, user, kind).await? else {
        return Ok(None);
    };
    // The command names folders on this machine, so only whoever runs it sees it.
    let (command, refusal) = match study.agent_run_id {
        Some(_) => (None, None),
        None => (
            Some(own_computer::typed_for("tollgate:study", study.id)?),
            studies::refusal(&study).await?,
        ),
    };
    Ok(Some(json!({
        "id": study.id,
        "projects": study.projects.iter().map(|one| one.id).collect::<Vec<_>>(),
        "topics": study.asked.iter().flat_map(|asked| asked.iter().map(|topic| &topic.key)).collect::<Vec<_>>(),
        "run": study.agent_run_id,
        "command": command,
        "refusal": refusal,
    })))
}

/// Why the last study of `kind` that `user` asked for came to nothing, if it did.
pub(super) async fn failed(organization_id: u64, user: &User, kind: StudyKind) -> laravel::Result<Option<String>> {
    let last = Study::query()
        .filter(
            Study::organization_id.eq(organization_id)
                & Study::requested_by_id.eq(user.id)
                & Study::kind.eq(kind)
                & Study::finished_at.is_not_null(),
        )
        .latest(Study::id)
        .first()
        .await?;
    Ok(last.and_then(|study| study.failure))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<AskForStudy>,
) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(form.organization_id).await?;
    user.authorize(OrganizationPolicy::study, &organization).await?;
    let mut projects = match form.place {
        StudyPlace::OwnComputer => studies::readable(&organization).await?,
        StudyPlace::Sandbox => studies::sandboxed(&organization).await?,
    };
    let seen: Vec<u64> = Project::kept_of(&user)
        .await?
        .iter()
        .map(|project| project.id)
        .collect();
    projects.retain(|project| seen.contains(&project.id));
    if form.projects.is_empty() {
        projects.truncate(MAX_PROJECTS);
    } else {
        let asked = form.projects.len();
        projects.retain(|project| form.projects.contains(&project.id));
        if projects.len() != asked {
            invalid!(projects => match form.place {
                StudyPlace::OwnComputer => "Pick only projects whose rules let Claude Code on your computer read them.",
                StudyPlace::Sandbox => "Pick only projects whose rules name an agent that studies them.",
            });
        }
    }
    if projects.is_empty() || projects.len() > MAX_PROJECTS {
        invalid!(projects => format!("Pick between 1 and {MAX_PROJECTS} projects."));
    }
    let asked = match form.place {
        StudyPlace::OwnComputer => studies::ask_for(&organization, &user, &projects, About::Structure).await,
        StudyPlace::Sandbox => studies::start(&organization, &user, &projects, About::Structure).await,
    };
    match asked {
        // Said beside the choice it refuses, not on a page of its own.
        Err(error) if error.status().as_u16() == 422 => invalid!(projects => error.to_string()),
        asked => asked?,
    };
    Ok(Redirect::to("/structure"))
}
