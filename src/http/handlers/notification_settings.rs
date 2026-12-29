use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::models::{Choices, NotificationEvent, NotificationSetting, User};
use crate::notifications;

#[laravel::input]
#[validate(authenticated)]
pub struct SaveNotificationSettings {
    #[serde(default)]
    #[validate(max_items(20))]
    email: Vec<NotificationEvent>,
    #[serde(default)]
    #[validate(max_items(20))]
    slack: Vec<NotificationEvent>,
    #[serde(default)]
    #[validate(max_items(20))]
    teams: Vec<NotificationEvent>,
    /// Left empty to keep the saved address.
    #[validate(max_length(2048))]
    slack_webhook: Option<String>,
    #[validate(max_length(2048))]
    teams_webhook: Option<String>,
    #[serde(default)]
    forget_slack: bool,
    #[serde(default)]
    forget_teams: bool,
}

/// Saves what reaches the signed-in person, and where. A channel without an address
/// keeps no events.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveNotificationSettings>,
) -> laravel::Result<Redirect> {
    let slack = given(&form.slack_webhook);
    let teams = given(&form.teams_webhook);
    if slack.is_some_and(|url| !notifications::slack_address(url)) {
        invalid!(slack_webhook => "Paste a Slack incoming webhook: it starts with https://hooks.slack.com/.");
    }
    if teams.is_some_and(|url| !notifications::teams_address(url)) {
        invalid!(teams_webhook => "Paste the address a Teams workflow gave you: it is on api.powerplatform.com or logic.azure.com.");
    }

    let existing = NotificationSetting::first_where(NotificationSetting::user_id.eq(user.id)).await?;
    let has_slack = !form.forget_slack
        && (slack.is_some() || existing.as_ref().is_some_and(|setting| setting.slack_webhook.is_some()));
    let has_teams = !form.forget_teams
        && (teams.is_some() || existing.as_ref().is_some_and(|setting| setting.teams_webhook.is_some()));
    let choices = Choices {
        email: chosen(&form.email, true),
        slack: chosen(&form.slack, has_slack),
        teams: chosen(&form.teams, has_teams),
    };

    match existing {
        Some(mut setting) => {
            update!(setting { choices }).await?;
            if form.forget_slack {
                update!(setting {
                    slack_webhook: None::<String>,
                    slack_channel: None::<String>
                })
                .await?;
            } else if let Some(url) = slack {
                update!(setting {
                    slack_webhook: url,
                    slack_channel: None::<String>
                })
                .await?;
            }
            if form.forget_teams {
                update!(setting {
                    teams_webhook: None::<String>
                })
                .await?;
            } else if let Some(url) = teams {
                update!(setting { teams_webhook: url }).await?;
            }
        }
        None => {
            create!(NotificationSetting {
                user_id: user.id,
                choices,
                slack_webhook: slack.filter(|_| !form.forget_slack).map(str::to_string),
                teams_webhook: teams.filter(|_| !form.forget_teams).map(str::to_string),
            })
            .await?;
        }
    }
    Ok(Redirect::back().with("status", "Saved. Only what you chose will reach you."))
}

fn given(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|value| !value.is_empty())
}

/// The events in their usual order, once each, and none for a channel with no address.
fn chosen(events: &[NotificationEvent], reachable: bool) -> Vec<NotificationEvent> {
    NotificationEvent::ALL
        .into_iter()
        .filter(|event| reachable && events.contains(event))
        .collect()
}
