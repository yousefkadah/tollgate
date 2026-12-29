//! Acceptance (V4): Tollgate reads the errors each project's Sentry project resolved, the
//! incidents its PagerDuty service resolved and the Datadog monitors that fired for it,
//! and proposes a regression test, an alert or a runbook for each, where the rules name
//! paths for that kind. A person reads exactly what the agent will read and starts the
//! run, which goes through the same gate on a scope narrowed to those paths.

mod common;

use std::fs;

use app::actions::{improvements, rules, runs, tokens};
use app::integrations::Connection;
use app::integrations::signals::lately;
use app::models::{
    AgentRun, CheckSpec, Improvement, ImprovementKind, ImprovementState, ImprovementsDocument, Integration,
    Organization, Project, Provider, Role, RuleDocument, RuleSet, RuleVersion, RunMode, RunStatus, Scope, User,
};
use app::workflows::RunAgent;
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::workflow;
use tollgate_core::rules::Denial;

use common::datadog::{self, Datadog};
use common::pagerduty::{self, PagerDuty};
use common::sentry::{self, Sentry};
use common::signals;
use common::{Scratch, active_rules, demo_repo, member, org_rules, project};

/// Rules that let agents change anything but CI, and give test proposals `tests/`.
fn rules_with_tests() -> RuleDocument {
    RuleDocument {
        writable: Some(vec!["**".into()]),
        protected: vec![".github/**".into()],
        improvements: Some(ImprovementsDocument {
            tests: vec!["tests/**".into()],
            ..ImprovementsDocument::default()
        }),
        checks: vec![CheckSpec {
            name: "tests".into(),
            command: vec!["sh".into(), "-c".into(), "test -f tests/add.rs".into()],
        }],
        requester_may_approve: Some(true),
        ..RuleDocument::default()
    }
}

/// Rules that give alert proposals `monitoring/` and runbooks `docs/runbooks/`.
fn rules_for_on_call() -> RuleDocument {
    RuleDocument {
        improvements: Some(ImprovementsDocument {
            alerts: vec!["monitoring/**".into()],
            docs: vec!["docs/runbooks/**".into()],
            ..ImprovementsDocument::default()
        }),
        ..rules_with_tests()
    }
}

struct Watched {
    organization: Organization,
    project: Project,
    engineer: User,
}

/// An organization with a Sentry integration and a project reading `demo-api`.
async fn watched(scratch: &mut Scratch, rules: RuleDocument, sentry_project: &str) -> laravel::Result<Watched> {
    let organization = Organization::factory().create().await?;
    active_rules(&organization, rules).await?;
    let repo = demo_repo(scratch);
    let mut project = project(&organization, &repo, &["true"]).await?;
    update!(project {
        sentry_project: Some(sentry_project.to_string()),
    })
    .await?;
    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Sentry,
        settings: json!({ "url": sentry::URL, "organization": "acme" }),
        token: sentry::TOKEN,
    })
    .await?;
    let engineer = member(&organization, Role::Engineer).await?;
    Ok(Watched {
        organization,
        project,
        engineer,
    })
}

/// An organization whose project reads PagerDuty service `PCHECKOUT` and the Datadog
/// monitors tagged `service:checkout`, with both connected.
async fn on_call(scratch: &mut Scratch, rules: RuleDocument) -> laravel::Result<Watched> {
    let organization = Organization::factory().create().await?;
    active_rules(&organization, rules).await?;
    let repo = demo_repo(scratch);
    let mut project = project(&organization, &repo, &["true"]).await?;
    update!(project {
        pagerduty_service: Some(pagerduty::SERVICE.to_string()),
        datadog_monitor_tag: Some(datadog::TAG.to_string()),
    })
    .await?;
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
        organization,
        project,
        engineer,
    })
}

async fn proposals(project: &Project) -> laravel::Result<Vec<Improvement>> {
    Improvement::query()
        .filter(Improvement::project_id.eq(project.id))
        .order_by(Improvement::reference.asc())
        .get()
        .await
}

async fn start(
    app: &Application,
    user: &User,
    proposal: &Improvement,
    digest: &str,
    acknowledge: bool,
) -> TestResponse {
    app.post(format!("/improvements/{}/run", proposal.id))
        .acting_as(user)
        .form([
            ("agent", "command"),
            ("digest", digest),
            ("acknowledge_hidden", if acknowledge { "1" } else { "0" }),
        ])
        .await
}

