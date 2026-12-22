//! Connecting GitHub by allowing it there. GitHub makes an app for the organization, with
//! only the permissions Tollgate uses, and hands its key over; the person chooses the
//! repositories; and GitHub, asked with that key, says where the app is.

use laravel::model::{create, update};
use laravel::str;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tollgate_core::connect::{self, Answer};

use crate::integrations::github_app::{self, MadeApp};
use crate::models::{GithubAppSetup, Integration, Organization, Provider, User};

/// A connection under way, kept in the person's session.
#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    user_id: u64,
    pub organization_id: u64,
    pub state: String,
    started_at: i64,
}

impl Attempt {
    pub fn begin(user: &User, organization: &Organization) -> Attempt {
        Attempt {
            user_id: user.id,
            organization_id: organization.id,
            state: str::random(43),
            started_at: now(),
        }
    }

    /// Whether the `state` GitHub sent `user` back with, for `organization`, answers this.
    pub fn answered_by(&self, state: Option<&str>, user: &User, organization: &Organization) -> bool {
        connect::accept(
            &connect::Attempt {
                state: &self.state,
                person: self.user_id,
                organization: self.organization_id,
                started_at: self.started_at,
            },
            &Answer {
                state,
                person: user.id,
                organization: organization.id,
                at: now(),
            },
        )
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

/// Keeps the app GitHub just made, in place of an earlier one.
pub async fn keep(organization: &Organization, app: MadeApp) -> laravel::Result<GithubAppSetup> {
    give_up(organization).await?;
    create!(GithubAppSetup {
        organization_id: organization.id,
        app_id: app.id,
        slug: app.slug,
        owner: app.owner,
        private_key: app.private_key,
    })
    .await
}

/// Connects the organization with the app under way, if GitHub says it is on an account.
/// Returns whether it did.
pub async fn finish(organization: &Organization, setup: GithubAppSetup) -> laravel::Result<bool> {
    let key = setup.private_key.to_string();
    let Some(installation) = github_app::installation(&setup.app_id, &setup.owner, &key).await? else {
        return Ok(false);
    };
    let settings = json!({
        "app_id": setup.app_id,
        "installation_id": installation.id,
        "app_slug": setup.slug,
        "account": installation.account,
        "repositories": installation.repositories,
        "manage_url": installation.manage_url,
    });
    let existing = Integration::first_where(
        Integration::organization_id.eq(organization.id) & Integration::provider.eq(Provider::Github),
    )
    .await?;
    match existing {
        Some(mut integration) => {
            update!(integration { settings, token: key }).await?;
        }
        None => {
            create!(Integration {
                organization_id: organization.id,
                provider: Provider::Github,
                settings,
                token: key,
            })
            .await?;
        }
    }
    setup.delete().await?;
    Ok(true)
}
