//! Connecting GitHub by allowing it there. GitHub makes an app for the organization, with
//! only the permissions Tollgate uses, and hands its key over; the person chooses the
//! repositories; and GitHub, asked with that key, says where the app is.

use laravel::model::create;
use laravel::str;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tollgate_core::connect::{self, Answer};

use crate::actions::connections::{self, Answered, Kept, Place};
use crate::integrations::github_app::{self, GITHUB, MadeApp};
use crate::models::{GithubAppSetup, Integration, Organization, Provider, User};

/// What a person started at a service, to compare the answer with that they come back with.
#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    user_id: u64,
    pub organization_id: u64,
    pub state: String,
    /// The page of Tollgate that the service was told to send them back to.
    page: String,
    started_at: i64,
}

impl Attempt {
    /// Starts one that `user` comes back to `page` from. `organization_id` is 0 for something
    /// of their own.
    pub fn begin(user: &User, organization_id: u64, page: String) -> Attempt {
        Attempt {
            user_id: user.id,
            organization_id,
            state: str::random(43),
            page,
            started_at: now(),
        }
    }

    /// Whether the `state` that `user` came back to `page` with, for that organization, answers
    /// this.
    pub fn answered_by(&self, state: Option<&str>, page: &str, user: &User, organization_id: u64) -> bool {
        connect::accept(
            &connect::Attempt {
                state: &self.state,
                person: self.user_id,
                organization: self.organization_id,
                page: &self.page,
                started_at: self.started_at,
            },
            &Answer {
                state,
                person: user.id,
                organization: organization_id,
                page,
                at: now(),
            },
        )
    }

    /// Whether `user` started this for that organization, and not too long ago.
    pub fn is_from(&self, user: &User, organization_id: u64) -> bool {
        self.answered_by(Some(&self.state), &self.page, user, organization_id)
    }
}

fn now() -> i64 {
    laravel::now().timestamp().as_second()
}

pub async fn under_way(organization: &Organization) -> laravel::Result<Option<GithubAppSetup>> {
    GithubAppSetup::first_where(GithubAppSetup::organization_id.eq(organization.id)).await
}

/// Forgets an app that was never put on a repository, and its key.
pub async fn give_up(organization: &Organization) -> laravel::Result<()> {
    if let Some(setup) = under_way(organization).await? {
        setup.delete().await?;
    }
    Ok(())
}

/// [`give_up`], if the app is for the account `connection` is on: that is settled another way
/// now. One for another account goes on.
pub async fn give_up_for(connection: &Integration) -> laravel::Result<()> {
    let under_way = GithubAppSetup::first_where(GithubAppSetup::organization_id.eq(connection.organization_id)).await?;
    if let Some(setup) = under_way
        && connection.server() == setup.server()
        && connection
            .account()
            .is_none_or(|account| account.eq_ignore_ascii_case(&setup.owner))
    {
        setup.delete().await?;
    }
    Ok(())
}

/// Keeps the app GitHub just made, in place of an earlier one.
pub async fn keep(organization: &Organization, app: MadeApp) -> laravel::Result<GithubAppSetup> {
    give_up(organization).await?;
    create!(GithubAppSetup {
        organization_id: organization.id,
        app_id: app.id,
        slug: app.slug,
        owner: app.owner,
        page_url: app.page_url,
        private_key: app.private_key,
    })
    .await
}

/// Connects the account the app under way is on, if GitHub says it is on one. `Err` says why
/// it wasn't kept, and then it stays under way.
pub async fn finish(
    organization: &Organization,
    by: &User,
    setup: GithubAppSetup,
) -> laravel::Result<Result<Option<Kept>, String>> {
    let key = setup.private_key.to_string();
    let server = setup.server();
    let installation = match github_app::installation(&server, &setup.app_id, &setup.owner, &key).await {
        Ok(Some(installation)) => installation,
        Ok(None) => return Ok(Ok(None)),
        Err(error) => {
            tracing::warn!(%error, "a GitHub didn't say where its app is installed");
            return Ok(Err(format!(
                "{} didn't say where the app is installed. Press \"I already chose them\" in a moment.",
                github_app::host_of(&server)
            )));
        }
    };
    let settings = json!({
        "url": (server != GITHUB).then_some(server),
        "app_id": setup.app_id,
        "installation_id": installation.id,
        "app_slug": setup.slug,
        "account": installation.account,
        "repositories": installation.repositories,
        "manage_url": installation.manage_url,
    });
    let new = Answered {
        provider: Provider::Github,
        settings,
        token: key,
    };
    let kept = connections::keep(organization, by, new, Place::Account).await?;
    if kept.is_ok() {
        setup.delete().await?;
    }
    Ok(kept.map(Some).map_err(|refused| refused.says()))
}