#[laravel::test(app = common::app)]
async fn resolved_errors_become_proposals_once_and_only_where_the_rules_ask_for_them(
    _app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = Sentry::default();
    let _http = sentry::fake(fixture.clone());
    let fixture_project = watched(&mut scratch, rules_with_tests(), "demo-api").await?;
    let unasked = watched(&mut scratch, org_rules(), "other-api").await?;
    let watched = fixture_project;
    // The same organization's project with no Sentry project, and another organization
    // whose rules give tests no paths: neither is read.
    let repo = demo_repo(&mut scratch);
    create!(Project {
        organization_id: watched.organization.id,
        name: "quiet",
        code_host: app::models::CodeHost::Local,
        repo: repo.display().to_string(),
        default_branch: "main",
        data_class: "internal",
        image: common::IMAGE,
        agent_command: vec!["true".to_string()],
    })
    .await?;

    let collected = improvements::collect().await?;
    assert_eq!(collected.proposed, 2, "{:?}", collected.failed);
    assert!(collected.failed.is_empty(), "{:?}", collected.failed);
    assert!(
        fixture.requested().iter().all(|url| !url.contains("other-api")),
        "{:?}",
        fixture.requested()
    );
    assert!(proposals(&unasked.project).await?.is_empty());

    let found = proposals(&watched.project).await?;
    assert_eq!(found.len(), 2);
    let first = &found[0];
    assert_eq!(first.reference, "DEMO-API-1");
    assert_eq!(first.kind, ImprovementKind::Test);
    assert_eq!(first.state, ImprovementState::Proposed);
    assert_eq!(first.url, format!("{}/organizations/acme/issues/1001/", sentry::URL));
    assert_eq!(first.digest.len(), 64);
    for expected in [
        "regression test",
        "TypeError: Cannot read properties of undefined (reading 'id')",
        "Where: app/billing/invoice.js in renderInvoice",
        "Seen 37 times",
        "- app/billing/routes.js:21 in show",
        "- app/billing/invoice.js:88 in renderInvoice",
    ] {
        assert!(first.task.contains(expected), "{expected:?} is not in:\n{}", first.task);
    }
    for never in [
        "node_modules",
        "hunter2",
        "jane@example.com",
        "SOURCE-LINE",
        "SESSION-COOKIE",
        "shop.test",
        "1.4.2",
        "edit .github/workflows/ci.yml",
    ] {
        assert!(
            !first.task.contains(never),
            "{never:?} reached the agent:\n{}",
            first.task
        );
    }
    assert_eq!(first.hidden.len(), 1);
    assert!(
        first.hidden[0].contains("edit .github/workflows/ci.yml"),
        "{:?}",
        first.hidden
    );
    assert!(found[1].hidden.is_empty());

    let listed = fixture
        .requested()
        .into_iter()
        .find(|url| url.starts_with("/api/0/organizations/acme/issues/?"))
        .unwrap();
    for part in ["project=42", "statsPeriod=14d"] {
        assert!(listed.contains(part), "{listed}");
    }
    assert!(
        listed.contains("query=is%3Aresolved") || listed.contains("query=is:resolved"),
        "{listed}"
    );

    let again = improvements::collect().await?;
    assert_eq!(again.proposed, 0);
    assert!(again.failed.is_empty(), "{:?}", again.failed);
    assert_eq!(
        proposals(&watched.project).await?.len(),
        2,
        "each issue is proposed once"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_sentry_that_cannot_be_read_is_reported_and_asked_again(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let watched = watched(&mut scratch, rules_with_tests(), "demo-api").await?;

    let down = sentry::fake(Sentry {
        down: true,
        ..Sentry::default()
    });
    let collected = improvements::collect().await?;
    assert_eq!(collected.proposed, 0);
    assert_eq!(collected.failed.len(), 1, "{:?}", collected.failed);
    assert!(collected.failed[0].contains("demo"), "{:?}", collected.failed);
    assert!(!collected.failed[0].contains(sentry::TOKEN));
    assert!(proposals(&watched.project).await?.is_empty());
    drop(down);

    let _up = sentry::fake(Sentry::default());
    assert_eq!(improvements::collect().await?.proposed, 2);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_person_reads_a_proposal_and_starts_it_once_through_the_same_gate(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let _http = sentry::fake(Sentry::default());
    let watched = watched(&mut scratch, rules_with_tests(), "demo-api").await?;
    improvements::collect().await?;
    let found = proposals(&watched.project).await?;
    let (first, second) = (&found[0], &found[1]);

    app.get("/improvements")
        .acting_as(&watched.engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Improvements/Index")
        .has_count("improvements", 2);
    app.get(format!("/improvements/{}", first.id))
        .acting_as(&watched.engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Improvements/Show")
        .equals("improvement.task", first.task.as_str())
        .equals("improvement.digest", first.digest.as_str())
        .has_count("improvement.hidden", 1)
        .equals("paths", json!([{ "level": "org", "paths": ["tests/**"] }]))
        .equals("canStart", true);

    let outsider = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    app.get(format!("/improvements/{}", first.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    let viewer = member(&watched.organization, Role::Viewer).await?;
    start(&app, &viewer, first, &first.digest, true)
        .await
        .assert_forbidden();
    let (_, token) = tokens::issue(&watched.engineer, "ci", vec![Scope::SubmitRuns], 30).await?;
    app.post(format!("/improvements/{}/run", first.id))
        .token(&token)
        .form([
            ("agent", "command"),
            ("digest", first.digest.as_str()),
            ("acknowledge_hidden", "1"),
        ])
        .await
        .assert_forbidden();

    let workflows = workflow::fake();
    start(&app, &watched.engineer, first, "the digest of something else", true)
        .await
        .assert_invalid(&["digest"]);
    start(&app, &watched.engineer, first, &first.digest, false)
        .await
        .assert_invalid(&["acknowledge_hidden"]);
    assert_eq!(AgentRun::query().count().await?, 0);

    start(&app, &watched.engineer, first, &first.digest, true)
        .await
        .assert_redirect();
    common::launched().await?;
    workflows.assert_started::<RunAgent>();
    let run = AgentRun::first_where(AgentRun::project_id.eq(watched.project.id))
        .await?
        .unwrap();
    assert_eq!(run.mode, RunMode::Build);
    assert_eq!(run.improvement, Some(ImprovementKind::Test));
    assert_eq!(run.ticket, first.task);
    assert_eq!(run.requested_by_id, watched.engineer.id);
    let source = run.ticket_source.as_ref().unwrap();
    assert_eq!(source.provider, Provider::Sentry);
    assert_eq!(source.reference, "DEMO-API-1");
    assert_eq!(source.url, first.url);
    assert_eq!(source.digest, first.digest);
    assert_eq!(source.hidden, first.hidden.0);

    let submitted = app::models::RunEvent::query()
        .filter(app::models::RunEvent::agent_run_id.eq(run.id) & app::models::RunEvent::kind.eq("run.submitted"))
        .first()
        .await?
        .unwrap();
    let payload: serde_json::Value = serde_json::from_str(&submitted.payload)?;
    assert_eq!(payload["improvement"], "test");
    assert_eq!(payload["ticket"]["digest"], first.digest.as_str());

    let started = Improvement::find_or_fail(first.id).await?;
    assert_eq!(started.state, ImprovementState::Started);
    assert_eq!(started.agent_run_id, Some(run.id));
    assert_eq!(started.decided_by_id, Some(watched.engineer.id));
    start(&app, &watched.engineer, first, &first.digest, true)
        .await
        .assert_status(409);
    assert_eq!(AgentRun::query().count().await?, 1, "a proposal starts once");

    // The run's scope is the rules' narrowed to the test paths, and the gate enforces it.
    let scope = rules::for_run(&run).await?.scope;
    assert_eq!(scope.denial("tests/regression.rs"), None);
    assert_eq!(
        scope.denial("src/lib.rs"),
        Some(Denial::NotWritable {
            level: "org for test proposals".into()
        })
    );
    runs::seal(run.id).await?;
    let work = runs::prepare_work_tree(&AgentRun::find_or_fail(run.id).await?).await?;
    fs::write(work.join("tests/regression.rs"), "assert_eq!(add(2, 2), 4);\n").unwrap();
    fs::write(work.join("src/lib.rs"), "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").unwrap();
    assert!(!runs::inspect(run.id).await?);
    let rejected = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(rejected.status, RunStatus::Rejected);
    assert!(
        rejected.failure.as_deref().is_some_and(
            |failure| failure.contains("src/lib.rs is outside the writable paths set by org for test proposals")
        ),
        "{:?}",
        rejected.failure
    );

    start(&app, &watched.engineer, second, &second.digest, false)
        .await
        .assert_redirect();
    let other = AgentRun::find_or_fail(Improvement::find_or_fail(second.id).await?.agent_run_id.unwrap()).await?;
    runs::seal(other.id).await?;
    let work = runs::prepare_work_tree(&AgentRun::find_or_fail(other.id).await?).await?;
    fs::write(work.join("tests/regression.rs"), "assert_eq!(add(2, 2), 4);\n").unwrap();
    assert!(
        runs::inspect(other.id).await?,
        "a change to the test paths alone passes"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_dismissed_proposal_cannot_be_started(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let _http = sentry::fake(Sentry::default());
    let watched = watched(&mut scratch, rules_with_tests(), "demo-api").await?;
    improvements::collect().await?;
    let first = proposals(&watched.project).await?.remove(0);

    let viewer = member(&watched.organization, Role::Viewer).await?;
    app.post(format!("/improvements/{}/dismissal", first.id))
        .acting_as(&viewer)
        .await
        .assert_forbidden();
    app.post(format!("/improvements/{}/dismissal", first.id))
        .acting_as(&watched.engineer)
        .await
        .assert_redirect();
    let dismissed = Improvement::find_or_fail(first.id).await?;
    assert_eq!(dismissed.state, ImprovementState::Dismissed);
    assert_eq!(dismissed.decided_by_id, Some(watched.engineer.id));

    let _workflows = workflow::fake();
    start(&app, &watched.engineer, &first, &first.digest, true)
        .await
        .assert_status(409);
    assert_eq!(AgentRun::query().count().await?, 0);
    app.get(format!("/improvements/{}", first.id))
        .acting_as(&watched.engineer)
        .await
        .assert_inertia()
        .equals("improvement.state", "dismissed")
        .equals("canStart", false);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn incidents_and_monitors_become_alerts_and_runbooks_once_where_the_rules_give_their_kind_paths(
    _app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (pager, dog) = (PagerDuty::default(), Datadog::default());
    let _http = signals::fake(Sentry::default(), pager.clone(), dog.clone());
    let watched = on_call(&mut scratch, rules_for_on_call()).await?;
    let runbooks_only = on_call(
        &mut scratch,
        RuleDocument {
            improvements: Some(ImprovementsDocument {
                docs: vec!["docs/**".into()],
                ..ImprovementsDocument::default()
            }),
            ..rules_with_tests()
        },
    )
    .await?;
    let tests_only = on_call(&mut scratch, rules_with_tests()).await?;

    let collected = improvements::collect().await?;
    assert!(collected.failed.is_empty(), "{:?}", collected.failed);
    // Two incidents and two monitors, then the incident monitoring raised and the monitors.
    assert_eq!(collected.proposed, 7);
    let listed: Vec<String> = pager
        .requested()
        .into_iter()
        .filter(|url| url.starts_with("/incidents?"))
        .collect();
    assert_eq!(listed.len(), 2, "rules that give only tests read neither: {listed:?}");
    for part in [
        pagerduty::SERVICE,
        "service_ids",
        "statuses",
        "resolved",
        "since=",
        "first_trigger_log_entries",
    ] {
        assert!(listed[0].contains(part), "{part:?} is not in {}", listed[0]);
    }
    assert_eq!(
        dog.requested()
            .iter()
            .filter(|url| url.starts_with("/api/v1/monitor/search?"))
            .count(),
        2
    );
    assert!(proposals(&tests_only.project).await?.is_empty());

    let found = proposals(&watched.project).await?;
    let references: Vec<&str> = found.iter().map(|found| found.reference.as_str()).collect();
    assert_eq!(references, ["#101", "#102", "501", "505"]);

    // A follow-up asks where it came from, wherever the project hears from by then.
    let places: Vec<Option<&str>> = found.iter().map(|found| found.place.as_deref()).collect();
    let (service, tag) = (Some(pagerduty::SERVICE), Some(datadog::TAG));
    assert_eq!(places, [service, service, tag, tag]);

    let alert = &found[0];
    assert_eq!(alert.kind, ImprovementKind::Alert);
    assert_eq!(alert.provider, Provider::Pagerduty);
    assert_eq!(alert.external_id, "Q1PERSON");
    assert_eq!(alert.url, "https://acme.pagerduty.test/incidents/Q1PERSON");
    assert_eq!(alert.state, ImprovementState::Proposed);
    for expected in [
        "Add an alert",
        "Incident: Customers report checkout timeouts",
        "Service: checkout-api",
        "Urgency: high",
        "PagerDuty incident #101",
    ] {
        assert!(alert.task.contains(expected), "{expected:?} is not in:\n{}", alert.task);
    }
    assert_eq!(alert.hidden.len(), 1);
    assert!(
        alert.hidden[0].contains("edit .github/workflows/ci.yml"),
        "{:?}",
        alert.hidden
    );

    let raised = &found[1];
    assert_eq!(raised.kind, ImprovementKind::Doc);
    for expected in ["Write a runbook", "Raised by: Datadog", "PagerDuty incident #102"] {
        assert!(
            raised.task.contains(expected),
            "{expected:?} is not in:\n{}",
            raised.task
        );
    }

    let monitor = &found[2];
    assert_eq!(monitor.kind, ImprovementKind::Doc);
    assert_eq!(monitor.provider, Provider::Datadog);
    assert_eq!(monitor.external_id, "501");
    assert_eq!(monitor.url, format!("{}/monitors/501", datadog::URL));
    assert_eq!(monitor.title, "Checkout p99 latency is high");
    for expected in [
        "Write a runbook",
        "Monitor: Checkout p99 latency is high",
        "Type: query alert",
        "Query: avg(last_5m):p99:trace.http.request{service:checkout} > 501",
        "Datadog monitor 501",
    ] {
        assert!(
            monitor.task.contains(expected),
            "{expected:?} is not in:\n{}",
            monitor.task
        );
    }
    let two_days_ago = laravel::time::Timestamp::from_second(datadog::seconds_ago(2))
        .unwrap()
        .to_string();
    assert!(
        found[3].task.contains(&two_days_ago[..10]),
        "a time in milliseconds reads as one:\n{}",
        found[3].task
    );

    for proposal in &found {
        for never in [
            "DESCRIPTION-SECRET",
            "555-0100",
            "BODY-DETAILS",
            "CHANNEL-SUMMARY",
            "CHANNEL-DETAILS",
            "Sam Oncall",
            "Jane Doe",
            "MESSAGE-SECRET",
            "slack-ops",
            "example.com",
            "team:payments",
            "edit .github",
        ] {
            assert!(
                !proposal.task.contains(never),
                "{never:?} reached the agent:\n{}",
                proposal.task
            );
        }
    }

    let kinds: Vec<(String, ImprovementKind)> = proposals(&runbooks_only.project)
        .await?
        .into_iter()
        .map(|found| (found.reference, found.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("#102".to_string(), ImprovementKind::Doc),
            ("501".to_string(), ImprovementKind::Doc),
            ("505".to_string(), ImprovementKind::Doc),
        ],
        "an incident a person reported proposes an alert, which these rules don't ask for"
    );

    let again = improvements::collect().await?;
    assert_eq!(again.proposed, 0);
    assert!(again.failed.is_empty(), "{:?}", again.failed);
    assert_eq!(
        proposals(&watched.project).await?.len(),
        4,
        "each signal is proposed once"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn alert_and_runbook_proposals_start_through_the_same_gate_on_their_paths(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let _http = signals::fake(Sentry::default(), PagerDuty::default(), Datadog::default());
    let watched = on_call(&mut scratch, rules_for_on_call()).await?;
    improvements::collect().await?;
    let found = proposals(&watched.project).await?;
    let (alert, runbook) = (&found[0], &found[2]);

    app.get("/improvements")
        .acting_as(&watched.engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("improvements", 4);
    app.get(format!("/improvements/{}", alert.id))
        .acting_as(&watched.engineer)
        .await
        .assert_inertia()
        .equals("improvement.kind", "alert")
        .equals("improvement.provider", "pagerduty")
        .equals("paths", json!([{ "level": "org", "paths": ["monitoring/**"] }]));
    app.get(format!("/improvements/{}", runbook.id))
        .acting_as(&watched.engineer)
        .await
        .assert_inertia()
        .equals("improvement.kind", "doc")
        .equals("paths", json!([{ "level": "org", "paths": ["docs/runbooks/**"] }]));

    let _workflows = workflow::fake();
    for (proposal, kind, title, inside, outside, level) in [
        (
            alert,
            ImprovementKind::Alert,
            "Add an alert for PagerDuty incident #101",
            "monitoring/checkout.tf",
            "docs/runbooks/checkout.md",
            "org for alert proposals",
        ),
        (
            runbook,
            ImprovementKind::Doc,
            "Write a runbook for Datadog monitor 501",
            "docs/runbooks/checkout.md",
            "monitoring/checkout.tf",
            "org for doc proposals",
        ),
    ] {
        start(&app, &watched.engineer, proposal, &proposal.digest, true)
            .await
            .assert_redirect();
        let started = Improvement::find_or_fail(proposal.id).await?;
        assert_eq!(started.state, ImprovementState::Started);
        let run = AgentRun::find_or_fail(started.agent_run_id.unwrap()).await?;
        assert_eq!(run.improvement, Some(kind));
        assert_eq!(run.ticket, proposal.task);
        let source = run.ticket_source.as_ref().unwrap();
        assert_eq!(source.provider, proposal.provider);
        assert_eq!(source.reference, proposal.reference);
        assert_eq!(source.title, title);
        assert_eq!(source.digest, proposal.digest);

        let scope = rules::for_run(&run).await?.scope;
        assert_eq!(scope.denial(inside), None);
        for path in [outside, "src/lib.rs"] {
            assert_eq!(
                scope.denial(path),
                Some(Denial::NotWritable { level: level.into() }),
                "{path}"
            );
        }
        assert!(matches!(
            scope.denial(".github/workflows/ci.yml"),
            Some(Denial::Protected { .. })
        ));
    }
    Ok(())
}

/// A run for one would do its work and then be refused for all of it. What is in the way is said
/// before anybody waits for that.
#[laravel::test(app = common::app)]
async fn a_proposal_no_run_could_write_is_not_started(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let _http = sentry::fake(Sentry::default());
    let rules = RuleDocument {
        protected: vec!["tests/**".into()],
        ..rules_with_tests()
    };
    let watched = watched(&mut scratch, rules, "demo-api").await?;
    assert_eq!(improvements::collect().await?.proposed, 2);
    let first = proposals(&watched.project).await?.remove(0);

    let says = "A regression test would go to tests/**, which “Organization rules” protects.";
    let set = RuleSet::first_where(RuleSet::organization_id.eq(watched.organization.id))
        .await?
        .unwrap();
    let chief = member(&watched.organization, Role::ChiefEngineer).await?;
    let viewer = member(&watched.organization, Role::Viewer).await?;
    // Only whoever may change the rules is led to them.
    for (person, rule_set, dismisses) in [
        (&chief, json!(set.id), true),
        (&watched.engineer, json!(null), true),
        (&viewer, json!(null), false),
    ] {
        app.get(format!("/improvements/{}", first.id))
            .acting_as(person)
            .await
            .assert_inertia()
            .equals("blocked.says", says)
            .equals("blocked.tests_only", true)
            .equals("blocked.rule_set", rule_set)
            .equals("canStart", false)
            .equals("canDismiss", dismisses);
    }

    let _workflows = workflow::fake();
    start(&app, &watched.engineer, &first, &first.digest, true)
        .await
        .assert_invalid_messages(&[("agent", says)]);
    assert_eq!(AgentRun::query().count().await?, 0);
    // It waits for whoever changes them, and then it starts.
    let mut version = RuleVersion::first_where(RuleVersion::rule_set_id.eq(set.id))
        .await?
        .unwrap();
    let opened = rules_with_tests();
    update!(version {
        fingerprint: opened.fingerprint(),
        document: opened,
    })
    .await?;
    app.get(format!("/improvements/{}", first.id))
        .acting_as(&watched.engineer)
        .await
        .assert_inertia()
        .equals("blocked", json!(null))
        .equals("canStart", true)
        .equals("canDismiss", true);
    start(&app, &watched.engineer, &first, &first.digest, true)
        .await
        .assert_redirect();
    assert_eq!(AgentRun::query().count().await?, 1);
    Ok(())
}

/// Whoever may say what a project hears from is led to its page while nothing is proposed.
/// Somebody can do that in one organization and only look at another.
#[laravel::test]
async fn an_empty_list_leads_only_whoever_may_change_that(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (ours, theirs) = (
        Organization::factory().create().await?,
        Organization::factory().create().await?,
    );
    let chief = member(&ours, Role::ChiefEngineer).await?;
    create!(app::models::Membership {
        organization_id: theirs.id,
        user_id: chief.id,
        role: Role::Viewer,
    })
    .await?;
    let repo = demo_repo(&mut scratch);
    let own = project(&ours, &repo, &["true"]).await?;
    let other = project(&theirs, &repo, &["true"]).await?;
    let engineer = member(&ours, Role::Engineer).await?;
    for (person, address, leads) in [
        (&chief, format!("/improvements?project={}", own.id), true),
        (&chief, format!("/improvements?project={}", other.id), false),
        (&chief, "/improvements?project=all".to_string(), true),
        (&engineer, "/improvements".to_string(), false),
    ] {
        app.get(&address)
            .acting_as(person)
            .await
            .assert_inertia()
            .has_count("improvements", 0)
            .equals("mayChoose", leads);
    }
    Ok(())
}

/// A service can have more monitors than Datadog shows at once.
#[laravel::test(app = common::app)]
async fn monitors_are_read_page_by_page(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let watched = on_call(&mut scratch, rules_for_on_call()).await?;
    let dog = Datadog {
        more_pages: 1,
        ..Datadog::default()
    };
    let http = signals::fake(Sentry::default(), PagerDuty::default(), dog.clone());
    let collected = improvements::collect().await?;
    assert!(collected.failed.is_empty(), "{:?}", collected.failed);
    let monitors: Vec<String> = proposals(&watched.project)
        .await?
        .into_iter()
        .filter(|found| found.provider == Provider::Datadog)
        .map(|found| found.reference)
        .collect();
    assert_eq!(monitors, ["501", "505", "506"]);
    assert_eq!(dog.requested().len(), 2);
    drop(http);

    // Nobody takes ten pages for all there is.
    let endless = Datadog {
        more_pages: 10,
        ..Datadog::default()
    };
    let _http = signals::fake(Sentry::default(), PagerDuty::default(), endless.clone());
    let connection = Connection::for_organization(watched.organization.id, Provider::Datadog).await?;
    assert_eq!(
        lately(&connection, datadog::TAG).await?,
        "It has at least 11 monitors that fired in the last 14 days and recovered."
    );
    assert_eq!(endless.requested().len(), 10);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_source_that_cannot_be_read_does_not_stop_the_others(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let rules = RuleDocument {
        improvements: Some(ImprovementsDocument {
            tests: vec!["tests/**".into()],
            ..rules_for_on_call().improvements.unwrap()
        }),
        ..rules_with_tests()
    };
    let mut watched = on_call(&mut scratch, rules).await?;
    update!(watched.project {
        sentry_project: Some("demo-api".to_string()),
    })
    .await?;
    create!(Integration {
        organization_id: watched.organization.id,
        provider: Provider::Sentry,
        settings: json!({ "url": sentry::URL, "organization": "acme" }),
        token: sentry::TOKEN,
    })
    .await?;

    let down = signals::fake(
        Sentry {
            down: true,
            ..Sentry::default()
        },
        PagerDuty::default(),
        Datadog::default(),
    );
    let collected = improvements::collect().await?;
    assert_eq!(collected.proposed, 4, "{:?}", collected.failed);
    assert_eq!(collected.failed.len(), 1, "{:?}", collected.failed);
    assert!(collected.failed[0].contains("demo"), "{:?}", collected.failed);
    assert!(collected.failed[0].contains("Sentry"), "{:?}", collected.failed);
    drop(down);

    let _down = signals::fake(
        Sentry::default(),
        PagerDuty {
            down: true,
            ..PagerDuty::default()
        },
        Datadog {
            down: true,
            ..Datadog::default()
        },
    );
    let collected = improvements::collect().await?;
    assert_eq!(collected.proposed, 2, "Sentry's two errors: {:?}", collected.failed);
    assert_eq!(collected.failed.len(), 2, "{:?}", collected.failed);
    for failure in &collected.failed {
        for secret in [
            sentry::TOKEN,
            pagerduty::TOKEN,
            datadog::API_KEY,
            datadog::APPLICATION_KEY,
        ] {
            assert!(!failure.contains(secret), "{failure}");
        }
    }
    assert!(collected.failed.iter().any(|failure| failure.contains("PagerDuty")));
    assert!(collected.failed.iter().any(|failure| failure.contains("Datadog")));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn pagerduty_and_datadog_integrations_keep_their_keys_encrypted(app: Application) -> laravel::Result<()> {
    let monitors = json!({ "monitors": [], "metadata": { "total_count": 5 } });
    let _http = client::fake()
        .with("api.datadog.test/*", monitors.clone())
        .with("api.datadoghq.eu/*", monitors)
        .with("api.pagerduty.com/*", json!({ "services": [], "more": false }))
        .prevent_stray_requests();
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let organization_id = organization.id.to_string();
    let save = |fields: Vec<(&'static str, &'static str)>| {
        let mut form = vec![("organization_id", organization_id.clone())];
        form.extend(fields.into_iter().map(|(key, value)| (key, value.to_string())));
        app.post("/integrations")
            .acting_as(&chief)
            .from("/integrations")
            .form(form)
    };

    save(vec![
        ("provider", "datadog"),
        ("url", datadog::URL),
        ("token", datadog::API_KEY),
    ])
    .await
    .assert_redirect_back_with_errors(&["application_key"]);
    save(vec![
        ("provider", "datadog"),
        ("url", datadog::URL),
        ("token", datadog::API_KEY),
        ("application_key", "not a key"),
    ])
    .await
    .assert_redirect_back_with_errors(&["application_key"]);
    assert_eq!(
        Integration::query()
            .filter(Integration::organization_id.eq(organization.id))
            .count()
            .await?,
        0
    );

    save(vec![
        ("provider", "datadog"),
        ("url", datadog::URL),
        ("token", datadog::API_KEY),
        ("application_key", datadog::APPLICATION_KEY),
    ])
    .await
    .assert_redirect_back_without_errors();
    save(vec![
        ("provider", "pagerduty"),
        ("url", ""),
        ("token", pagerduty::TOKEN),
    ])
    .await
    .assert_redirect_back_without_errors();

    let connection = Connection::for_organization(organization.id, Provider::Datadog).await?;
    assert_eq!(connection.web_url, datadog::URL);
    assert_eq!(connection.api_url, datadog::API);
    let connection = Connection::for_organization(organization.id, Provider::Pagerduty).await?;
    assert_eq!(connection.api_url, "https://api.pagerduty.com");

    // Saving again without keys keeps the stored ones.
    save(vec![("provider", "datadog"), ("url", "https://app.datadoghq.eu")])
        .await
        .assert_redirect_back_without_errors();
    let connection = Connection::for_organization(organization.id, Provider::Datadog).await?;
    assert_eq!(connection.api_url, "https://api.datadoghq.eu");
    let stored = Integration::first_where(
        Integration::organization_id.eq(organization.id) & Integration::provider.eq(Provider::Datadog),
    )
    .await?
    .unwrap();
    assert!(stored.token.is_some());

    let page = app.get("/integrations").acting_as(&chief).await;
    let body = page.text();
    for secret in [datadog::API_KEY, datadog::APPLICATION_KEY, pagerduty::TOKEN] {
        assert!(!body.contains(secret), "the settings page shows a key");
    }
    Ok(())
}

#[laravel::test]
async fn rules_must_give_every_kind_of_proposal_they_name_paths(_app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let version = active_rules(&organization, rules_with_tests()).await?;
    let set = RuleSet::find_or_fail(version.rule_set_id).await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;

    let outside = || vec!["../elsewhere/**".to_string()];
    for (improvements, reason) in [
        (ImprovementsDocument::default(), "at least one path"),
        (
            ImprovementsDocument {
                tests: outside(),
                ..ImprovementsDocument::default()
            },
            "not valid",
        ),
        (
            ImprovementsDocument {
                tests: vec!["tests/**".into()],
                alerts: outside(),
                ..ImprovementsDocument::default()
            },
            "not valid",
        ),
        (
            ImprovementsDocument {
                docs: outside(),
                ..ImprovementsDocument::default()
            },
            "not valid",
        ),
    ] {
        let document = RuleDocument {
            improvements: Some(improvements),
            ..rules_with_tests()
        };
        let refused = rules::propose(&set, &chief, document, false).await.unwrap_err();
        assert!(refused.to_string().contains(reason), "{refused}");
    }
    let alerts_only = RuleDocument {
        improvements: Some(ImprovementsDocument {
            alerts: vec!["monitoring/**".into()],
            ..ImprovementsDocument::default()
        }),
        ..rules_with_tests()
    };
    rules::propose(&set, &chief, alerts_only, false).await?;
    assert!(
        !serde_json::to_string(&RuleDocument::default())?.contains("improvements"),
        "rules without improvements keep their fingerprints"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_signals_command_names_each_source_and_stops_reading_those_left_out(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let watched = watched(&mut scratch, rules_with_tests(), "demo-api").await?;
    let command = |flags: &str| {
        format!(
            "tollgate:signals {} {} {flags}",
            watched.organization.slug, watched.project.name
        )
    };
    let reload = || Project::find_or_fail(watched.project.id);

    for refused in [
        "--pagerduty pt4khlk",
        "--datadog Service:API",
        "--datadog \"service api\"",
    ] {
        app.command(&command(refused)).await.assert_failed();
        assert_eq!(reload().await?.sentry_project.as_deref(), Some("demo-api"), "{refused}");
    }

    app.command(&command("--sentry demo-api --pagerduty PT4KHLK --datadog service:api"))
        .await
        .assert_successful()
        .assert_error_output_contains("the incidents PagerDuty service PT4KHLK resolved")
        .assert_error_output_contains("the Datadog monitors tagged service:api");
    let mut project = reload().await?;
    assert_eq!(project.pagerduty_service.as_deref(), Some("PT4KHLK"));
    assert_eq!(project.datadog_monitor_tag.as_deref(), Some("service:api"));

    // What people call that service is known from the page, and says nothing about another.
    update!(project {
        pagerduty_service_name: Some("Checkout".to_string())
    })
    .await?;
    for (service, name) in [("PT4KHLK", Some("Checkout")), ("PELSEWHERE", None)] {
        app.command(&command(&format!("--pagerduty {service}")))
            .await
            .assert_successful();
        assert_eq!(reload().await?.pagerduty_service_name.as_deref(), name, "{service}");
    }

    app.command(&command("--datadog service:api")).await.assert_successful();
    let project = reload().await?;
    assert_eq!(project.sentry_project, None);
    assert_eq!(project.pagerduty_service, None);
    assert_eq!(project.datadog_monitor_tag.as_deref(), Some("service:api"));

    app.command(&command(""))
        .await
        .assert_successful()
        .assert_error_output_contains("no longer reads production signals");
    assert_eq!(reload().await?.datadog_monitor_tag, None);
    Ok(())
}
