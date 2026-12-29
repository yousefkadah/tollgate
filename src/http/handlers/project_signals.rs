use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Deserialize;

use crate::actions::projects::{self as actions, Signals};
use crate::http::handlers::projects;
use crate::integrations::signals::{self, SOURCES};
use crate::models::{Project, ProjectPolicy, Provider, User, project::REMOVED};

#[derive(Deserialize)]
pub struct At {
    source: Provider,
}

#[laravel::input]
#[validate(authorize(ProjectPolicy::connect, route))]
pub struct ChoosePlace {
    #[validate(required.message("Choose one from the list."))]
    place: String,
}

/// Has the project hear from one of the places the service lists, once that shows what there is.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut project: Project,
    Params(At { source }): Params<At>,
    Valid(form): Valid<ChoosePlace>,
) -> laravel::Result<Redirect> {
    choosable(&project, source)?;
    let name = source.label();
    let (connection, places) = match signals::offered(project.organization_id, source).await {
        Ok(offered) => offered,
        Err(problem) => invalid!(place => problem),
    };
    let Some(place) = places.into_iter().find(|place| place.id == form.place) else {
        invalid!(place => format!("{name} doesn't list that one. Choose one from the list."));
    };
    let lately = match signals::lately(&connection, &place.id).await {
        Ok(lately) => lately,
        Err(error) => {
            tracing::warn!(%error, "a place for a project to hear from could not be read");
            invalid!(place => format!(
                "{name} lists {}, but Tollgate couldn't read it. Try again in a moment, connect {name} as someone who may read it, or choose another one.",
                place.name
            ));
        }
    };
    let status = format!("{} hears from {} at {name}. {lately}", project.name, place.name);
    let chosen = Signals::of(&project).with(source, Some(place));
    actions::hear_from(&mut project, chosen, Some(&user)).await?;
    Ok(redirect!(projects::edit, &project).with("status", status))
}

/// What was proposed from there stays.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mut project: Project,
    Params(At { source }): Params<At>,
) -> laravel::Result<Redirect> {
    user.authorize(ProjectPolicy::connect, &project).await?;
    choosable(&project, source)?;
    let left = Signals::of(&project).with(source, None);
    actions::hear_from(&mut project, left, Some(&user)).await?;
    Ok(redirect!(projects::edit, &project).with(
        "status",
        format!("{} hears nothing from {} any more.", project.name, source.label()),
    ))
}

fn choosable(project: &Project, source: Provider) -> laravel::Result<()> {
    if !SOURCES.contains(&source) {
        return Err(laravel::abort(404));
    }
    if project.removed_at.is_some() {
        return Err(laravel::abort_with(409, REMOVED));
    }
    Ok(())
}
