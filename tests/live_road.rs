//! The road on the dashboard has to be of use: it says where each run is and how long that
//! usually takes, why a run was turned back, and lets the person try that task again.

mod common;

use app::actions::journal;
use app::integrations::TicketSource;
use app::models::{AgentRun, Organization, Project, Provider, Role, RunEvent, RunMode, RunStatus, User};
use app::support::artifacts::{StoredChange, StoredChangeKind};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use common::{Scratch, active_rules, demo_repo, member, org_rules, project, unique_dir};

async fn run(project: &Project, person: &User, status: RunStatus, ticket: &str) -> laravel::Result<AgentRun> {
    create!(AgentRun {
        project_id: project.id,
        requested_by_id: person.id,
        ticket,
        mode: RunMode::Build,
        status,
        rule_version_ids: Vec::<u64>::new(),
        agent: "claude-code",
        base_ref: "main",
    })
    .await
}

/// Journals `kind` for `run` as if it had happened `seconds` ago.
async fn happened(run: &AgentRun, kind: &str, seconds: i64) -> laravel::Result<()> {
    journal::record(run, kind, json!({ "passed": true })).await?;
    let mut event = RunEvent::first_where(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq(kind))
        .await?
        .expect("it was just journaled");
    update!(event {
        created_at: (laravel::now() - seconds.seconds()).timestamp()
    })
    .await?;
    Ok(())
}

/// A run whose agent took `agent` seconds and whose checks took `checks`.
async fn went_through(project: &Project, person: &User, agent: i64, checks: i64) -> laravel::Result<()> {
    let run = run(project, person, RunStatus::Completed, "Earlier").await?;
    happened(&run, "sealed", agent + checks).await?;
    happened(&run, "agent.finished", checks).await?;
    happened(&run, "scope.checked", checks).await?;
    happened(&run, "verified", 0).await
}

async fn dashboard(app: &Application, person: &User) -> laravel::inertia::AssertablePage {
    app.get("/dashboard")
        .acting_as(person)
        .await
        .assert_ok()
        .assert_inertia()
}

