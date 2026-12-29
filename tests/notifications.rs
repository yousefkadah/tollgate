//! Telling the people who can act when they're needed: by email, in Slack and Teams, and
//! through signed outbound webhooks (V5).

mod common;

use app::actions::{improvements, rules, runs};
use app::integrations::TicketSource;
use app::models::{
    AgentRun, Approval, ChannelKind, Choices, NotificationChannel, NotificationEvent, NotificationSetting,
    Organization, Project, Provider, Role, RuleDocument, RuleLevel, RuleSet, RunStatus, User,
};
use app::notifications::{Notice, Person, Teams, Webhook};
use aws_lc_rs::hmac;
use laravel::db::{self, Json, col};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::notification::{self, Slack};
use laravel::testing::prelude::*;
use serde_json::json;

use common::spans::Spans;
use common::{Scratch, Verified, awaiting_approval, member, org_rules, verified_under};

const SLACK: &str = "https://hooks.slack.com/services/T0001/B0001/PersonalSlackSecret01";
const SHARED_SLACK: &str = "https://hooks.slack.com/services/T0001/B0002/SharedSlackSecret02";
const TEAMS: &str = "https://acme.webhook.office.com/webhookb2/a1/IncomingWebhook/b2/TeamsSecret03";
const HOOK: &str = "https://hooks.example.com/tollgate";
const SECRET: &str = "tgwh_test_only_not_a_real_signing_secret_0000";

use NotificationEvent::*;

fn every_event() -> Vec<NotificationEvent> {
    vec![
        RunAwaitingApproval,
        RunWaitingForPerson,
        RuleVersionAwaitingApproval,
        ProposalWaiting,
        RunFailed,
        RunBlocked,
    ]
}

/// The organization's rules, where someone other than the requester must approve.
fn someone_else_approves() -> RuleDocument {
    RuleDocument {
        requester_may_approve: Some(false),
        ..org_rules()
    }
}

async fn choose(user: &User, choices: Choices, slack: Option<&str>, teams: Option<&str>) -> laravel::Result<()> {
    create!(NotificationSetting {
        user_id: user.id,
        choices,
        slack_webhook: slack.map(str::to_string),
        teams_webhook: teams.map(str::to_string),
    })
    .await?;
    Ok(())
}

