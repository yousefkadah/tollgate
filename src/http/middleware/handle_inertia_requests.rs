use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::claude_code;
use crate::actions::guide::{self, Guide};
use crate::models::User;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        // On the heap: this future is part of every request, also of one that goes on to
        // deliver a change, and that comes close to the end of a thread's stack.
        let (steps, helper) = Box::pin(help_for(user.as_ref())).await?;
        let said = |key: &str| request.session().ok().and_then(|session| session.get::<String>(key));

        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => json!({ "user": user.map(|u| json!({ "id": u.id, "name": u.name, "email": u.email })) }),
            guide => steps,
            helper,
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