#[laravel::test(app = common::app)]
async fn a_run_turned_back_stays_a_week_with_its_reason(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let shop = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;

    let mut old = run(&shop, &engineer, RunStatus::Failed, "Long ago").await?;
    update!(old {
        updated_at: (laravel::now() - 8.days()).timestamp()
    })
    .await?;

    let mut blocked = run(&shop, &engineer, RunStatus::Rejected, "Read the secrets\n\nAll of them").await?;
    update!(blocked {
        failure: Some(".env is protected")
    })
    .await?;
    // One that was tried again lives on in its next attempt, and so does one sent back.
    let tried = run(&shop, &engineer, RunStatus::Failed, "First try").await?;
    let mut second = run(&shop, &engineer, RunStatus::Failed, "Second try").await?;
    update!(second {
        previous_run_id: Some(tried.id),
        attempt: 2,
        failure: Some("Required checks failed: tests."),
        ticket_source: Some(Json(TicketSource {
            provider: Provider::Github,
            reference: "acme/shop#7".into(),
            url: "https://github.test/acme/shop/issues/7".into(),
            title: "The cart forgets".into(),
            author: None,
            hidden: Vec::new(),
            acceptance_criteria: Vec::new(),
            digest: "0".repeat(64),
            internal_id: None,
        })),
    })
    .await?;
    run(&shop, &engineer, RunStatus::SentBack, "Sent back").await?;
    run(&shop, &engineer, RunStatus::Delivered, "Delivered").await?;

    let page = dashboard(&app, &engineer).await;
    page.has_count("map.stopped", 2)
        .equals("map.stopped.0.id", second.id)
        .equals("map.stopped.0.title", "The cart forgets")
        .equals("map.stopped.0.why", "Required checks failed: tests.")
        .equals("map.stopped.0.attempt", 2)
        .equals("map.stopped.0.ticket.provider", "github")
        .equals("map.stopped.0.ticket.reference", "acme/shop#7")
        .equals("map.stopped.1.id", blocked.id)
        .equals("map.stopped.1.title", "Read the secrets")
        .equals("map.stopped.1.why", ".env is protected")
        .equals("map.stopped.1.project_id", shop.id)
        .equals("map.stopped.1.status", "rejected")
        .equals("map.stopped.1.ticket", Value::Null);

    let outsider = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    dashboard(&app, &outsider).await.has_count("map.stopped", 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_run_says_how_long_its_step_usually_takes(app: Application) -> laravel::Result<()> {
    app.freeze_second();
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let mut billing = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    update!(billing { name: "Billing" }).await?;
    let shop = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;

    let at_work = run(&shop, &engineer, RunStatus::Running, "At work").await?;
    happened(&at_work, "sealed", 60).await?;
    went_through(&shop, &engineer, 300, 40).await?;
    went_through(&shop, &engineer, 900, 60).await?;
    // Two say little, and what another project's runs took says nothing here.
    went_through(&billing, &engineer, 5, 5).await?;
    let page = dashboard(&app, &engineer).await;
    page.equals("map.runs.0.title", "At work")
        .equals("map.runs.0.usually", Value::Null);

    went_through(&shop, &engineer, 420, 50).await?;
    let page = dashboard(&app, &engineer).await;
    page.equals("map.runs.0.usually", 420);

    for kind in ["agent.finished", "scope.checked"] {
        happened(&at_work, kind, 5).await?;
    }
    let page = dashboard(&app, &engineer).await;
    page.equals("map.runs.0.at", "verified")
        .equals("map.runs.0.usually", 50);

    // Another agent may be faster or slower, so it is measured on its own.
    let mut other = run(&shop, &engineer, RunStatus::Running, "By another agent").await?;
    update!(other { agent: "codex" }).await?;
    happened(&other, "sealed", 60).await?;
    let page = dashboard(&app, &engineer).await;
    page.equals("map.runs.0.title", "By another agent")
        .equals("map.runs.0.usually", Value::Null);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_run_says_its_project_and_how_many_files_it_changed(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let shop = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let mut waits = run(&shop, &engineer, RunStatus::AwaitingApproval, "Waits").await?;
    let changed = |path: &str| StoredChange {
        path: path.into(),
        kind: StoredChangeKind::Deleted,
        before: None,
        after: None,
    };
    update!(waits {
        changes: Some(Json(vec![changed("a.txt"), changed("b.txt")]))
    })
    .await?;
    for kind in ["sealed", "agent.finished", "scope.checked", "verified"] {
        happened(&waits, kind, 5).await?;
    }
    run(&shop, &engineer, RunStatus::Queued, "Queued").await?;

    let page = dashboard(&app, &engineer).await;
    page.equals("map.runs.0.files", Value::Null)
        .equals("map.runs.1.files", 2)
        .equals("map.runs.1.project_id", shop.id);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_task_that_was_turned_back_can_be_tried_again(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    active_rules(&organization, org_rules()).await?;
    let mut billing = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    update!(billing { name: "Billing" }).await?;
    let shop = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let mut stopped = run(&shop, &engineer, RunStatus::Rejected, "Read the secrets\n\nAll of them").await?;
    update!(stopped {
        failure: Some(".env is protected")
    })
    .await?;

    let form = |project: u64, again: u64| format!("/runs/create?project_id={project}&again={again}");
    let page = app.get(form(shop.id, stopped.id)).acting_as(&engineer).await;
    page.assert_ok()
        .assert_inertia()
        .equals("again.run", stopped.id)
        .equals("again.task", "Read the secrets\n\nAll of them")
        .equals("again.why", ".env is protected");

    // It was written for its own project, and only a run that stopped is tried again.
    let page = app.get(form(billing.id, stopped.id)).acting_as(&engineer).await;
    page.assert_inertia().equals("again", Value::Null);
    let at_work = run(&shop, &engineer, RunStatus::Running, "At work").await?;
    let page = app.get(form(shop.id, at_work.id)).acting_as(&engineer).await;
    page.assert_inertia().equals("again", Value::Null);

    // What a tracker's ticket said is read there again, as it is now.
    let mut from_ticket = run(&shop, &engineer, RunStatus::Failed, "From a ticket").await?;
    update!(from_ticket {
        ticket_source: Some(Json(TicketSource {
            provider: Provider::Github,
            reference: "acme/shop#7".into(),
            url: "https://github.test/acme/shop/issues/7".into(),
            title: "From a ticket".into(),
            author: None,
            hidden: Vec::new(),
            acceptance_criteria: Vec::new(),
            digest: "0".repeat(64),
            internal_id: None,
        }))
    })
    .await?;
    let page = app.get(form(shop.id, from_ticket.id)).acting_as(&engineer).await;
    page.assert_inertia().equals("again", Value::Null);

    let elsewhere = Organization::factory().create().await?;
    active_rules(&elsewhere, org_rules()).await?;
    let theirs = project(&elsewhere, &demo_repo(&mut scratch), &["true"]).await?;
    let outsider = member(&elsewhere, Role::Engineer).await?;
    for id in [shop.id, theirs.id] {
        let page = app.get(form(id, stopped.id)).acting_as(&outsider).await;
        page.assert_dont_see("Read the secrets");
    }
    Ok(())
}

/// Its pull request is looked at every few minutes, and each look writes to the run.
#[laravel::test(app = common::app)]
async fn what_went_out_says_when_whatever_is_read_later(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let mut billing = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    update!(billing { name: "Billing" }).await?;
    let shop = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;

    let long_ago = run(&shop, &engineer, RunStatus::Delivered, "Long ago").await?;
    happened(&long_ago, "delivered", 9 * 24 * 3600).await?;
    let out = run(&shop, &engineer, RunStatus::Delivered, "Out").await?;
    happened(&out, "delivered", 3 * 3600).await?;
    let stopped = run(&shop, &engineer, RunStatus::Failed, "Stopped").await?;
    happened(&stopped, "verified", 3600).await?;

    let ago = |value: Option<&Value>| {
        let at = value.and_then(Value::as_str).expect("a time");
        let at: laravel::time::Timestamp = at.parse().expect("a time");
        laravel::now().timestamp().as_second() - at.as_second()
    };
    let page = dashboard(&app, &engineer).await;
    page.equals("delivered.0.id", out.id)
        .equals("delivered.1.id", long_ago.id)
        .equals("counts.done_this_week", 1)
        .equals("overview.0.last.id", stopped.id);
    assert!((3 * 3600..3 * 3600 + 60).contains(&ago(page.prop("delivered.0.at"))));
    assert!((3600..3660).contains(&ago(page.prop("overview.0.last.at"))));
    Ok(())
}

/// Its runs really start, so they do without containers.
fn without_containers() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

/// Whatever the person makes of the task, the run that was turned back is dealt with.
#[laravel::test(app = without_containers)]
async fn a_run_tried_again_is_no_longer_turned_back(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    active_rules(&organization, org_rules()).await?;
    let mut billing = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    update!(billing { name: "Billing" }).await?;
    let shop = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let blocked = run(&shop, &engineer, RunStatus::Rejected, "Read the secrets").await?;
    let at_work = run(&shop, &engineer, RunStatus::Running, "At work").await?;
    let page = dashboard(&app, &engineer).await;
    page.has_count("map.stopped", 1).equals("counts.stopped_this_week", 1);

    let start = async |project: &Project, again: u64| -> laravel::Result<AgentRun> {
        app.post("/runs")
            .acting_as(&engineer)
            .json(json!({
                "project_id": project.id,
                "mode": "build",
                "agent": "command",
                "ticket": "Report without the secrets",
                "again": again,
            }))
            .await
            .assert_redirect();
        Ok(AgentRun::query()
            .latest(AgentRun::id)
            .first()
            .await?
            .expect("it was started"))
    };
    let listed = |page: &laravel::inertia::AssertablePage, run: &AgentRun| {
        let stopped = page.prop("map.stopped").and_then(Value::as_array).expect("a list");
        stopped.iter().any(|stopped| stopped["id"] == run.id)
    };
    // Only one that was turned back, in the same project, can be tried again.
    assert_eq!(start(&billing, blocked.id).await?.tries_again_run_id, None);
    assert_eq!(start(&shop, at_work.id).await?.tries_again_run_id, None);
    assert!(listed(&dashboard(&app, &engineer).await, &blocked));

    let anew = start(&shop, blocked.id).await?;
    assert_eq!(anew.tries_again_run_id, Some(blocked.id));
    assert_eq!((anew.previous_run_id, anew.attempt), (None, 1), "it starts afresh");
    assert!(!listed(&dashboard(&app, &engineer).await, &blocked));
    Ok(())
}
