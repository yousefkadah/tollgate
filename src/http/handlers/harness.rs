use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::harness;
use crate::actions::project_choice::Choice;
use crate::models::{Project, User};

pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let projects = choice.among(Project::kept_of(&user).await?);
    let listed: Vec<Value> = projects
        .iter()
        .map(|project| json!({ "id": project.id, "name": project.name }))
        .collect();
    let one = match &projects[..] {
        [project] => Some(project.clone()),
        _ => None,
    };
    let harness = match &one {
        Some(project) => Some(harness::of(&user, project).await?),
        None => None,
    };
    // Git reads each repository, and a code host answers when it likes, so the page doesn't wait.
    let (files, lengths) = match one {
        Some(project) => (
            inertia::defer(async move || harness::files(&project).await),
            inertia::null(),
        ),
        None if projects.is_empty() => (inertia::null(), inertia::null()),
        None => (
            inertia::null(),
            inertia::defer(async move || harness::lengths(projects.clone()).await),
        ),
    };
    Ok(inertia::render(
        "Harness/Index",
        props! {
            projects => listed,
            harness,
            files => files,
            lengths => lengths,
        },
    ))
}
