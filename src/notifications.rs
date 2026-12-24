//! What Tollgate tells people when they're needed, and how it reaches them: by email, in
//! Slack and Teams through incoming webhooks, and to other systems through signed
//! webhooks. `actions::notifications` decides who hears about what.
//!
//! A message carries the title, the project, the risk score, what is still needed and a
//! link to the console: never the patch, the task or hidden text, and nothing that acts.

use std::fmt;

use aws_lc_rs::hmac;
use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use laravel::http::client;
use laravel::mail::{Address, Mailable};
use laravel::notification;
use laravel::notification::{Mail, Receives, ReceivesMail, ReceivesSlack, Selected, Slack};
use laravel::slack::{self, Button, Section};
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::models::{ChannelKind, Choices, NotificationChannel, NotificationEvent, NotificationSetting, User};

/// What a message is about, for webhooks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Subject {
    Run { id: u64 },
    RuleVersion { id: u64 },
    Proposal { id: u64 },
}

/// One event, as every channel shows it.
#[derive(Clone, Debug, Serialize)]
pub struct Notice {
    pub event: NotificationEvent,
    pub organization_id: u64,
    pub organization: String,
    /// The team whose shared channels also hear about it.
    pub team: Option<String>,
    /// Whether it is about a project only some people see. Then only channels for its team
    /// hear about it.
    #[serde(default)]
    pub limited: bool,
    pub subject: Subject,
    /// Visible text only: see [`tollgate_core::ticket::headline`].
    pub title: String,
    pub project: String,
    pub risk: Option<u32>,
    /// `low`, `medium` or `high`.
    pub tier: Option<String>,
    /// What is still needed, or why nothing will be delivered.
    pub needed: String,
    pub url: String,
}

impl Notice {
    /// The first line of every message: "Run #12 waits for your approval".
    pub fn heading(&self, personal: bool) -> String {
        let title = &self.title;
        match self.event {
            NotificationEvent::RunAwaitingApproval | NotificationEvent::RuleVersionAwaitingApproval if personal => {
                format!("{title} waits for your approval")
            }
            NotificationEvent::RunAwaitingApproval | NotificationEvent::RuleVersionAwaitingApproval => {
                format!("{title} waits for approval")
            }
            NotificationEvent::RunWaitingForPerson if personal => format!("{title} waits for you"),
            NotificationEvent::RunWaitingForPerson => format!("{title} waits for its person"),
            NotificationEvent::ProposalWaiting => format!("A proposal waits to be started: {title}"),
            NotificationEvent::RunFailed => format!("{title} failed"),
            NotificationEvent::RunBlocked => format!("{title} was blocked"),
            // These have a message of their own: [`PlanNotice`].
            NotificationEvent::PlanLimitReached | NotificationEvent::PlanLimitReset => title.clone(),
        }
    }

