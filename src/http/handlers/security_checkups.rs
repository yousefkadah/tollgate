use laravel::prelude::*;
use laravel::validation::invalid;

use super::studies::StudyPlace;
use crate::actions::studies::About;
use crate::actions::{security, studies};
use crate::models::{Organization, OrganizationPolicy, Project, ProjectPolicy, User};
use crate::support::artifacts::StoredTopic;

#[laravel::input]
#[validate(authenticated)]
pub struct AskForCheckup {
    #[validate(required)]
    project_id: u64,
    /// The security lists to go through. All of them, if none are named.
    #[serde(default)]
    topics: Vec<String>,
    /// Where the agent reads the project.
    #[serde(default)]
    place: StudyPlace,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<AskForCheckup>,
) -> laravel::Result<Redirect> {
    let project = Project::find_or_fail(form.project_id).await?;
    user.authorize(ProjectPolicy::view, &project).await?;
    let organization = Organization::find_or_fail(project.organization_id).await?;
    user.authorize(OrganizationPolicy::study, &organization).await?;
    if let Some(why) = security::unknown(&form.topics) {
        invalid!(topics => why);
    }
    let mut lists = tollgate_core::security::lists();
    lists.retain(|topic| form.topics.is_empty() || form.topics.contains(&topic.key));
    let about = About::Security(lists.iter().map(StoredTopic::from).collect());

    let may_read = match form.place {
        StudyPlace::OwnComputer => studies::readable(&organization).await?,
        StudyPlace::Sandbox => studies::sandboxed(&organization).await?,
    };
    if !may_read.iter().any(|one| one.id == project.id) {
        invalid!(project_id => match form.place {
            StudyPlace::OwnComputer => "The rules don't let Claude Code on your computer read this project.",
            StudyPlace::Sandbox => "The rules name no agent that studies this project.",
        });
    }
    let projects = [project];
    let asked = match form.place {
        StudyPlace::OwnComputer => studies::ask_for(&organization, &user, &projects, about).await,
        StudyPlace::Sandbox => studies::start(&organization, &user, &projects, about).await,
    };
    match asked {
        // Said beside the choice it refuses, not on a page of its own.
        Err(error) if error.status().as_u16() == 422 => invalid!(project_id => error.to_string()),
        asked => asked?,
    };
    Ok(Redirect::to("/security"))
}
