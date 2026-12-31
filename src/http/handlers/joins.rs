use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::people::{self, Entered, Joins};
use crate::http::handlers::{dashboard, people as page};
use crate::models::{Organization, User};

#[laravel::input]
#[validate(anyone)]
pub struct MakeAccount {
    #[validate(max_length(255))]
    name: Option<String>,
    #[validate(password, confirmed)]
    password: Option<Password>,
    #[validate(max_length(64))]
    code: Option<String>,
}

/// What an invitation's link opens, for whoever holds it.
pub async fn show(auth: Auth<User>, session: Session, Params(secret): Params<String>) -> laravel::Result<Page> {
    let Some(invitation) = people::invited(&secret).await? else {
        return Ok(inertia::render("auth/Join", props! { invitation => None::<()> }));
    };
    let organization = Organization::find_or_fail(invitation.organization_id).await?;
    let asked_by = User::find(invitation.asked_by_id).await?.map(|user| user.name);
    let agreed = match invitation.approved_by_id {
        Some(id) => User::find(id).await?.map(|user| user.name),
        None => None,
    };
    let user = auth.user().await?;
    let known = User::query().filter(User::email.eq(&invitation.email)).exists().await?;
    if user.is_none() && known {
        // Logging in brings them back here.
        session.put("url.intended", format!("/join/{secret}"));
    }
    Ok(inertia::render(
        "auth/Join",
        props! {
            invitation => json!({
                "organization": organization.name,
                "email": invitation.email,
                "may": page::may(invitation.role),
                "asked_by": asked_by,
                // Whoever agreed has a code for them.
                "code_from": agreed,
                "until": invitation.expires_at,
                "secret": secret,
                // Whether they make an account, log in to theirs, or may join at once.
                "account": match user {
                    Some(user) if user.email == invitation.email => "yours",
                    Some(_) => "other",
                    None if known => "log_in",
                    None => "new",
                },
            }),
        },
    ))
}

pub async fn store(
    auth: Auth<User>,
    Params(secret): Params<String>,
    Valid(form): Valid<MakeAccount>,
) -> laravel::Result<Redirect> {
    let user = auth.user().await?;
    let code = form.code.as_deref().unwrap_or_default();
    let joined = match &user {
        Some(user) => people::join(&secret, Joins::Has(user), code).await?,
        None => {
            let Some(name) = form.name.as_deref().map(str::trim).filter(|name| !name.is_empty()) else {
                invalid!(name => "Say what you are called.");
            };
            let Some(password) = &form.password else {
                invalid!(password => "Choose a password.");
            };
            people::join(&secret, Joins::New { name, password }, code).await?
        }
    };
    let (joined, organization) = match joined {
        Entered::In(joined) => joined,
        Entered::WrongCode(wrong) => invalid!(code => wrong),
        Entered::Gone => {
            return Ok(Redirect::back().with("problem", "This link doesn't work anymore. Ask for a new one."));
        }
    };
    if user.is_none() {
        auth.login(&joined).await?;
        people::signed_in(&joined, "password", laravel::now().timestamp()).await?;
    }
    Ok(redirect!(dashboard::index).with("status", format!("Welcome to {}.", organization.name)))
}
