use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::marked_tickets::{self, Choice};
use crate::actions::rules;
use crate::http::handlers::autopilot::startable_agents;
use crate::integrations::{Connection, marked};
use crate::models::{Project, ProjectPolicy, Provider, TicketWatch, TicketWatchPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct WatchTickets {
    #[validate(required)]
    project_id: u64,
    #[validate(required)]
    provider: Provider,
    /// `owner/repo` on GitHub and GitLab, a project's or team's key on Jira and Linear.
    #[validate(required, max_length(255))]
    place: String,
    #[validate(required, max_length(64))]
    agent: String,
}

/// Has a project's marked tickets start by themselves from now on, in the name of whoever
/// asks, and reads them once so what is found shows right away.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<WatchTickets>,
) -> laravel::Result<Redirect> {
    let project = Project::find_or_fail(form.project_id).await?;
    user.authorize(ProjectPolicy::start_run, &project).await?;

    let rules = rules::combine(&rules::in_force(&project).await?)?;
    if rules.automatic.marked().is_none() {
        invalid!(project_id => "The rules don't let Tollgate start marked tickets by itself. Turn it on there first.");
    }
    if !startable_agents(&rules).contains(&form.agent.as_str()) {
        invalid!(agent => "This agent can't start by itself here. Choose one the rules allow that runs in a sandbox.");
    }
    let place = form.place.trim();
    if !marked::is_place(form.provider, place) {
        invalid!(place => place_hint(form.provider));
    }
    if let Err(error) = Connection::for_organization(project.organization_id, form.provider).await {
        invalid!(provider => error.to_string());
    }

    let choice = Choice {
        provider: form.provider,
        place: place.to_string(),
        agent: form.agent.clone(),
    };
    let watch = marked_tickets::switch_on(&project, &user, choice).await?;
    // What stopped the first look, if anything did, is kept with the watch and shown there.
    let started = marked_tickets::check(&watch).await.unwrap_or(0);
    Ok(Redirect::to("/autopilot").with(
        "status",
        match started {
            0 => "Switched on. Tollgate looks for marked tickets every minute.".to_string(),
            1 => "Switched on, and 1 ticket started.".to_string(),
            started => format!("Switched on, and {started} tickets started."),
        },
    ))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, ticket_watch: TicketWatch) -> laravel::Result<Redirect> {
    user.authorize(TicketWatchPolicy::stop, &ticket_watch).await?;
    marked_tickets::switch_off(ticket_watch, &user).await?;
    Ok(Redirect::to("/autopilot").with(
        "status",
        "Switched off. No more tickets start by themselves; runs that started go on.",
    ))
}

fn place_hint(provider: Provider) -> &'static str {
    match provider {
        Provider::Github => "Name the repository as owner/repo.",
        Provider::Gitlab => "Name the project with its group, such as group/project.",
        Provider::Jira => "Name the project by its key, such as ENG.",
        Provider::Linear => "Name the team by its key, such as ENG.",
        _ => "Tollgate doesn't read tickets from there.",
    }
}
