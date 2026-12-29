//! Acceptance (V4): two weeks after a proposal's change merges, Tollgate asks its source
//! once whether the signal came back: the error seen again, another incident a person
//! reported on the service, the same incident or monitor firing again. The outcome is
//! stored with the proposal, journaled on its run, and shown on the metrics page.

mod common;

use app::actions::improvements;
use app::integrations::pagerduty::Opened;
use app::integrations::{Outcome, OutcomeState};
use app::models::{
    AgentRun, Improvement, ImprovementKind, ImprovementOutcome, ImprovementState, Integration, Organization, Project,
    Provider, Role, RunEvent, RunMode, RunStatus, User,
};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};

use common::datadog::{self, Datadog};
use common::pagerduty::{self, PagerDuty};
use common::sentry::{self, Sentry};
use common::{Scratch, demo_repo, member, project, signals};

fn days_ago(days: i64) -> Timestamp {
    (laravel::now() - days.days()).timestamp()
}

struct Watched {
    project: Project,
    engineer: User,
    chief: User,
}

/// A project reading Sentry, PagerDuty and Datadog, with the integrations saved.
async fn watched(scratch: &mut Scratch) -> laravel::Result<Watched> {
    let organization = Organization::factory().create().await?;
    let repo = demo_repo(scratch);
    let mut project = project(&organization, &repo, &["true"]).await?;
    update!(project {
        sentry_project: Some("demo-api".to_string()),
        pagerduty_service: Some(pagerduty::SERVICE.to_string()),
        datadog_monitor_tag: Some(datadog::TAG.to_string()),
    })
    .await?;
    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Sentry,
        settings: json!({ "url": sentry::URL, "organization": "acme" }),
        token: sentry::TOKEN,
    })
    .await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    for (provider, url, token) in [
        (Provider::Pagerduty, pagerduty::URL, pagerduty::TOKEN.to_string()),
        (
            Provider::Datadog,
            datadog::URL,
            format!("{}:{}", datadog::API_KEY, datadog::APPLICATION_KEY),
        ),
    ] {
        create!(Integration {
            organization_id: organization.id,
            provider,
            settings: json!({ "url": url }),
            token,
        })
        .await?;
    }
    let engineer = member(&organization, Role::Engineer).await?;
    Ok(Watched {
        project,
        engineer,
        chief,
    })
}

/// A started proposal of `kind` for `provider`'s `external_id`, whose run is in `status`
/// and, if `merged_days_ago` says so, delivered a change the code host merged then.
async fn started(
    watched: &Watched,
    kind: ImprovementKind,
    provider: Provider,
    external_id: &str,
    merged_days_ago: Option<i64>,
    status: RunStatus,
) -> laravel::Result<Improvement> {
    let run = create!(AgentRun {
        project_id: watched.project.id,
        requested_by_id: watched.engineer.id,
        ticket: format!("Proposal for {external_id}"),
        mode: RunMode::Build,
        status,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        improvement: Some(kind),
        outcome: merged_days_ago.map(|days| {
            Json(Outcome {
                state: OutcomeState::Merged,
                at: days_ago(days),
                head: None,
            })
        }),
    })
    .await?;
    create!(Improvement {
        project_id: watched.project.id,
        kind,
        provider,
        external_id,
        place: match provider {
            Provider::Pagerduty => Some(pagerduty::SERVICE),
            Provider::Datadog => Some(datadog::TAG),
            _ => None,
        },
        reference: external_id,
        url: "",
        title: format!("Signal {external_id}"),
        task: "The task.",
        hidden: Vec::<String>::new(),
        digest: "0".repeat(64),
        state: ImprovementState::Started,
        agent_run_id: Some(run.id),
        decided_by_id: Some(watched.engineer.id),
    })
    .await
}