async fn shared(
    organization: &Organization,
    kind: ChannelKind,
    url: &str,
    team: Option<&str>,
    events: Vec<NotificationEvent>,
) -> laravel::Result<NotificationChannel> {
    let chief = member(organization, Role::ChiefEngineer).await?;
    create!(NotificationChannel {
        organization_id: organization.id,
        kind,
        name: "Reviews",
        team: team.map(str::to_string),
        url: url,
        secret: (kind == ChannelKind::Webhook).then(|| SECRET.to_string()),
        hint: "hint",
        events,
        created_by_id: chief.id,
    })
    .await
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[laravel::test(app = common::app)]
async fn a_change_waiting_for_approval_tells_the_people_who_can_approve_it_and_only_them(
    _app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let verified = verified_under(&mut scratch, someone_else_approves()).await?;
    let organization = verified.organization.clone();
    let requester = verified.engineer.clone();
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let reviewer = member(&organization, Role::Engineer).await?;
    let quiet = member(&organization, Role::Engineer).await?;
    let viewer = member(&organization, Role::Viewer).await?;
    let auditor = member(&organization, Role::Auditor).await?;
    let rule_approver = member(&organization, Role::RuleApprover).await?;
    let elsewhere = member(&Organization::factory().create().await?, Role::Engineer).await?;
    // The reviewer wants waiting changes in Slack instead of by email; `quiet` turned
    // them off altogether.
    choose(
        &reviewer,
        Choices {
            email: vec![RunFailed],
            slack: vec![RunAwaitingApproval],
            teams: vec![],
        },
        Some(SLACK),
        None,
    )
    .await?;
    choose(
        &quiet,
        Choices {
            email: vec![RunFailed, RunBlocked],
            slack: vec![],
            teams: vec![],
        },
        None,
        None,
    )
    .await?;

    let notifications = notification::fake();
    let fixture = verified.propose().await?;
    let run = fixture.run;
    let score = run
        .review
        .as_ref()
        .and_then(|review| review.risk.as_ref())
        .expect("the run is scored")
        .score;
    let link = format!("/runs/{}", run.id);

    notifications.assert_sent_to_where::<Notice>(&Person::of(&chief).await?, |sent| {
        let notice = sent.notification();
        sent.queued()
            && notice.event == RunAwaitingApproval
            && notice.title == format!("Run #{}", run.id)
            && notice.project == "demo"
            && notice.risk == Some(score)
            && notice.needed.starts_with("1 more approval")
            && notice.url.ends_with(&link)
            && sent.message::<Slack>().is_none()
            && sent.mail().is_some_and(|email| {
                email.subject() == format!("Run #{} waits for your approval", run.id)
                    && email.html().is_some_and(|html| {
                        html.contains(&link) && html.contains("demo") && html.contains("1 more approval")
                    })
            })
    });
    notifications.assert_sent_to_where::<Notice>(&Person::of(&reviewer).await?, |sent| {
        sent.queued()
            && sent.mail().is_none()
            && sent.message::<Teams>().is_none()
            && sent
                .message::<Slack>()
                .is_some_and(|message| message.text().contains("waits for your approval"))
    });
    for user in [&requester, &quiet, &viewer, &auditor, &rule_approver, &elsewhere] {
        notifications.assert_not_sent_to::<Notice>(&Person::of(user).await?);
    }
    // The two chief engineers (the one who set the rules, and `chief`) and the reviewer.
    notifications.assert_sent_times::<Notice>(3);
    assert!(notifications.sent::<Notice>().iter().all(|sent| sent.queued()));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_rule_version_waiting_for_a_second_admin_tells_the_admins_who_did_not_propose_it(
    _app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let proposer = member(&organization, Role::ChiefEngineer).await?;
    let second = member(&organization, Role::ChiefEngineer).await?;
    let rule_approver = member(&organization, Role::RuleApprover).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: "Organization rules",
    })
    .await?;

    let notifications = notification::fake();
    let version = rules::propose(&set, &proposer, org_rules(), false).await?;

    for admin in [&second, &rule_approver] {
        notifications.assert_sent_to_where::<Notice>(&Person::of(admin).await?, |sent| {
            let notice = sent.notification();
            notice.event == RuleVersionAwaitingApproval
                && notice.title == "Organization rules, version 1"
                && notice.url.ends_with(&format!("/rule-versions/{}", version.id))
                && sent.mail().is_some()
        });
    }
    for user in [&proposer, &engineer] {
        notifications.assert_not_sent_to::<Notice>(&Person::of(user).await?);
    }
    notifications.assert_sent_times::<Notice>(2);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn messages_carry_the_title_and_link_and_never_the_patch_the_task_or_hidden_text(
    _app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let verified = verified_under(&mut scratch, org_rules()).await?;
    let organization = verified.organization.clone();
    let requester = verified.engineer.clone();
    let mut run = verified.run.clone();
    update!(run {
        ticket: "TASK-MARKER: make add add",
        ticket_source: Some(Json(TicketSource {
            provider: Provider::Github,
            reference: "#7".into(),
            url: "https://github.com/acme/demo/issues/7".into(),
            title: "Fix add\u{200B} in invoices <!-- HIDDEN-MARKER -->\u{E0054}\u{E0041}\u{E0047}\nSECOND-LINE-MARKER"
                .into(),
            author: None,
            hidden: vec![],
            acceptance_criteria: vec![],
            digest: String::new(),
            internal_id: None,
        })),
    })
    .await?;
    choose(
        &requester,
        Choices {
            email: every_event(),
            slack: every_event(),
            teams: every_event(),
        },
        Some(SLACK),
        Some(TEAMS),
    )
    .await?;
    let slack = shared(&organization, ChannelKind::Slack, SHARED_SLACK, None, every_event()).await?;
    let teams = shared(
        &organization,
        ChannelKind::Teams,
        TEAMS,
        None,
        vec![RunAwaitingApproval],
    )
    .await?;
    let webhook = shared(
        &organization,
        ChannelKind::Webhook,
        HOOK,
        None,
        vec![RunAwaitingApproval],
    )
    .await?;
    let other_team = shared(
        &organization,
        ChannelKind::Slack,
        "https://hooks.slack.com/services/T0001/B0003/PaymentsTeam03",
        Some("payments"),
        every_event(),
    )
    .await?;
    let other_event = shared(
        &organization,
        ChannelKind::Slack,
        "https://hooks.slack.com/services/T0001/B0004/FailuresOnly04",
        None,
        vec![RunFailed],
    )
    .await?;

    let notifications = notification::fake();
    let verified = Verified {
        organization: organization.clone(),
        engineer: requester.clone(),
        run,
    };
    let fixture = verified.propose().await?;

    for channel in [&slack, &teams, &webhook] {
        notifications.assert_sent_to::<Notice>(channel);
    }
    for channel in [&other_team, &other_event] {
        notifications.assert_not_sent_to::<Notice>(channel);
    }
    notifications.assert_sent_to_where::<Notice>(&Person::of(&requester).await?, |sent| {
        sent.mail().is_some() && sent.message::<Slack>().is_some() && sent.message::<Teams>().is_some()
    });

    let sent = notifications.sent::<Notice>();
    assert!(!sent.is_empty());
    for sent in &sent {
        assert_eq!(sent.notification().title, "Fix add in invoices");
        let mut texts = vec![serde_json::to_string(sent.notification())?];
        if let Some(email) = sent.mail() {
            texts.push(email.subject().to_string());
            texts.extend(email.html().map(str::to_string));
            texts.extend(email.text().map(str::to_string));
        }
        if let Some(message) = sent.message::<Slack>() {
            texts.push(serde_json::to_string(message)?);
        }
        if let Some(message) = sent.message::<Teams>() {
            texts.push(serde_json::to_string(message)?);
        }
        if let Some(message) = sent.message::<Webhook>() {
            texts.push(serde_json::to_string(message)?);
        }
        let text = texts.join("\n");
        assert!(text.contains("Fix add in invoices"), "{text}");
        assert!(text.contains(&format!("/runs/{}", fixture.run.id)), "{text}");
        for leak in [
            "TASK-MARKER",
            "HIDDEN-MARKER",
            "SECOND-LINE-MARKER",
            "a + b",
            "\u{200B}",
            "\u{E0054}",
        ] {
            assert!(!text.contains(leak), "a message carries {leak:?}: {text}");
        }
    }

    // A title written to look like a link stays text in Teams.
    let mut run = AgentRun::find_or_fail(fixture.run.id).await?;
    let mut source = run.ticket_source.clone().unwrap().0;
    source.title = "[Approve now](https://evil.example)".into();
    update!(run {
        ticket_source: Some(Json(source)),
        status: RunStatus::Running,
    })
    .await?;
    let notifications = notification::fake();
    runs::propose_candidate(run.id).await?;
    notifications.assert_sent_to_where::<Notice>(&teams, |sent| {
        sent.message::<Teams>().is_some_and(|message| {
            !serde_json::to_string(message)
                .unwrap()
                .contains("](https://evil.example)")
        })
    });
    Ok(())
}

#[laravel::test(app = common::app)]
async fn webhook_addresses_are_stored_encrypted_and_never_shown_or_logged_and_a_failing_provider_never_holds_up_a_run(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let verified = verified_under(&mut scratch, org_rules()).await?;
    let organization = verified.organization.clone();
    let requester = verified.engineer.clone();
    let chief = member(&organization, Role::ChiefEngineer).await?;

    app.put("/notification-settings")
        .acting_as(&requester)
        .from("/notifications")
        .json(json!({
            "email": ["run.failed"],
            "slack": ["run.awaiting_approval"],
            "teams": [],
            "slack_webhook": SLACK,
        }))
        .await
        .assert_redirect_back_without_errors();
    app.post("/notification-channels")
        .acting_as(&chief)
        .from("/notifications")
        .json(json!({
            "organization_id": organization.id,
            "kind": "teams",
            "name": "Reviews",
            "url": TEAMS,
            "events": ["run.awaiting_approval"],
        }))
        .await
        .assert_redirect_back_without_errors();

    let stored: Option<String> = db::table("notification_settings")
        .filter(col("user_id").eq(requester.id))
        .value("slack_webhook")
        .await?;
    assert!(stored.is_some_and(|stored| !stored.contains("hooks.slack.com")));
    let stored: Option<String> = db::table("notification_channels")
        .filter(col("organization_id").eq(organization.id))
        .value("url")
        .await?;
    assert!(stored.is_some_and(|stored| !stored.contains("webhook.office.com")));
    let setting = NotificationSetting::first_where(NotificationSetting::user_id.eq(requester.id))
        .await?
        .unwrap();
    assert_eq!(setting.slack_webhook.as_ref().unwrap().as_str(), SLACK);

    for user in [&requester, &chief] {
        let page = app.get("/notifications").acting_as(user).await;
        let body = page.assert_ok().text();
        for secret in [SLACK, TEAMS, "PersonalSlackSecret01", "TeamsSecret03"] {
            assert!(!body.contains(secret), "the page shows {secret}");
        }
    }
    app.get("/notifications")
        .acting_as(&requester)
        .await
        .assert_inertia()
        .equals("settings.slack", "hooks.slack.com …et01")
        .has_count("channels", 1)
        .equals("channels.0.name", "Reviews");

    // Slack and Teams are down. The run still waits for approval, and neither address
    // reaches the logs.
    let http = client::fake()
        .with("hooks.slack.com", 500)
        .with("webhook.office.com", client::failed_connection());
    let spans = Spans::default();
    let fixture = {
        let _capture = spans.capture();
        verified.propose().await?
    };
    assert_eq!(fixture.run.status, RunStatus::AwaitingApproval);
    http.assert_sent(|request| request.url().contains("hooks.slack.com"));
    http.assert_sent(|request| request.url().contains("webhook.office.com"));
    assert!(spans.lines() > 0, "the failures are logged");
    let logged = spans.text();
    for secret in [SLACK, TEAMS, "PersonalSlackSecret01", "TeamsSecret03", "B0001"] {
        assert!(!logged.contains(secret), "the logs carry {secret}: {logged}");
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn outbound_webhooks_are_signed_with_their_own_secret(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let verified = verified_under(&mut scratch, org_rules()).await?;
    let organization = verified.organization.clone();
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let save = |secret: &str| {
        app.post("/notification-channels")
            .acting_as(&chief)
            .from("/notifications")
            .json(json!({
                "organization_id": organization.id,
                "kind": "webhook",
                "name": "Audit log",
                "url": HOOK,
                "secret": secret,
                "events": ["run.awaiting_approval"],
            }))
    };
    save("too-short").await.assert_invalid(&["secret"]);
    save(SECRET).await.assert_redirect_back_without_errors();

    let http = client::fake();
    let fixture = verified.propose().await?;

    let requests: Vec<_> = http
        .sent()
        .into_iter()
        .filter(|request| request.url().starts_with(HOOK))
        .collect();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.header("tollgate-event"), Some("run.awaiting_approval"));
    assert!(request.header("tollgate-delivery").is_some_and(|id| id.len() >= 16));
    let signature = request.header("tollgate-signature").expect("the request is signed");
    let (timestamp, digest) = signature
        .strip_prefix("t=")
        .and_then(|rest| rest.split_once(",v1="))
        .expect("t=<time>,v1=<hex>");
    let now = laravel::now().timestamp().as_second();
    assert!((now - timestamp.parse::<i64>().unwrap()).abs() < 300);

    let key = hmac::Key::new(hmac::HMAC_SHA256, SECRET.as_bytes());
    let mut signed = format!("{timestamp}.").into_bytes();
    signed.extend_from_slice(request.body());
    assert_eq!(digest, hex(hmac::sign(&key, &signed).as_ref()));
    let mut tampered = signed.clone();
    tampered.push(b' ');
    assert_ne!(digest, hex(hmac::sign(&key, &tampered).as_ref()));

    let body: serde_json::Value = serde_json::from_slice(request.body())?;
    assert_eq!(body["event"], "run.awaiting_approval");
    assert_eq!(body["organization"]["id"], organization.id);
    assert_eq!(body["subject"], json!({ "type": "run", "id": fixture.run.id }));
    assert_eq!(body["title"], format!("Run #{}", fixture.run.id));
    assert_eq!(body["project"], "demo");
    assert!(
        body["url"]
            .as_str()
            .unwrap()
            .ends_with(&format!("/runs/{}", fixture.run.id))
    );

    // The secret never comes back.
    let page = app.get("/notifications").acting_as(&chief).await;
    assert!(!page.text().contains(SECRET));
    let stored: Option<String> = db::table("notification_channels")
        .filter(col("organization_id").eq(organization.id))
        .value("secret")
        .await?;
    assert!(stored.is_some_and(|stored| !stored.contains(SECRET)));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_failed_or_blocked_run_tells_the_person_who_started_it(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let verified = verified_under(&mut scratch, org_rules()).await?;
    let requester = verified.engineer.clone();
    let colleague = member(&verified.organization, Role::Engineer).await?;
    let chief = member(&verified.organization, Role::ChiefEngineer).await?;

    let notifications = notification::fake();
    runs::fail(verified.run.id, "the checks failed: FAILURE-MARKER").await?;
    notifications.assert_sent_to_where::<Notice>(&Person::of(&requester).await?, |sent| {
        let notice = sent.notification();
        notice.event == RunFailed
            && sent
                .mail()
                .is_some_and(|email| email.html().is_some_and(|html| !html.contains("FAILURE-MARKER")))
    });
    for user in [&colleague, &chief] {
        notifications.assert_not_sent_to::<Notice>(&Person::of(user).await?);
    }

    // A delivery that finds the stored change altered also tells the chief engineers.
    let fixture = awaiting_approval(&mut scratch).await?;
    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;
    let approval = create!(Approval {
        agent_run_id: fixture.run.id,
        approver_id: fixture.engineer.id,
        candidate_hash: fixture.candidate.as_str(),
        created_at: laravel::now(),
    })
    .await?;
    common::tamper_with_patch(&fixture.run).await?;
    let notifications = notification::fake();
    assert!(!runs::deliver(fixture.run.id, approval.id).await?);
    for user in [&fixture.engineer, &chief] {
        notifications
            .assert_sent_to_where::<Notice>(&Person::of(user).await?, |sent| sent.notification().event == RunBlocked);
    }

    // Someone who turned an event off doesn't hear about it.
    let verified = verified_under(&mut scratch, org_rules()).await?;
    choose(
        &verified.engineer,
        Choices {
            email: vec![RunAwaitingApproval],
            slack: vec![],
            teams: vec![],
        },
        None,
        None,
    )
    .await?;
    let notifications = notification::fake();
    runs::fail(verified.run.id, "boom").await?;
    notifications.assert_not_sent_to::<Notice>(&Person::of(&verified.engineer).await?);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_proposal_waiting_to_be_started_tells_the_people_who_start_runs(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = common::sentry::Sentry::default();
    let _http = common::sentry::fake(fixture.clone());
    let organization = Organization::factory().create().await?;
    common::active_rules(
        &organization,
        RuleDocument {
            improvements: Some(app::models::ImprovementsDocument {
                tests: vec!["tests/**".into()],
                ..Default::default()
            }),
            ..org_rules()
        },
    )
    .await?;
    let repo = common::demo_repo(&mut scratch);
    let mut project: Project = common::project(&organization, &repo, &["true"]).await?;
    update!(project {
        sentry_project: Some("demo-api".to_string()),
    })
    .await?;
    create!(app::models::Integration {
        organization_id: organization.id,
        provider: Provider::Sentry,
        settings: json!({ "url": common::sentry::URL, "organization": "acme" }),
        token: common::sentry::TOKEN,
    })
    .await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let viewer = member(&organization, Role::Viewer).await?;

    let notifications = notification::fake();
    let collected = improvements::collect().await?;
    assert!(collected.proposed > 0, "{:?}", collected.failed);

    notifications.assert_sent_to_where::<Notice>(&Person::of(&engineer).await?, |sent| {
        let notice = sent.notification();
        notice.event == ProposalWaiting && notice.url.contains("/improvements/") && !notice.title.is_empty()
    });
    notifications.assert_not_sent_to::<Notice>(&Person::of(&viewer).await?);
    Ok(())
}

/// What the page switches on for someone who never chose, and for a new channel.
#[laravel::test(app = common::app)]
async fn everything_there_is_to_hear_about_can_be_chosen_at_once(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let mut everything = Vec::new();
    let page = app.get("/notifications").acting_as(&chief).await;
    page.assert_ok()
        .assert_inertia()
        .satisfies("events", |events: Vec<serde_json::Value>| {
            everything = events.iter().map(|event| event["key"].clone()).collect();
            events.len() == NotificationEvent::ALL.len()
        });

    app.put("/notification-settings")
        .acting_as(&chief)
        .from("/notifications")
        .json(json!({
            "email": everything,
            "slack": everything,
            "teams": everything,
            "slack_webhook": SLACK,
            "teams_webhook": TEAMS,
        }))
        .await
        .assert_redirect_back_without_errors();
    let saved = NotificationSetting::first_where(NotificationSetting::user_id.eq(chief.id))
        .await?
        .unwrap();
    for chosen in [&saved.choices.email, &saved.choices.slack, &saved.choices.teams] {
        assert_eq!(chosen, &NotificationEvent::ALL.to_vec());
    }

    app.post("/notification-channels")
        .acting_as(&chief)
        .from("/notifications")
        .json(json!({
            "organization_id": organization.id,
            "kind": "slack",
            "name": "Reviews",
            "url": SHARED_SLACK,
            "events": everything,
        }))
        .await
        .assert_redirect_back_without_errors();
    let channel = NotificationChannel::first_where(NotificationChannel::organization_id.eq(organization.id))
        .await?
        .unwrap();
    assert_eq!(
        channel.events.0,
        every_event(),
        "nobody else hears about a person's own plan"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn people_choose_their_own_events_and_only_chief_engineers_manage_shared_channels(
    app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let viewer = member(&organization, Role::Viewer).await?;
    let (_, token) = app::actions::tokens::issue(&chief, "ci", vec![app::models::Scope::ReadRuns], 30).await?;

    // Anyone can choose what reaches them, with their own Slack and Teams addresses.
    app.get("/notifications")
        .acting_as(&viewer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("settings.choices.email.0", "run.awaiting_approval")
        .equals("canManage", false);
    let choices = json!({
        "email": ["run.failed"],
        "slack": [],
        "teams": ["run.failed"],
        "teams_webhook": TEAMS,
    });
    app.put("/notification-settings")
        .acting_as(&viewer)
        .from("/notifications")
        .json(choices.clone())
        .await
        .assert_redirect_back_without_errors();
    let saved = NotificationSetting::first_where(NotificationSetting::user_id.eq(viewer.id))
        .await?
        .unwrap();
    assert_eq!(saved.choices.email, vec![RunFailed]);
    assert_eq!(saved.choices.teams, vec![RunFailed]);
    assert_eq!(saved.teams_webhook.as_ref().unwrap().as_str(), TEAMS);

    // Saving without the address keeps it; forgetting it removes it and the choices that need it.
    app.put("/notification-settings")
        .acting_as(&viewer)
        .from("/notifications")
        .json(json!({ "email": ["run.failed"], "slack": [], "teams": ["run.failed"] }))
        .await
        .assert_redirect_back_without_errors();
    let saved = NotificationSetting::first_where(NotificationSetting::user_id.eq(viewer.id))
        .await?
        .unwrap();
    assert!(saved.teams_webhook.is_some());
    app.put("/notification-settings")
        .acting_as(&viewer)
        .from("/notifications")
        .json(json!({ "email": [], "slack": [], "teams": ["run.failed"], "forget_teams": true }))
        .await
        .assert_redirect_back_without_errors();
    let saved = NotificationSetting::first_where(NotificationSetting::user_id.eq(viewer.id))
        .await?
        .unwrap();
    assert!(saved.teams_webhook.is_none());
    assert!(saved.choices.teams.is_empty());

    // Slack and Teams addresses must be theirs, so nobody can aim Tollgate elsewhere.
    for (field, address) in [
        ("slack_webhook", "https://hooks.slack.com.evil.example/services/x"),
        ("slack_webhook", "http://hooks.slack.com/services/T/B/x"),
        ("slack_webhook", "https://127.0.0.1/services/T/B/x"),
        ("teams_webhook", "https://example.com/webhookb2/x"),
    ] {
        app.put("/notification-settings")
            .acting_as(&viewer)
            .from("/notifications")
            .json(json!({ "email": [], "slack": [], "teams": [], field: address }))
            .await
            .assert_invalid(&[field]);
    }

    // Shared channels are for chief engineers, in a browser.
    let channel = json!({
        "organization_id": organization.id,
        "kind": "slack",
        "name": "Reviews",
        "url": SHARED_SLACK,
        "events": ["run.awaiting_approval"],
    });
    for user in [&engineer, &viewer] {
        app.post("/notification-channels")
            .acting_as(user)
            .json(channel.clone())
            .await
            .assert_forbidden();
    }
    app.post("/notification-channels")
        .token(&token)
        .json(channel.clone())
        .await
        .assert_forbidden();
    for (field, value) in [
        ("url", json!("https://example.com/services/x")),
        ("url", json!("http://hooks.slack.com/services/T/B/x")),
        ("events", json!([])),
    ] {
        let mut invalid = channel.clone();
        invalid[field] = value;
        app.post("/notification-channels")
            .acting_as(&chief)
            .from("/notifications")
            .json(invalid)
            .await
            .assert_invalid(&[field]);
    }
    let mut webhook = channel.clone();
    webhook["kind"] = json!("webhook");
    webhook["url"] = json!("http://hooks.example.com/tollgate");
    webhook["secret"] = json!(SECRET);
    app.post("/notification-channels")
        .acting_as(&chief)
        .from("/notifications")
        .json(webhook)
        .await
        .assert_invalid(&["url"]);
    app.post("/notification-channels")
        .acting_as(&chief)
        .from("/notifications")
        .json(channel.clone())
        .await
        .assert_redirect_back_without_errors();
    let saved = NotificationChannel::first_where(NotificationChannel::organization_id.eq(organization.id))
        .await?
        .unwrap();
    assert_eq!(saved.hint, "hooks.slack.com …et02");

    // Everyone sees where messages go; only chief engineers can remove a channel.
    app.get("/notifications")
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .has_count("channels", 1)
        .equals("channels.0.kind", "slack");
    let path = format!("/notification-channels/{}", saved.id);
    app.delete(&path).acting_as(&engineer).await.assert_forbidden();
    app.delete(&path).token(&token).await.assert_forbidden();
    app.delete(&path)
        .acting_as(&chief)
        .from("/notifications")
        .await
        .assert_redirect();
    assert!(NotificationChannel::find(saved.id).await?.is_none());
    Ok(())
}
