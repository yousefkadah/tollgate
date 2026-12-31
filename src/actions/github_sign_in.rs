//! Signing in with an account at GitHub: having GitHub make the app for it, and reading what it
//! says about someone. Which answers count is the trust core's decision
//! (`tollgate_core::github`), and what they open is the same for every way in
//! ([`super::doors`]).

use laravel::model::update;
use tollgate_core::{connect, github};

use crate::actions::doors::{self, Attempt, NewApp, Person, Proven};
use crate::integrations::github_app::{GITHUB, is_login};
use crate::integrations::github_sign_in::{self as service, Named};
use crate::models::{Door, Integration, Organization, Provider, SignInApp, User};

/// What GitHub adds to the address it sends someone back to.
#[laravel::query]
pub struct Answer {
    code: Option<String>,
    state: Option<String>,
    error: Option<String>,
}

/// Whether GitHub can make an app that lets members of the organization called `login` into
/// `organization`, or why not.
pub async fn may_ask_for(organization: &Organization, login: &str) -> laravel::Result<Result<(), String>> {
    let there = match doors::free_for(organization, Door::Github).await? {
        Ok(there) => there,
        Err(refused) => return Ok(Err(refused)),
    };
    if !is_login(login) {
        return Ok(Err(
            "That isn't an organization's name. It is the part after github.com/ in its address.".to_string(),
        ));
    }
    Ok(match service::named(login).await {
        Named::Person => Err(format!(
            "{login} is somebody's own account. Give the organization your company has at GitHub."
        )),
        // Some companies keep theirs hidden from everyone outside.
        Named::Nobody if !connected(organization, login).await? => Err(
            "GitHub knows no organization with that name. It is the part after github.com/ in its address.".to_string(),
        ),
        Named::Organization(number) => match there.in_force {
            Some(app) if app.company_number() != number => {
                Err(format!("{} is connected. Turn it off first.", app.named))
            }
            _ => Ok(()),
        },
        _ => Ok(()),
    })
}

/// The accounts at github.com that `organization` works with.
pub async fn accounts(organization: &Organization) -> laravel::Result<Vec<String>> {
    let connected = Integration::query()
        .filter(Integration::organization_id.eq(organization.id) & Integration::provider.eq(Provider::Github))
        .order_by(Integration::id.asc())
        .get()
        .await?;
    Ok(connected
        .iter()
        .filter(|one| one.server() == GITHUB)
        .filter_map(|one| one.account().map(String::from))
        .collect())
}

async fn connected(organization: &Organization, login: &str) -> laravel::Result<bool> {
    Ok(is_one_of(&accounts(organization).await?, login))
}

/// The accounts `organization` works with, where the one called `login` is none of them.
pub async fn works_with_others(organization: &Organization, login: &str) -> laravel::Result<Vec<String>> {
    let accounts = accounts(organization).await?;
    Ok(if is_one_of(&accounts, login) {
        Vec::new()
    } else {
        accounts
    })
}

fn is_one_of(accounts: &[String], login: &str) -> bool {
    accounts.iter().any(|account| account.eq_ignore_ascii_case(login))
}

/// Takes the app GitHub just made for the organization called `login`, and asks that people come
/// in through it. Returns the page there that puts it on the organization.
pub async fn take(
    organization: &Organization,
    login: &str,
    code: &str,
    by: &User,
) -> laravel::Result<Result<String, String>> {
    let made = match service::collect(code).await {
        Ok(made) => made,
        Err(problem) => return Ok(Err(problem)),
    };
    if !made.login.eq_ignore_ascii_case(login) {
        return Ok(Err(format!(
            "GitHub made the app for {} instead of {login}. Start again, and delete that app there.",
            made.login
        )));
    }
    let install = service::install_page(&made.page_url);
    let new = NewApp {
        door: Door::Github,
        company: made.organization.to_string(),
        named: made.login,
        client_id: made.client_id,
        client_secret: Some(made.client_secret),
        page_url: Some(made.page_url),
        address: Some(doors::return_address(Door::Github)),
    };
    Ok(doors::ask(organization, new, by).await?.map(|()| install))
}

/// Who came back through `app`, if the answer is for this attempt, or what to tell them.
/// `person` is who is signed in here in the same browser.
pub async fn accept(
    app: &SignInApp,
    attempt: &Attempt,
    answer: &Answer,
    person: Option<&User>,
) -> laravel::Result<Result<Proven, String>> {
    let answers = connect::accept(
        &connect::Attempt {
            state: &attempt.state,
            person: attempt.user_id.unwrap_or(0),
            organization: app.organization_id,
            page: service::CALLBACK_PATH,
            started_at: attempt.began,
        },
        &connect::Answer {
            state: answer.state.as_deref(),
            person: person.map_or(0, |user| user.id),
            organization: app.organization_id,
            page: service::CALLBACK_PATH,
            at: doors::now(),
        },
    );
    if !answers {
        return Ok(Err("GitHub answered another attempt. Start again.".to_string()));
    }
    let code = answer.code.as_deref().filter(|code| !code.is_empty());
    let (Some(code), None) = (code, &answer.error) else {
        return Ok(Err(service::problem(answer.error.as_deref().unwrap_or_default())));
    };
    let profile = match service::who(app, code, &attempt.secret).await {
        Ok(profile) => profile,
        Err(problem) => return Ok(Err(problem)),
    };
    let identity = match github::accept(profile.said, app.company_number()) {
        Ok(identity) => identity,
        Err(refused) => return Ok(Err(refused.to_string())),
    };
    let Some(email) = profile.address else {
        return Ok(Err(
            "GitHub hasn't confirmed your main email address yet. Do that there first, then try again.".to_string(),
        ));
    };
    if let Some(named) = profile.renamed {
        update!(SignInApp::query().filter(SignInApp::id.eq(app.id)) { named }).await?;
    }
    let person = Person {
        identity,
        name: profile.name,
        email,
        login: Some(profile.login),
        guest: false,
    };
    Ok(Ok(Proven::now(attempt, person)))
}