/// By the time a change is two weeks old, its project may hear from somewhere else or from
/// nothing. What is asked about is where the signal came from.
#[laravel::test(app = common::app)]
async fn a_follow_up_asks_where_the_signal_came_from(_app: Application) -> laravel::Result<()> {
    use ImprovementKind::{Alert, Doc};

    let mut scratch = Scratch::new();
    let (pager, dog) = (PagerDuty::default(), Datadog::default());
    let _http = signals::fake(Sentry::default(), pager.clone(), dog.clone());
    let mut watched = watched(&mut scratch).await?;
    let delivered = RunStatus::Delivered;
    started(&watched, Alert, Provider::Pagerduty, "Q1PERSON", Some(15), delivered).await?;
    started(&watched, Doc, Provider::Datadog, "502", Some(15), delivered).await?;
    // Nobody wrote down where this one came from, which was before Tollgate did.
    let mut older = started(&watched, Alert, Provider::Pagerduty, "Q2RAISED", Some(15), delivered).await?;
    update!(older { place: None::<String> }).await?;
    update!(watched.project {
        pagerduty_service: None,
        datadog_monitor_tag: Some("service:elsewhere".to_string()),
    })
    .await?;

    let checked = improvements::follow_up().await?;
    assert_eq!(checked.followed_up, 2, "{:?}", checked.failed);
    assert_eq!(checked.failed.len(), 1);
    assert!(checked.failed[0].contains("Q2RAISED"), "{:?}", checked.failed);
    let asked = |requests: Vec<String>, place: &str| requests.iter().any(|url| url.contains(place));
    assert!(asked(pager.requested(), pagerduty::SERVICE));
    assert!(asked(dog.requested(), "checkout"));
    assert!(!asked(dog.requested(), "elsewhere"));
    Ok(())
}

async fn reload(improvement: &Improvement) -> laravel::Result<Improvement> {
    Improvement::find_or_fail(improvement.id).await
}

/// Whether `at` is within an hour of `days` ago.
fn around(at: Option<Timestamp>, days: i64) -> bool {
    at.is_some_and(|at| (at.as_second() - days_ago(days).as_second()).abs() < 3600)
}

