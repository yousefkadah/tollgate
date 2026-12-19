//! Acceptance (V4): Tollgate reads the errors each project's Sentry project resolved and
//! proposes a regression test for each, where the rules name paths for tests. A person
//! reads exactly what the agent will read and starts the run, which goes through the
//! same gate on a scope narrowed to those paths.

mod common;

use std::fs;

use app::actions::{improvements, rules, runs, tokens};
use app::models::{
    AgentRun, CheckSpec, Improvement, ImprovementKind, ImprovementState, ImprovementsDocument, Integration,
    Organization, Project, Provider, Role, RuleDocument, RunMode, RunStatus, Scope, User,
};
use app::workflows::RunAgent;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::workflow;
use tollgate_core::rules::Denial;

use common::sentry::{self, Sentry};
use common::{Scratch, active_rules, demo_repo, member, org_rules, project};

/// Rules that let agents change anything but CI, and give test proposals `tests/`.
fn rules_with_tests() -> RuleDocument {
    RuleDocument {
        writable: Some(vec!["**".into()]),
        protected: vec![".github/**".into()],
        improvements: Some(ImprovementsDocument {
            tests: vec!["tests/**".into()],
        }),
        checks: vec![CheckSpec {
            name: "tests".into(),
            command: vec!["sh".into(), "-c".into(), "test -f tests/add.rs".into()],
        }],
        requester_may_approve: Some(true),
        ..RuleDocument::default()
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
    let (_, token) = tokens::issue(&watched.engineer, "ci", vec![Scope::SubmitRuns]).await?;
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

#[laravel::test]
async fn rules_must_give_test_proposals_paths(_app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let version = active_rules(&organization, rules_with_tests()).await?;
    let set = app::models::RuleSet::find_or_fail(version.rule_set_id).await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;

    for (tests, reason) in [
        (vec![], "at least one path"),
        (vec!["../elsewhere/**".to_string()], "not valid"),
    ] {
        let document = RuleDocument {
            improvements: Some(ImprovementsDocument { tests }),
            ..rules_with_tests()
        };
        let refused = rules::propose(&set, &chief, document, false).await.unwrap_err();
        assert!(refused.to_string().contains(reason), "{refused}");
    }
    assert!(
        !serde_json::to_string(&RuleDocument::default())?.contains("improvements"),
        "rules without improvements keep their fingerprints"
    );
    Ok(())
}
