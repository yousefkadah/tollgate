use std::collections::BTreeSet;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::integrations::secret_app::{App, Service};
use crate::models::{
    Choices, Membership, NotificationChannel, NotificationChannelPolicy, NotificationEvent, NotificationSetting,
    Organization, Project, RuleSet, User,
};
use crate::notifications;

/// What reaches you, and the channels your organizations share.
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let setting = NotificationSetting::first_where(NotificationSetting::user_id.eq(user.id)).await?;
    let settings = match &setting {
        Some(setting) => json!({
            "choices": setting.choices.0,
            "slack": setting.slack_webhook.as_deref().map(|url| {
                setting.slack_channel.clone().unwrap_or_else(|| notifications::hint(url))
            }),
            "teams": setting.teams_webhook.as_deref().map(|url| notifications::hint(url)),
        }),
        None => json!({ "choices": Choices::standard(), "slack": null, "teams": null }),
    };

    let mut organizations = Vec::new();
    let mut channels = Vec::new();
    let mut can_manage_any = false;
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        let can_manage = user.can(NotificationChannelPolicy::manage, &organization).await?;
        can_manage_any |= can_manage;
        organizations.push(json!({
            "id": organization.id,
            "name": organization.name,
            "canManage": can_manage,
            // Only whoever makes a channel picks one, and a limited project's team says it is there.
            "teams": if can_manage { teams_of(organization.id).await? } else { Vec::new() },
        }));
        let rows = NotificationChannel::query()
            .filter(NotificationChannel::organization_id.eq(organization.id))
            .order_by(NotificationChannel::id.asc())
            .get()
            .await?;
        channels.extend(rows.iter().map(|channel| {
            json!({
                "id": channel.id,
                "organization_id": channel.organization_id,
                "organization": organization.name,
                "kind": channel.kind,
                "name": channel.name,
                "team": channel.team,
                "events": channel.events.0,
                "hint": can_manage.then(|| channel.hint.clone()),
                "canManage": can_manage,
            })
        }));
    }

    Ok(inertia::render(
        "Notifications/Index",
        props! {
            events => events(),
            settings,
            organizations,
            channels,
            canManage => can_manage_any,
            one_press => json!({ "slack": App::at(Service::Slack, &request.origin()).map(|app| app.way()) }),
        },
    ))
}

fn events() -> Vec<Value> {
    NotificationEvent::ALL
        .iter()
        .map(|event| {
            let (label, detail) = match event {
                NotificationEvent::RunAwaitingApproval => (
                    "A change waits for your approval",
                    "When a change is ready and your approval would count toward it.",
                ),
                NotificationEvent::RunWaitingForPerson => (
                    "A run waits for you",
                    "When a team’s plan is ready for you to read, or Tollgate prepares a run by itself that you do on your own computer.",
                ),
                NotificationEvent::RuleVersionAwaitingApproval => (
                    "Rules wait for your approval",
                    "When someone else proposes a rule version and you approve rules.",
                ),
                NotificationEvent::ProposalWaiting => (
                    "A proposal waits to be started",
                    "When a production signal becomes a proposal and you start runs.",
                ),
                NotificationEvent::RunFailed => ("Your run failed", "When a run you started fails."),
                NotificationEvent::RunBlocked => (
                    "Your run was blocked",
                    "When a run you started breaks a scope rule or its delivery is refused.",
                ),
                NotificationEvent::PlanLimitReached => (
                    "Your Claude limit is reached",
                    "When Claude Code on your own computer reaches a limit of your plan, or the share you set.",
                ),
                NotificationEvent::PlanLimitReset => (
                    "Your Claude limit has reset",
                    "When you can go on after that, with the runs that wait for you.",
                ),
            };
            json!({ "key": event, "label": label, "detail": detail, "private": event.is_private() })
        })
        .collect()
}

/// The teams the organization's projects and rule sets name, for a channel to follow.
async fn teams_of(organization_id: u64) -> laravel::Result<Vec<String>> {
    let mut teams = BTreeSet::new();
    for project in Project::kept()
        .filter(Project::organization_id.eq(organization_id))
        .get()
        .await?
    {
        teams.extend(project.team);
    }
    for set in RuleSet::query()
        .filter(RuleSet::organization_id.eq(organization_id))
        .get()
        .await?
    {
        teams.extend(set.team);
    }
    Ok(teams.into_iter().filter(|team| !team.trim().is_empty()).collect())
}