#[laravel::test(app = common::app)]
async fn each_signal_is_followed_up_once_two_weeks_after_its_merge(app: Application) -> laravel::Result<()> {
    use ImprovementKind::{Alert, Doc, Test};
    use RunStatus::Delivered;

    let mut scratch = Scratch::new();
    let (sentry_fake, pager, dog) = (Sentry::default(), PagerDuty::default(), Datadog::default());
    let http = signals::fake(sentry_fake.clone(), pager.clone(), dog.clone());
    let watched = watched(&mut scratch).await?;

    let error_back = started(&watched, Test, Provider::Sentry, "1001", Some(15), Delivered).await?;
    let error_quiet = started(&watched, Test, Provider::Sentry, "1002", Some(15), Delivered).await?;
    let alert_quiet = started(&watched, Alert, Provider::Pagerduty, "Q1PERSON", Some(15), Delivered).await?;
    let runbook_quiet = started(&watched, Doc, Provider::Pagerduty, "Q2RAISED", Some(15), Delivered).await?;
    let monitor_back = started(&watched, Doc, Provider::Datadog, "501", Some(15), Delivered).await?;
    let monitor_quiet = started(&watched, Doc, Provider::Datadog, "502", Some(15), Delivered).await?;
    let monitor_gone = started(&watched, Doc, Provider::Datadog, "999", Some(15), Delivered).await?;
    // Merged too recently, too long ago, or not at all: not followed up.
    let recent = started(&watched, Test, Provider::Sentry, "2001", Some(5), Delivered).await?;
    let mut old = started(&watched, Test, Provider::Sentry, "2002", Some(100), Delivered).await?;
    update!(old {
        created_at: days_ago(100)
    })
    .await?;
    let unmerged = started(
        &watched,
        Test,
        Provider::Sentry,
        "2003",
        None,
        RunStatus::AwaitingApproval,
    )
    .await?;
    let closed = started(&watched, Test, Provider::Sentry, "2004", Some(15), Delivered).await?;
    let mut run = AgentRun::find_or_fail(closed.agent_run_id.unwrap()).await?;
    update!(run {
        outcome: Some(Json(Outcome {
            state: OutcomeState::Closed,
            at: days_ago(15),
            head: None,
        })),
    })
    .await?;
    // Proposals not started, even one whose run somehow merged: waiting for a person, and
    // dismissed.
    let mut waiting = started(&watched, Test, Provider::Sentry, "3001", Some(15), Delivered).await?;
    update!(waiting {
        state: ImprovementState::Proposed,
        agent_run_id: None::<u64>,
    })
    .await?;
    let mut dismissed = started(&watched, Test, Provider::Sentry, "3002", Some(15), Delivered).await?;
    update!(dismissed {
        state: ImprovementState::Dismissed
    })
    .await?;

    let checked = improvements::follow_up().await?;
    assert_eq!(checked.followed_up, 6, "{:?}", checked.failed);
    assert_eq!(checked.came_back, 2);
    assert_eq!(checked.failed.len(), 1, "{:?}", checked.failed);
    assert!(checked.failed[0].contains("999"), "{:?}", checked.failed);
    assert!(checked.failed[0].contains("Datadog"), "{:?}", checked.failed);

    let back = reload(&error_back).await?;
    assert_eq!(back.outcome, Some(ImprovementOutcome::CameBack));
    assert!(around(back.came_back_at, 3), "{:?}", back.came_back_at);
    assert!(back.followed_up_at.is_some());
    assert_eq!(back.resolve_minutes_before, None);
    for quiet in [&error_quiet, &alert_quiet, &monitor_quiet] {
        let quiet = reload(quiet).await?;
        assert_eq!(
            quiet.outcome,
            Some(ImprovementOutcome::StayedAway),
            "{}",
            quiet.reference
        );
        assert_eq!(quiet.came_back_at, None);
    }
    let runbook = reload(&runbook_quiet).await?;
    assert_eq!(runbook.outcome, Some(ImprovementOutcome::StayedAway));
    assert_eq!(runbook.resolve_minutes_before, Some(90));
    assert_eq!(runbook.resolve_minutes_after, None);
    let monitor = reload(&monitor_back).await?;
    assert_eq!(monitor.outcome, Some(ImprovementOutcome::CameBack));
    assert!(around(monitor.came_back_at, 3), "{:?}", monitor.came_back_at);
    for waiting in [&monitor_gone, &recent, &old, &unmerged, &closed, &dismissed] {
        let waiting = reload(waiting).await?;
        assert_eq!(waiting.outcome, None, "{}", waiting.reference);
        assert_eq!(waiting.followed_up_at, None, "{}", waiting.reference);
    }
    let asked = sentry_fake.requested();
    assert!(
        asked.iter().any(|url| url == "/api/0/organizations/acme/issues/1001/"),
        "{asked:?}"
    );
    assert!(
        asked.iter().all(|url| ["2001", "2002", "2003", "2004", "3001", "3002"]
            .iter()
            .all(|id| !url.contains(id))),
        "{asked:?}"
    );
    let listed = pager
        .requested()
        .into_iter()
        .find(|url| url.starts_with("/incidents?"))
        .unwrap();
    for part in [pagerduty::SERVICE, "since="] {
        assert!(listed.contains(part), "{part:?} is not in {listed}");
    }

    let run = AgentRun::find_or_fail(back.agent_run_id.unwrap()).await?;
    let event = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id))
        .order_by(RunEvent::seq.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!(event.kind, "improvement.followed_up");
    let payload: serde_json::Value = serde_json::from_str(&event.payload)?;
    assert_eq!(payload["outcome"], "came_back");
    assert_eq!(payload["provider"], "sentry");

    // Each is followed up once; the monitor that can't be found is asked again.
    let before = (sentry_fake.requested().len(), pager.requested().len());
    let again = improvements::follow_up().await?;
    assert_eq!((again.followed_up, again.failed.len()), (0, 1), "{:?}", again.failed);
    assert_eq!((sentry_fake.requested().len(), pager.requested().len()), before);

    // Later incidents on the service: a person reported one, and the integration raised
    // its incident again, resolved far faster than the first time.
    drop(http);
    let _http = signals::fake(
        Sentry::default(),
        PagerDuty {
            recurring: true,
            ..PagerDuty::default()
        },
        Datadog::default(),
    );
    let still_open = started(&watched, Doc, Provider::Pagerduty, "Q11RAISED", Some(15), Delivered).await?;
    let alert_back = started(&watched, Alert, Provider::Pagerduty, "Q5PERSON", Some(15), Delivered).await?;
    let runbook_back = started(&watched, Doc, Provider::Pagerduty, "Q6RAISED", Some(15), Delivered).await?;
    let checked = improvements::follow_up().await?;
    assert_eq!((checked.followed_up, checked.came_back), (3, 3), "{:?}", checked.failed);
    let open = reload(&still_open).await?;
    assert_eq!(open.outcome, Some(ImprovementOutcome::CameBack));
    assert!(around(open.came_back_at, 1), "{:?}", open.came_back_at);
    assert_eq!(open.resolve_minutes_before, Some(90));
    assert_eq!(open.resolve_minutes_after, None, "still open, so not resolved yet");
    let alert = reload(&alert_back).await?;
    assert_eq!(alert.outcome, Some(ImprovementOutcome::CameBack));
    assert!(around(alert.came_back_at, 4), "{:?}", alert.came_back_at);
    let runbook = reload(&runbook_back).await?;
    assert_eq!(runbook.outcome, Some(ImprovementOutcome::CameBack));
    assert!(
        around(runbook.came_back_at, 5),
        "the first incident with the same key, not one with the same title: {:?}",
        runbook.came_back_at
    );
    assert_eq!(runbook.resolve_minutes_before, Some(90));
    assert_eq!(runbook.resolve_minutes_after, Some(12));

    app.get(format!("/improvements/{}", runbook.id))
        .acting_as(&watched.engineer)
        .await
        .assert_inertia()
        .equals("improvement.outcome", "came_back")
        .equals("improvement.resolve_minutes_after", 12)
        .equals("followUpDays", 14)
        .has("mergedAt");

    let proposals = "organizations.0.metrics.proposals";
    let page = app.get("/metrics").acting_as(&watched.chief).await;
    page.assert_ok()
        .assert_inertia()
        .equals(&format!("{proposals}.after_days"), 14)
        .equals(
            &format!("{proposals}.kinds"),
            json!([
                { "kind": "test", "proposed": 7, "dismissed": 1, "started": 5, "merged": 3, "came_back": 1, "stayed_away": 1 },
                { "kind": "alert", "proposed": 2, "dismissed": 0, "started": 2, "merged": 2, "came_back": 1, "stayed_away": 1 },
                { "kind": "doc", "proposed": 6, "dismissed": 0, "started": 6, "merged": 6, "came_back": 3, "stayed_away": 2 },
            ]),
        )
        .has_count(&format!("{proposals}.came_back"), 5)
        .equals(&format!("{proposals}.came_back.0.reference"), "Q6RAISED")
        .equals(&format!("{proposals}.came_back.0.provider"), "pagerduty")
        .equals(&format!("{proposals}.came_back.0.resolve_minutes_before"), 90)
        .equals(&format!("{proposals}.came_back.0.resolve_minutes_after"), 12);

    app.command("tollgate:follow-up-proposals")
        .await
        .assert_successful()
        .assert_output_contains("Followed up 0 proposals: 0 came back, 1 could not be read.")
        .assert_error_output_contains("Datadog");
    Ok(())
}

fn incident(id: &str, key: &str, title: &str) -> Opened {
    Opened {
        id: id.to_string(),
        key: key.to_string(),
        title: title.to_string(),
        by_person: false,
        opened: Timestamp::UNIX_EPOCH,
        resolved: None,
    }
}

#[test]
fn an_incident_recurs_under_its_key_or_without_one_under_its_title() {
    let keyed = incident("Q1", "monitor-501", "Latency is high");
    assert!(keyed.recurs_as(&incident("Q2", "monitor-501", "Latency is higher")));
    assert!(!keyed.recurs_as(&incident("Q3", "monitor-502", "Latency is high")));
    assert!(
        !keyed.recurs_as(&incident("Q1", "monitor-501", "Latency is high")),
        "not itself"
    );

    let unkeyed = incident("Q4", "", "Checkout is slow");
    assert!(unkeyed.recurs_as(&incident("Q5", "other", "Checkout is slow")));
    assert!(!unkeyed.recurs_as(&incident("Q6", "", "Checkout is down")));
    let untitled = incident("Q7", "", "");
    assert!(!untitled.recurs_as(&incident("Q8", "", "")), "nothing to match on");
}