    fn needed_label(&self) -> &'static str {
        match self.event {
            NotificationEvent::RunFailed | NotificationEvent::RunBlocked => "What happened",
            _ => "Still needed",
        }
    }

    fn action(&self) -> &'static str {
        match self.event {
            NotificationEvent::RunAwaitingApproval => "Review the change",
            NotificationEvent::RuleVersionAwaitingApproval => "Review the rules",
            NotificationEvent::ProposalWaiting => "Open the proposal",
            NotificationEvent::RunWaitingForPerson
            | NotificationEvent::RunFailed
            | NotificationEvent::RunBlocked
            | NotificationEvent::PlanLimitReached
            | NotificationEvent::PlanLimitReset => "Open the run",
        }
    }

    fn risk_text(&self) -> Option<String> {
        self.risk.map(|score| match &self.tier {
            Some(tier) => format!("{score} ({tier})"),
            None => score.to_string(),
        })
    }

    fn email(&self) -> NoticeEmail {
        NoticeEmail {
            heading: self.heading(true),
            title: self.title.clone(),
            project: self.project.clone(),
            risk: self.risk_text(),
            needed_label: self.needed_label().to_string(),
            needed: self.needed.clone(),
            action: self.action().to_string(),
            url: self.url.clone(),
            settings_url: format!("{}/notifications", app_url()),
        }
    }

    fn slack_message(&self, personal: bool) -> slack::Message {
        let mut section = Section::new(format!("*{}*", self.title)).field("Project", &self.project);
        if let Some(risk) = self.risk_text() {
            section = section.field("Risk", risk);
        }
        section = section.field(self.needed_label(), cut(&self.needed, 500));
        slack::Message::new(self.heading(personal))
            .section(section)
            .actions([Button::link(self.action(), &self.url).primary()])
            .context(["Tollgate. Approvals happen in the console, with the run's code."])
            .unfurl_links(false)
    }

    fn teams_message(&self, personal: bool) -> TeamsMessage {
        let mut facts = vec![json!({ "title": "Project", "value": teams_text(&self.project) })];
        if let Some(risk) = self.risk_text() {
            facts.push(json!({ "title": "Risk", "value": risk }));
        }
        facts.push(json!({ "title": self.needed_label(), "value": teams_text(&cut(&self.needed, 500)) }));
        TeamsMessage::card(
            vec![
                json!({
                    "type": "TextBlock",
                    "text": teams_text(&self.heading(personal)),
                    "weight": "Bolder",
                    "size": "Medium",
                    "wrap": true,
                }),
                json!({ "type": "FactSet", "facts": facts }),
                json!({
                    "type": "TextBlock",
                    "text": "Approvals happen in the console, with the run's code.",
                    "isSubtle": true,
                    "size": "Small",
                    "wrap": true,
                }),
            ],
            self.action(),
            &self.url,
        )
    }

    fn webhook_message(&self) -> laravel::Result<WebhookMessage> {
        let delivery = delivery_id()?;
        Ok(WebhookMessage {
            event: self.event.name().to_string(),
            delivery: delivery.clone(),
            body: json!({
                "id": delivery,
                "event": self.event.name(),
                "created_at": laravel::now().to_string(),
                "organization": { "id": self.organization_id, "name": self.organization },
                "team": self.team,
                "subject": self.subject,
                "title": self.title,
                "project": self.project,
                "risk": self.risk.map(|score| json!({ "score": score, "tier": self.tier })),
                "needed": self.needed,
                "url": self.url,
            }),
        })
    }
}

#[notification]
impl Notice {
    fn mail(&self, _person: &Person) -> NoticeEmail {
        self.email()
    }

    fn slack(&self, _person: &Person) -> slack::Message {
        self.slack_message(true)
    }

    #[via(Teams)]
    fn teams(&self, _person: &Person) -> TeamsMessage {
        self.teams_message(true)
    }

    fn channels(&self, person: &Person, channels: &mut Selected<Self, Person>) {
        if person.choices.email.contains(&self.event) {
            channels.add(Mail);
        }
        if person.choices.slack.contains(&self.event) {
            channels.add(Slack);
        }
        if person.choices.teams.contains(&self.event) {
            channels.add(Teams);
        }
    }
}

#[notification]
impl Notice {
    fn slack(&self, _channel: &NotificationChannel) -> slack::Message {
        self.slack_message(false)
    }

    #[via(Teams)]
    fn teams(&self, _channel: &NotificationChannel) -> TeamsMessage {
        self.teams_message(false)
    }

    #[via(Webhook)]
    fn webhook(&self, _channel: &NotificationChannel) -> laravel::Result<WebhookMessage> {
        self.webhook_message()
    }
}

/// The email a person gets, rendered from `resources/views/mail/notice.html`.
#[derive(Mailable)]
#[mail(subject = "{heading}", view = "mail.notice")]
pub struct NoticeEmail {
    pub heading: String,
    pub title: String,
    pub project: String,
    pub risk: Option<String>,
    pub needed_label: String,
    pub needed: String,
    pub action: String,
    pub url: String,
    pub settings_url: String,
}

/// A limit of the person's own Claude plan, reached or reset. It goes to them alone.
#[derive(Clone, Debug, Serialize)]
pub struct PlanNotice {
    pub event: NotificationEvent,
    pub heading: String,
    pub detail: String,
    /// What the button says, and where it leads.
    pub action: String,
    pub url: String,
}

#[notification]
impl PlanNotice {
    fn mail(&self, _person: &Person) -> PlanEmail {
        PlanEmail {
            heading: self.heading.clone(),
            detail: self.detail.clone(),
            action: self.action.clone(),
            url: self.url.clone(),
            settings_url: format!("{}/notifications", app_url()),
        }
    }

    fn slack(&self, _person: &Person) -> slack::Message {
        slack::Message::new(&self.heading)
            .section(Section::new(format!("*{}*\n{}", self.heading, self.detail)))
            .actions([Button::link(&self.action, &self.url).primary()])
            .unfurl_links(false)
    }

