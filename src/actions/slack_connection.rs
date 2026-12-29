//! Connecting a channel by choosing it at Slack, for a person or for an organization to
//! share. It leaves what pasting the address of an incoming webhook leaves: that address, and
//! no other access to Slack.

use laravel::model::{create, update};
use laravel::str;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::actions::{github_connection, unfinished};
use crate::integrations::secret_app::{App, Service};
use crate::models::{
    ChannelKind, Choices, NotificationChannel, NotificationEvent, NotificationSetting, Organization, User,
};
use crate::notifications;

/// The most characters a channel or a workspace may have in its name.
const NAME_CHARS: usize = 100;

/// The page people come back to from Slack.
const PAGE: &str = "/notifications/slack";

/// What a connection under way is kept as.
const KIND: &str = "slack";

/// A connection under way.
#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    asked: github_connection::Attempt,
    client_id: String,
    verifier: String,
    redirect_uri: String,
    /// `None` for a channel of the person's own.
    shared: Option<Shared>,
}

/// How an organization wants to share the channel.
#[derive(Clone, Serialize, Deserialize)]
pub struct Shared {
    pub organization_id: u64,
    /// Left out for the name it has at Slack.
    pub name: Option<String>,
    pub team: Option<String>,
    pub events: Vec<NotificationEvent>,
}

/// The channel a person chose, as Slack says.
struct Chosen {
    address: String,
    channel: Option<String>,
    workspace: Option<String>,
}

impl Attempt {
    /// Starts one for `user`, who uses Tollgate at `origin`. Returns the page at Slack to open.
    pub async fn begin(user: &User, app: &App, origin: &str, shared: Option<Shared>) -> laravel::Result<String> {
        let organization_id = shared.as_ref().map_or(0, |shared| shared.organization_id);
        let attempt = Attempt {
            asked: github_connection::Attempt::begin(user, organization_id, PAGE.to_string()),
            client_id: app.client_id.clone(),
            verifier: str::random(64),
            redirect_uri: format!("{origin}{PAGE}"),
            shared,
        };
        unfinished::keep(KIND, user, &attempt).await?;
        Ok(app.authorize_url(&attempt.redirect_uri, &attempt.asked.state, &attempt.verifier))
    }

    /// The one `user` has under way, if the `state` they came back to `page` with answers it.
    pub async fn answered_by(state: Option<&str>, page: &str, user: &User) -> laravel::Result<Option<Attempt>> {
        let attempt: Option<Attempt> = unfinished::find(KIND, user).await?;
        Ok(attempt.filter(|Attempt { asked, .. }| asked.answered_by(state, page, user, asked.organization_id)))
    }

    /// Forgets the one `user` has under way.
    pub async fn forget(user: &User) -> laravel::Result<()> {
        unfinished::forget(KIND, user).await
    }

    /// The organization that is to share the channel, if it is one of the person's own.
    pub async fn organization(&self) -> laravel::Result<Option<Organization>> {
        match &self.shared {
            Some(shared) => Ok(Some(Organization::find_or_fail(shared.organization_id).await?)),
            None => Ok(None),
        }
    }

    /// Finishes with the `code` Slack sent `user` back with, and returns what to tell them.
    /// `Err` says why nothing was connected.
    pub async fn finish(self, user: &User, code: &str) -> laravel::Result<Result<String, String>> {
        let answer = match App::named(Service::Slack, &self.client_id) {
            Some(app) => app.exchange(code, &self.verifier, &self.redirect_uri).await.ok(),
            None => None,
        };
        let Some(answer) = answer else {
            return Ok(Err("Slack didn't answer. Try again in a moment.".to_string()));
        };
        let body: Value = answer.json().unwrap_or_default();
        let Some(chosen) = Chosen::read(&body).filter(|_| answer.successful()) else {
            return Ok(Err(Service::Slack.refused(&body)));
        };
        let there = chosen
            .named()
            .map_or("there".to_string(), |named| format!("to {named}"));
        let hears = match self.shared {
            Some(shared) => chosen.share(user, shared).await?,
            None => chosen.keep(user).await?,
        };
        Ok(Ok(match hears.is_empty() {
            false => format!("Slack is connected. Tollgate writes {there} from now on."),
            true => format!("Slack is connected. Choose what Tollgate writes {there}."),
        }))
    }
}

impl Chosen {
    fn read(body: &Value) -> Option<Chosen> {
        let name = |said: &Value| {
            let name: String = said.as_str()?.trim().chars().take(NAME_CHARS).collect();
            (!name.is_empty()).then_some(name)
        };
        let webhook = &body["incoming_webhook"];
        Some(Chosen {
            address: webhook["url"]
                .as_str()
                .filter(|address| notifications::slack_address(address))?
                .to_string(),
            channel: name(&webhook["channel"]),
            workspace: name(&body["team"]["name"]),
        })
    }

    /// Such as `#deploys in Acme`.
    fn named(&self) -> Option<String> {
        let channel = self.channel.as_deref()?;
        Some(match &self.workspace {
            Some(workspace) => format!("{channel} in {workspace}"),
            None => channel.to_string(),
        })
    }

    /// Shares it, and returns what it hears about.
    async fn share(self, by: &User, shared: Shared) -> laravel::Result<Vec<NotificationEvent>> {
        let hint = self.named().unwrap_or_else(|| notifications::hint(&self.address));
        let channel = create!(NotificationChannel {
            organization_id: shared.organization_id,
            kind: ChannelKind::Slack,
            name: shared.name.or(self.channel).unwrap_or_else(|| "Slack".to_string()),
            team: shared.team,
            url: self.address,
            secret: None::<String>,
            hint,
            events: shared.events,
            created_by_id: by.id,
        })
        .await?;
        Ok(channel.events.0)
    }

    /// Makes it where `user` hears from Tollgate at Slack, and returns what about. Who had no
    /// channel there yet hears about everything but their own plan: others may read it too.
    async fn keep(self, user: &User) -> laravel::Result<Vec<NotificationEvent>> {
        let slack_channel = self.named();
        let setting = NotificationSetting::first_where(NotificationSetting::user_id.eq(user.id)).await?;
        let mut choices = setting
            .as_ref()
            .map_or_else(Choices::standard, |setting| setting.choices.0.clone());
        if setting.as_ref().is_none_or(|setting| setting.slack_webhook.is_none()) {
            choices.slack = NotificationEvent::shared(&NotificationEvent::ALL);
        }
        let hears = choices.slack.clone();
        match setting {
            Some(mut setting) => {
                update!(setting {
                    choices,
                    slack_webhook: self.address,
                    slack_channel
                })
                .await?;
            }
            None => {
                create!(NotificationSetting {
                    user_id: user.id,
                    choices,
                    slack_webhook: self.address,
                    slack_channel,
                })
                .await?;
            }
        }
        Ok(hears)
    }
}
