//! The dashboard is where people land. It shows what waits for them, what is under way,
//! what became of the rest, and how much of their plans and their budget is used, for
//! their own organizations only.

mod common;

use app::actions::{budgets, journal, rules};
use app::integrations::{DeliveryRecord, Outcome, OutcomeState};
use app::models::{
    AgentRun, Budget, ClaudeAccount, Improvement, ImprovementKind, ImprovementState, JobKind, JobStatus, Organization,
    Project, Provider, Role, RuleDocument, RuleSet, RunEvent, RunMode, RunStatus, User, WorkerJob,
};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use common::{Scratch, awaiting_approval, demo_repo, member, org_rules, project};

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

/// The kinds and titles of what the dashboard says waits for `person`.
async fn waiting(app: &Application, person: &User) -> Vec<(String, String)> {
    let page = app.get("/dashboard").acting_as(person).await;
    let page = page.assert_ok().assert_inertia();
    let said = |item: &Value, key: &str| item[key].as_str().unwrap_or_default().to_string();
    page.prop("waiting.for_you")
        .and_then(Value::as_array)
        .expect("a list")
        .iter()
        .map(|item| (said(item, "kind"), said(item, "title")))
        .collect()
}

async fn proposal(project: &Project, title: &str, state: ImprovementState) -> laravel::Result<Improvement> {
    create!(Improvement {
        project_id: project.id,
        kind: ImprovementKind::Test,
        provider: Provider::Sentry,
        external_id: title,
        reference: title,
        url: "",
        title,
        task: "The task.",
        hidden: Vec::<String>::new(),
        digest: "0".repeat(64),
        state,
    })
    .await
}