    #[via(Teams)]
    fn teams(&self, _person: &Person) -> TeamsMessage {
        TeamsMessage::card(
            vec![
                json!({
                    "type": "TextBlock",
                    "text": teams_text(&self.heading),
                    "weight": "Bolder",
                    "size": "Medium",
                    "wrap": true,
                }),
                json!({ "type": "TextBlock", "text": teams_text(&self.detail), "wrap": true }),
            ],
            &self.action,
            &self.url,
        )
    }

    fn channels(&self, person: &Person, channels: &mut Selected<Self, Person>) {
        if person.choices.email.contains(&self.event) {
            channels.add(Mail);
        }
        if person.choices.slack.contains(&self.event) {
            channels.add(Slack);
        }
        if person.choices.teams.contains(&self.event) {
            channels.add(Teams);
        }
    }
}

/// The same by email, rendered from `resources/views/mail/plan.html`.
#[derive(Mailable)]
#[mail(subject = "{heading}", view = "mail.plan")]
pub struct PlanEmail {
    pub heading: String,
    pub detail: String,
    pub action: String,
    pub url: String,
    pub settings_url: String,
}

/// Someone who may hear about an event, with what they chose and where.
#[derive(Clone)]
pub struct Person {
    pub user: User,
    pub choices: Choices,
    slack: Option<Secret>,
    teams: Option<Secret>,
}

impl Person {
    pub async fn of(user: &User) -> laravel::Result<Person> {
        let setting = NotificationSetting::first_where(NotificationSetting::user_id.eq(user.id)).await?;
        Ok(match setting {
            Some(setting) => Person {
                user: user.clone(),
                choices: setting.choices.0.clone(),
                slack: setting.slack_webhook.as_ref().map(|url| Secret(url.to_string())),
                teams: setting.teams_webhook.as_ref().map(|url| Secret(url.to_string())),
            },
            None => Person {
                user: user.clone(),
                choices: Choices::standard(),
                slack: None,
                teams: None,
            },
        })
    }

    /// Whether any channel they chose for `event` can reach them.
    pub fn hears(&self, event: NotificationEvent) -> bool {
        self.choices.email.contains(&event)
            || (self.slack.is_some() && self.choices.slack.contains(&event))
            || (self.teams.is_some() && self.choices.teams.contains(&event))
    }
}

impl fmt::Debug for Person {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Person")
            .field("user", &self.user.id)
            .finish_non_exhaustive()
    }
}

impl ReceivesMail for Person {
    fn mail_address(&self) -> Option<Address> {
        Some(Address::new(&self.user.email).with_name(&self.user.name))
    }
}

impl ReceivesSlack for Person {
    fn slack_route(&self) -> Option<slack::Route> {
        self.slack.as_ref().map(|url| slack::Route::webhook(&url.0))
    }
}

impl Receives<Teams> for Person {
    fn route(&self) -> Option<Secret> {
        self.teams.clone()
    }
}

impl ReceivesSlack for NotificationChannel {
    fn slack_route(&self) -> Option<slack::Route> {
        (self.kind == ChannelKind::Slack).then(|| slack::Route::webhook(self.url.as_str()))
    }
}

impl Receives<Teams> for NotificationChannel {
    fn route(&self) -> Option<Secret> {
        (self.kind == ChannelKind::Teams).then(|| Secret(self.url.to_string()))
    }
}

impl Receives<Webhook> for NotificationChannel {
    fn route(&self) -> Option<WebhookTarget> {
        let secret = self.secret.as_ref()?;
        (self.kind == ChannelKind::Webhook).then(|| WebhookTarget {
            url: self.url.to_string(),
            secret: secret.to_string(),
        })
    }
}

/// An address or key that must not reach a log, even through `Debug`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

/// Microsoft Teams, through an incoming webhook or a workflow that posts a card to a channel.
#[derive(Clone, Copy)]
pub struct Teams;

/// An Adaptive Card in the message envelope Teams webhooks take.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TeamsMessage(pub Value);

impl TeamsMessage {
    fn card(body: Vec<Value>, action: &str, url: &str) -> TeamsMessage {
        TeamsMessage(json!({
            "type": "message",
            "attachments": [{
                "contentType": "application/vnd.microsoft.card.adaptive",
                "contentUrl": null,
                "content": {
                    "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                    "type": "AdaptiveCard",
                    "version": "1.4",
                    "body": body,
                    "actions": [{ "type": "Action.OpenUrl", "title": action, "url": url }],
                },
            }],
        }))
    }
}

