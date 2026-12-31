use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::claude_code;
use crate::actions::guide::{self, Guide};
use crate::actions::project_choice::{self, Choice};
use crate::http::middleware::holds;
use crate::integrations::own_system;
use crate::models::User;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        // Pages a guest may open share these too, and nothing there ends a session that no
        // longer holds. Whoever has one is a guest here, and so is a request without any.
        let user: Option<User> = match request.session() {
            Ok(session) => request.user().await?.filter(|user| holds(user, session)),
            Err(_) => None,
        };
        // On the heap: this future is part of every request, also of one that goes on to
        // deliver a change, and that comes close to the end of a thread's stack.
        let (steps, helper) = Box::pin(help_for(user.as_ref())).await?;
        let choice = Box::pin(choice_of(request, user.as_ref())).await?;
        // What the system the company built is called, if whoever runs this Tollgate says so.
        let system = user.as_ref().and_then(|_| own_system::known());
        let said = |key: &str| request.session().ok().and_then(|session| session.get::<String>(key));

        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => json!({ "user": user.as_ref().map(|u| json!({ "id": u.id, "name": u.name, "email": u.email })) }),
            guide => steps,
            helper,
            own_system => system.map(|known| json!({
                "name": known.name,
                "address": known.address,
                "logo": known.logo.map(|_| "/integrations/system-logo"),
            })),
            // What they narrowed the pages to, and the projects to choose from.
            choice => inertia::lazy(async move || switcher(choice, user).await),
            status => said("status"),
            // What didn't work, so it never looks like something that did.
            problem => said("problem"),
        })
    }

    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}

/// What the pages of `user` are narrowed to, kept for the pages after this one.
async fn choice_of(request: &Request, user: Option<&User>) -> laravel::Result<Option<Choice>> {
    let Some(user) = user else {
        return Ok(None);
    };
    let choice = Choice::of(request, user).await?;
    choice.remember(request)?;
    Ok(Some(choice))
}

/// What the switcher shows a person, or nothing for a guest.
async fn switcher(choice: Option<Choice>, user: Option<User>) -> laravel::Result<Value> {
    let (Some(choice), Some(user)) = (choice, user) else {
        return Ok(Value::Null);
    };
    Ok(json!({
        "id": choice.id(),
        "missing": choice.missing,
        "projects": project_choice::listed(&user).await?,
    }))
}

/// The guide for `user` while it is of use, and whom they may ask for help: the setup
/// helper, and their own Claude Code where `claude` says so.
async fn help_for(user: Option<&User>) -> laravel::Result<(Option<Guide>, Option<Value>)> {
    let Some(user) = user else {
        return Ok((None, None));
    };
    let Some(organization) = guide::set_up_by(user).await? else {
        return Ok((None, None));
    };
    let claude = claude_code::helps(&organization).await?;
    Ok((
        guide::left(&organization, user).await?,
        Some(json!({ "claude": claude })),
    ))
}