#[laravel::test(app = common::app)]
async fn it_is_the_first_page_even_with_nothing_to_show(app: Application) -> laravel::Result<()> {
    app.get("/dashboard").await.assert_redirect_to("/login");
    let user = User::factory().create().await?;
    app.get("/dashboard")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Dashboard")
        .has_count("running", 0)
        .has_count("delivered", 0)
        .has_count("history", 0)
        .has_count("waiting.for_you", 0)
        .equals("waiting.for_others", 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_change_waits_for_whoever_may_approve_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let change = awaiting_approval(&mut scratch).await?;
    let expected = [("change".to_string(), change.run.ticket.clone())];

    assert_eq!(waiting(&app, &change.engineer).await, expected);

    // Someone who only watches is told that it waits, and that it isn't for them.
    let viewer = member(&change.organization, Role::Viewer).await?;
    let page = app.get("/dashboard").acting_as(&viewer).await;
    page.assert_inertia()
        .has_count("waiting.for_you", 0)
        .equals("waiting.for_others", 1);

    // The rules decide, as on the run's own page: here nobody approves what they asked for.
    let mut scratch = Scratch::new();
    let change = common::awaiting_approval_under(&mut scratch, strict_rules()).await?;
    assert_eq!(waiting(&app, &change.engineer).await, []);
    let colleague = member(&change.organization, Role::Engineer).await?;
    assert_eq!(
        waiting(&app, &colleague).await,
        [("change".to_string(), change.run.ticket.clone())]
    );

    let outsider = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    let page = app.get("/dashboard").acting_as(&outsider).await;
    page.assert_inertia()
        .has_count("waiting.for_you", 0)
        .equals("waiting.for_others", 0);
    Ok(())
}

/// The organization's rules, but nobody approves a change they asked for.
fn strict_rules() -> RuleDocument {
    RuleDocument {
        requester_may_approve: Some(false),
        ..org_rules()
    }
}

#[laravel::test(app = common::app)]
async fn rules_proposals_and_a_run_on_your_computer_wait_too(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let project = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let viewer = member(&organization, Role::Viewer).await?;
    let version = common::active_rules(&organization, org_rules()).await?;
    let set = RuleSet::find_or_fail(version.rule_set_id).await?;
    let proposer = User::find_or_fail(version.proposed_by_id).await?;
    let approver = User::find_or_fail(version.approved_by_id.unwrap()).await?;

    let ran_here = run(&project, &engineer, RunStatus::Running, "Run it on my computer").await?;
    create!(WorkerJob {
        agent_run_id: ran_here.id,
        organization_id: organization.id,
        kind: JobKind::Person,
        status: JobStatus::Queued,
    })
    .await?;
    proposal(&project, "Checkout fails", ImprovementState::Proposed).await?;
    proposal(&project, "Already dismissed", ImprovementState::Dismissed).await?;
    rules::propose(&set, &proposer, strict_rules(), false).await?;

    let item = |kind: &str, title: &str| (kind.to_string(), title.to_string());
    assert_eq!(
        waiting(&app, &engineer).await,
        [
            item("own_computer", "Run it on my computer"),
            item("proposal", "Checkout fails")
        ]
    );
    assert_eq!(
        waiting(&app, &approver).await,
        [item("rules", "Organization rules, version 2")]
    );
    assert_eq!(
        waiting(&app, &proposer).await,
        [item("proposal", "Checkout fails")],
        "nobody approves the rules they proposed"
    );
    assert_eq!(waiting(&app, &viewer).await, []);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn it_shows_what_is_under_way_and_what_became_of_the_rest(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let project = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;

    let live = run(&project, &engineer, RunStatus::Running, "Under way").await?;
    journal::record(&live, "sealed", json!({ "passed": true })).await?;
    let now = laravel::now();
    let mut merged = run(&project, &engineer, RunStatus::Delivered, "Delivered").await?;
    update!(merged {
        delivery: Json(DeliveryRecord {
            ready: false,
            provider: Provider::Github,
            branch: "tollgate/run-1".into(),
            commit: "a".repeat(40),
            url: "https://github.test/acme/demo/pull/3".into(),
            number: Some(3),
        }),
        outcome: Json(Outcome {
            state: OutcomeState::Merged,
            at: now.timestamp(),
            head: None,
        }),
    })
    .await?;
    // Its merge changed the run today, but it was delivered three days ago.
    journal::record(&merged, "delivered", json!({ "passed": true })).await?;
    let mut event = RunEvent::first_where(RunEvent::agent_run_id.eq(merged.id))
        .await?
        .unwrap();
    let delivered_at = (now.clone() - 3.days()).timestamp();
    update!(event {
        created_at: delivered_at
    })
    .await?;
    run(&project, &engineer, RunStatus::Failed, "Failed").await?;
    let mut old = run(&project, &engineer, RunStatus::Failed, "Failed long ago").await?;
    update!(old {
        updated_at: (now - 20.days()).timestamp()
    })
    .await?;

    let page = app.get("/dashboard").acting_as(&engineer).await;
    let page = page.assert_ok().assert_inertia();
    page.equals("counts.in_progress", 1)
        .equals("counts.awaiting_approval", 0)
        .equals("counts.done_this_week", 1)
        .equals("counts.stopped_this_week", 1)
        .has_count("running", 1)
        .equals("running.0.title", "Under way")
        .equals("running.0.project", "demo")
        .equals("running.0.steps.0.state", "done")
        .equals("running.0.steps.1.state", "current")
        .has_count("delivered", 1)
        .equals("delivered.0.title", "Delivered")
        .equals("delivered.0.url", "https://github.test/acme/demo/pull/3")
        .equals("delivered.0.number", 3)
        .equals("delivered.0.outcome", "merged");
    let history = page.prop("history").and_then(Value::as_array).unwrap();
    let total = |key: &str| -> u64 { history.iter().filter_map(|part| part[key].as_u64()).sum() };
    assert_eq!((total("done"), total("stopped")), (1, 1), "{history:?}");
    let done = history.iter().find(|part| part["done"] == 1).unwrap();
    let at: laravel::time::Timestamp = done["at"].as_str().unwrap().parse().unwrap();
    assert!((delivered_at.as_second() - at.as_second()).abs() < 900, "{done}");

    // Another organization's runs show nowhere.
    let outsider = member(&Organization::factory().create().await?, Role::Engineer).await?;
    app.get("/dashboard")
        .acting_as(&outsider)
        .await
        .assert_inertia()
        .equals("counts.in_progress", 0)
        .has_count("running", 0)
        .has_count("delivered", 0)
        .has_count("history", 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn it_shows_your_own_plan_and_a_budget_only_to_who_manages_it(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    create!(Budget {
        organization_id: organization.id,
        month: budgets::current_month(),
        limit_cents: Some(5000),
        spent_cents: 1250,
    })
    .await?;
    create!(ClaudeAccount {
        user_id: engineer.id,
        week_limit_percent: Some(80),
        week_used_percent: Some(35),
        week_resets_at: (laravel::now() + 3.days()).timestamp(),
    })
    .await?;

    let page = app.get("/dashboard").acting_as(&engineer).await;
    page.assert_inertia()
        .equals("usage.claude.week_used_percent", 35)
        .equals("usage.claude.week_limit_percent", 80)
        .has_count("usage.budgets", 0);
    let page = app.get("/dashboard").acting_as(&chief).await;
    page.assert_inertia()
        .equals("usage.claude", Value::Null)
        .has_count("usage.budgets", 1)
        .equals("usage.budgets.0.organization", organization.name.as_str())
        .equals("usage.budgets.0.spent_cents", 1250)
        .equals("usage.budgets.0.limit_cents", 5000);
    Ok(())
}
