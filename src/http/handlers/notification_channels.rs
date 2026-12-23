use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::models::{
    ChannelKind, NotificationChannel, NotificationChannelPolicy, NotificationEvent, Organization, User,
};
use crate::notifications;

#[laravel::input]
#[validate(authenticated)]
pub struct NewNotificationChannel {
    #[validate(required)]
    organization_id: u64,
    #[validate(required)]
    kind: ChannelKind,
    #[validate(required, max_length(100))]
    name: String,
    /// Only this team's projects and rule sets; the whole organization when empty.
    #[validate(max_length(100))]
    team: Option<String>,
    #[validate(required, max_length(2048))]
    url: String,
    /// An outbound webhook's signing secret, which the browser makes for you to copy.
    #[validate(max_length(255))]
    secret: Option<String>,
    #[validate(required, max_items(5))]
    events: Vec<NotificationEvent>,
}

/// Shares a Slack or Teams channel, or another system, with the organization or a team.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<NewNotificationChannel>,
) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(form.organization_id).await?;
    user.authorize(NotificationChannelPolicy::manage, &organization).await?;

    let url = form.url.trim();
    let allowed = match form.kind {
        ChannelKind::Slack => notifications::slack_address(url),
        ChannelKind::Teams => notifications::teams_address(url),
        ChannelKind::Webhook => notifications::webhook_address(url),
    };
    if !allowed {
        match form.kind {
            ChannelKind::Slack => {
                invalid!(url => "Paste a Slack incoming webhook: it starts with https://hooks.slack.com/.")
            }
            ChannelKind::Teams => {
                invalid!(url => "Paste a Teams incoming webhook or workflow address, on webhook.office.com, logic.azure.com or api.powerplatform.com.")
            }
            ChannelKind::Webhook => invalid!(url => "Use an https:// address."),
        }
    }
    let secret = form
        .secret
        .as_deref()
        .map(str::trim)
        .filter(|secret| !secret.is_empty());
    let secret = match form.kind {
        ChannelKind::Webhook => match secret {
            Some(secret) if secret.len() >= 32 && !secret.contains(char::is_whitespace) => Some(secret.to_string()),
            _ => invalid!(secret => "Use a secret of at least 32 characters, with no spaces."),
        },
        _ => None,
    };
    let team = form
        .team
        .as_deref()
        .map(str::trim)
        .filter(|team| !team.is_empty())
        .map(str::to_string);
    let events: Vec<NotificationEvent> = NotificationEvent::ALL
        .into_iter()
        .filter(|event| !event.is_private() && form.events.contains(event))
        .collect();

    create!(NotificationChannel {
        organization_id: organization.id,
        kind: form.kind,
        name: form.name.trim(),
        team,
        url: url,
        secret,
        hint: notifications::hint(url),
        events,
        created_by_id: user.id,
    })
    .await?;
    Ok(Redirect::back().with(
        "status",
        "Channel added. It hears about the events you picked from now on.",
    ))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    notification_channel: NotificationChannel,
) -> laravel::Result<Redirect> {
    user.authorize(NotificationChannelPolicy::destroy, &notification_channel)
        .await?;
    notification_channel.delete().await?;
    Ok(Redirect::back().with("status", "Channel removed. It hears about nothing more."))
}
