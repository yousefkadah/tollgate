//! Signing in with a work account at Microsoft: finding the company, and reading what Microsoft
//! answers. Which answers count is the trust core's decision (`tollgate_core::microsoft`), and
//! what they open is the same for every way in ([`super::doors`]).
//!
//! Microsoft posts its answer from its own page, and a browser sends no cookie of ours along
//! with that. So the answer is read where it arrives, put away for a moment, and the browser is
//! sent on to a page that has the session the attempt began in.

use laravel::prelude::*;
use laravel::{cache, str};
use serde::{Deserialize, Serialize};
use tollgate_core::microsoft::{self, NoCompany};

use crate::actions::doors::{self, Attempt, NewApp, Person, Proven};
use crate::integrations::microsoft::{self as service, NotFound, Said};
use crate::models::{Door, Organization, SignInApp, User};

/// What came back from Microsoft, between the request that brought it and the page after it.
#[derive(Serialize, Deserialize)]
pub struct Answered {
    state: String,
    said: Result<Said, String>,
}

/// Puts an answer away for the page the browser goes to next, and returns its key.
pub async fn put_away(state: &str, said: Result<Said, String>) -> laravel::Result<String> {
    let key = str::random(43);
    let answered = Answered {
        state: state.to_string(),
        said,
    };
    cache::put(&answer(&key), &answered, 2.minutes()).await?;
    Ok(key)
}

/// The answer under `key`, once.
pub async fn take(key: &str) -> laravel::Result<Option<Answered>> {
    cache::pull(&answer(key)).await
}

fn answer(key: &str) -> String {
    format!("microsoft:answer:{key}")
}

/// Who came back, if the answer is for this attempt through `app`, or what to tell them.
pub fn accept(app: &SignInApp, attempt: &Attempt, answered: Answered) -> Result<Proven, String> {
    if answered.state != attempt.state {
        return Err("Microsoft answered another attempt. Start again.".to_string());
    }
    let said = answered.said?;
    let identity = microsoft::accept(
        &said.answer(),
        &microsoft::Attempt {
            company: &app.company,
            app: &app.client_id,
            nonce: &attempt.secret,
            now: u64::try_from(doors::now()).unwrap_or(u64::MAX),
        },
    )
    .map_err(|refused| refused.to_string())?;
    let Some(email) = said.address else {
        return Err("Microsoft didn't say which address the account has.".to_string());
    };
    let person = Person {
        identity,
        name: said.name,
        email,
        login: None,
        guest: said.guest,
    };
    Ok(Proven::now(attempt, person))
}

/// Why a company can't be connected, by the field that says so.
pub enum NotSetUp {
    Company(String),
    App(String),
}

/// Asks that people of the company at `address`, a domain or someone's address there, come into
/// `organization` through `app`. It changes nothing before it was tried.
pub async fn set_up(
    organization: &Organization,
    address: &str,
    app: &str,
    by: &User,
) -> laravel::Result<Result<(), NotSetUp>> {
    let company = |text: &str| Ok(Err(NotSetUp::Company(text.to_string())));
    if let Err(refused) = doors::free_for(organization, Door::Microsoft).await? {
        return company(&refused);
    }
    let Some(domain) = domain_of(address) else {
        return company("Give your work email, such as you@your-company.com, or its part after the @.");
    };
    let Some(app) = microsoft::id(app) else {
        return Ok(Err(NotSetUp::App(
            "That isn't the ID. Copy the \u{201c}Application (client) ID\u{201d}, such as \
             1b2c3d4e-0000-0000-0000-000000000000."
                .to_string(),
        )));
    };
    let tenant = match service::company(&domain).await {
        Ok(tenant) => tenant,
        Err(NotFound::No(NoCompany::Personal)) => {
            return company("Personal accounts are kept there, not a company's. Use your work email.");
        }
        Err(NotFound::No(NoCompany::Unknown)) => {
            return company("Microsoft knows no company there. Check the spelling, or use the address you work with.");
        }
        Err(NotFound::Unreachable) => return company("Microsoft didn't answer. Try again in a moment."),
    };
    let new = NewApp {
        door: Door::Microsoft,
        company: tenant,
        named: domain,
        client_id: app,
        client_secret: None,
        page_url: None,
        address: None,
    };
    Ok(doors::ask(organization, new, by).await?.map_err(NotSetUp::Company))
}

/// The domain in what someone typed, which may be an address at it.
fn domain_of(text: &str) -> Option<String> {
    let text = text.trim().to_lowercase();
    let domain = text.rsplit('@').next().unwrap_or_default();
    let part = |part: &str| {
        !part.is_empty()
            && part.len() <= 63
            && !part.starts_with('-')
            && !part.ends_with('-')
            && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    let shaped = domain.len() <= 253 && domain.contains('.') && domain.split('.').all(part);
    shaped.then(|| domain.to_string())
}

#[cfg(test)]
mod tests {
    use super::domain_of;

    #[test]
    fn a_work_address_says_the_domain() {
        for (typed, domain) in [
            ("ada@acme.com", Some("acme.com")),
            (" Ada@Acme.co.uk ", Some("acme.co.uk")),
            ("acme.onmicrosoft.com", Some("acme.onmicrosoft.com")),
            ("acme", None),
            ("https://acme.com", None),
            ("acme.com/common", None),
            ("ada@", None),
            ("acme..com", None),
            ("-acme.com", None),
        ] {
            assert_eq!(domain_of(typed).as_deref(), domain, "{typed}");
        }
    }
}
