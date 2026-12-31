use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{ValidRequest, invalid};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::github_connection::Attempt;
use crate::actions::{doors, github_sign_in, unfinished};
use crate::http::handlers::sign_in_apps;
use crate::integrations::github_app::{GITHUB, new_app_url};
use crate::integrations::github_sign_in::{INSTALLED_PATH, install_page, manifest};
use crate::models::{Door, Organization, OrganizationPolicy, User};

/// What an app GitHub is asked to make is kept as.
const KIND: &str = "github-sign-in";

/// The app GitHub was asked to make, and the organization there it is for.
#[derive(Serialize, Deserialize)]
struct Asked {
    attempt: Attempt,
    login: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct MakeApp {
    /// The company's organization at GitHub.
    #[validate(required, max_length(100))]
    login: String,
}

/// What GitHub adds to the address it sends the person back to.
#[laravel::query]
pub struct Made {
    code: Option<String>,
    state: Option<String>,
}

/// Where someone in charge has GitHub make the app, and tries it.
pub async fn edit(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let (organization, setup, way) = sign_in_apps::shown(Door::Github, &user, &session).await?;
    let address = doors::return_address(Door::Github);
    let app = setup.asked.as_ref().or(setup.in_force.as_ref());
    Ok(inertia::render(
        "People/GitHub",
        props! {
            way,
            // The organization whose repositories Tollgate works with is most likely the one.
            suggested => github_sign_in::accounts(&organization).await?.into_iter().next(),
            install => setup.asked.as_ref().and_then(|app| app.page_url.as_deref()).map(install_page),
            // GitHub sends people only to the address the app was made for.
            moved => app.is_some_and(|app| app.address.as_ref() != Some(&address)),
            origin => address.trim_end_matches(crate::integrations::github_sign_in::CALLBACK_PATH),
        },
    ))
}

/// Starts it: the form the person's browser takes to GitHub, for them to press Create there.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    form: ValidRequest<MakeApp>,
) -> laravel::Result<Json<Value>> {
    user.authorize(OrganizationPolicy::manage_people, &organization).await?;
    let login = form.login.trim();
    if let Err(problem) = github_sign_in::may_ask_for(&organization, login).await? {
        invalid!(login => problem);
    }
    let here = form.request().origin();
    // The page GitHub sends them back to has the same address as this one.
    let attempt = Attempt::begin(&user, organization.id, form.request().path().to_string());
    let made = format!("{here}{}", form.request().path());
    let url = new_app_url(GITHUB, Some(login), &attempt.state);
    let asked = Asked {
        attempt,
        login: login.to_string(),
    };
    unfinished::keep(KIND, &user, &asked).await?;
    let manifest = manifest(
        &made,
        &format!("{here}{INSTALLED_PATH}"),
        &doors::return_address(Door::Github),
    );
    Ok(Json(json!({ "url": url, "manifest": manifest.to_string() })))
}

/// Where GitHub sends the person once it made the app, to put it on the organization next.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    organization: Organization,
    Query(answer): Query<Made>,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(OrganizationPolicy::manage_people, &organization).await?;
    let asked = unfinished::find::<Asked>(KIND, &user).await?.filter(|asked| {
        asked
            .attempt
            .answered_by(answer.state.as_deref(), request.path(), &user, organization.id)
    });
    let Some((asked, code)) = asked.zip(answer.code.filter(|code| !code.is_empty())) else {
        return Ok(redirect!(edit).with(
            "problem",
            "That answer from GitHub is not from something you started. Start again.",
        ));
    };
    unfinished::forget(KIND, &user).await?;
    Ok(
        match github_sign_in::take(&organization, &asked.login, &code, &user).await? {
            Ok(install) => Redirect::to(install),
            Err(problem) => redirect!(edit).with("problem", problem),
        },
    )
}
