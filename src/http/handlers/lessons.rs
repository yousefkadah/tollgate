use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use tollgate_core::lesson::{MAX_TEXT, MOST_KEPT};

use crate::actions::lessons;
use crate::actions::project_choice::Choice;
use crate::models::{Lesson, LessonPolicy, LessonState, Membership, Project, ProjectPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct WriteLesson {
    #[validate(required)]
    project_id: u64,
    #[validate(required, max_length(1000))]
    text: String,
    #[validate(max_length(1000))]
    path: Option<String>,
}

pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let organizations: Vec<u64> = Membership::of(&user).await?.iter().map(|m| m.organization_id).collect();
    let projects = Project::kept()
        .filter(Project::organization_id.is_in(organizations))
        .order_by(Project::name.asc())
        .get()
        .await?;
    let projects = choice.among(projects);
    Ok(inertia::render(
        "Lessons/Index",
        props! {
            lessons => lessons::shown(&user, &projects).await?,
            standings => lessons::standings(&user, &projects).await?,
            onTheWay => lessons::on_the_way(&projects).await?,
            most => MOST_KEPT,
            maxText => MAX_TEXT,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<WriteLesson>,
) -> laravel::Result<Redirect> {
    let project = Project::find_or_fail(form.project_id).await?;
    user.authorize(ProjectPolicy::write_lessons, &project).await?;
    match lessons::write(&project, &user, &form.text, form.path.as_deref()).await {
        // Said beside the words it refuses, not on a page of its own.
        Err(error) if error.status().as_u16() == 422 => invalid!(text => error.to_string()),
        written => written?,
    };
    Ok(Redirect::back().with("status", "Kept. The next run is told."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, lesson: Lesson) -> laravel::Result<Redirect> {
    user.authorize(LessonPolicy::decide, &lesson).await?;
    let said = match lessons::turn_down(&lesson, &user).await? {
        LessonState::Retired => "Retired. The next run isn't told it.",
        _ => "Dismissed. No run is told it.",
    };
    Ok(Redirect::back().with("status", said))
}