#[notification::channel(name = "teams")]
impl Teams {
    async fn send(url: Secret, message: TeamsMessage) -> laravel::Result<()> {
        client::post(url.0)
            .redact_url()
            .timeout(10.seconds())
            .json(&message)
            .ensure_successful()
            .await?;
        Ok(())
    }
}

/// Another system, through a signed HTTPS request.
#[derive(Clone, Copy)]
pub struct Webhook;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebhookTarget {
    url: String,
    secret: String,
}

impl fmt::Debug for WebhookTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WebhookTarget([redacted])")
    }
}

/// The event as JSON, with the ID that stays the same across retries.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WebhookMessage {
    pub event: String,
    pub delivery: String,
    pub body: Value,
}

#[notification::channel(name = "tollgate-webhook")]
impl Webhook {
    async fn send(target: WebhookTarget, message: WebhookMessage) -> laravel::Result<()> {
        let body = serde_json::to_vec(&message.body)?;
        let timestamp = laravel::now().timestamp().as_second();
        client::post(target.url)
            .redact_url()
            .timeout(10.seconds())
            .header("User-Agent", "Tollgate")
            .header("Tollgate-Event", &message.event)
            .header("Tollgate-Delivery", &message.delivery)
            .header("Tollgate-Signature", signature(&target.secret, timestamp, &body))
            .body(body, "application/json")
            .ensure_successful()
            .await?;
        Ok(())
    }
}

/// `t=<unix time>,v1=<hex HMAC-SHA256 of "<t>.<body>">`, as receivers check it.
pub fn signature(secret: &str, timestamp: i64, body: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let mut context = hmac::Context::with_key(&key);
    context.update(format!("{timestamp}.").as_bytes());
    context.update(body);
    format!("t={timestamp},v1={}", hex(context.sign().as_ref()))
}

fn delivery_id() -> laravel::Result<String> {
    let mut bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| laravel::abort_with(500, "No random bytes for a delivery ID."))?;
    Ok(hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn app_url() -> String {
    laravel::config().app.url.trim_end_matches('/').to_string()
}

fn cut(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let cut: String = text.chars().take(max_chars - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Teams renders Markdown in cards, so text that came from outside can't be allowed to
/// form a link whose words hide where it goes.
fn teams_text(text: &str) -> String {
    text.replace("](", "] (")
}

/// Where a Slack incoming webhook may be: Slack's own host, over HTTPS.
pub fn slack_address(url: &str) -> bool {
    https_host(url).is_some_and(|host| host == "hooks.slack.com") && path_of(url).len() > 1
}

/// Where a Teams incoming webhook or workflow may be.
pub fn teams_address(url: &str) -> bool {
    https_host(url).is_some_and(|host| {
        [".webhook.office.com", ".logic.azure.com", ".api.powerplatform.com"]
            .iter()
            .any(|suffix| host.ends_with(suffix) && host.len() > suffix.len())
    }) && path_of(url).len() > 1
}

/// Where an outbound webhook may be: anywhere, over HTTPS.
pub fn webhook_address(url: &str) -> bool {
    https_host(url).is_some_and(|host| host.contains('.') || host == "localhost")
}

/// The host of an `https://` address with no user, no port but 443 and nothing odd in it,
/// lowercased.
fn https_host(url: &str) -> Option<String> {
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') || authority.is_empty() {
        return None;
    }
    let host = match authority.split_once(':') {
        Some((host, "443")) => host,
        Some(_) => return None,
        None => authority,
    };
    let valid = host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    (valid && !host.starts_with('.') && !host.ends_with('.')).then(|| host.to_ascii_lowercase())
}

fn path_of(url: &str) -> &str {
    let rest = url.strip_prefix("https://").unwrap_or(url);
    rest.find('/').map_or("", |start| &rest[start..])
}

/// How the console names a saved address without showing it: its host and its last four
/// characters.
pub fn hint(url: &str) -> String {
    let host = https_host(url).unwrap_or_default();
    let tail: String = {
        let trimmed = url.trim_end_matches('/');
        let chars: Vec<char> = trimmed.chars().collect();
        chars[chars.len().saturating_sub(4)..].iter().collect()
    };
    format!("{host} …{tail}")
}
