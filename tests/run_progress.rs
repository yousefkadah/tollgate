//! The runs pages show how far each run has got, step by step, from its journal: what is
//! done, what it is on or waiting for now, and where it stopped. The dashboard counts what
//! is in progress and waiting now, and what was delivered or stopped this week.

mod common;

use app::actions::journal;
use app::integrations::{Outcome, OutcomeState};
use app::models::{AgentRun, CodeHost, Organization, Project, Role, RunMode, RunStatus, User};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use common::{Scratch, demo_repo, member, project};

/// A run in `status` whose journal holds `events`, each a kind and whether it passed.
async fn run(
    project: &Project,
    requester: &User,
    mode: RunMode,
    status: RunStatus,
    events: &[(&str, bool)],
    outcome: Option<OutcomeState>,
) -> laravel::Result<AgentRun> {
    let run = create!(AgentRun {
        project_id: project.id,
        requested_by_id: requester.id,
        ticket: format!("{status:?} run"),
        mode,
        status,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        outcome: outcome.map(|state| {
            Json(Outcome {
                state,
                at: laravel::now().timestamp(),
                head: None,
            })
        }),
    })
    .await?;
    for (kind, passed) in events {
        journal::record(&run, kind, json!({ "passed": passed })).await?;
    }
    Ok(run)
}

fn states(steps: Option<&Value>) -> Vec<(String, String)> {
    steps
        .and_then(Value::as_array)
        .expect("steps")
        .iter()
        .map(|step| {
            (
                step["key"].as_str().unwrap_or_default().to_string(),
                step["state"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

fn expect(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(key, state)| (key.to_string(), state.to_string()))
        .collect()
}

const THROUGH_VERIFIED: [(&str, bool); 4] = [
    ("sealed", true),
    ("agent.finished", true),
    ("scope.checked", true),
    ("verified", true),
];

#[laravel::test(app = common::app)]
async fn each_run_shows_what_is_done_what_is_next_and_where_it_stopped(app: Application) -> laravel::Result<()> {
    use RunMode::{Analyze, Assist, Build};
    use RunStatus::*;

    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let mut project = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    update!(project {
        name: "api",
        code_host: CodeHost::Github,
        repo: "acme/api"
    })
    .await?;
    let in_folder = common::project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let delivered = [THROUGH_VERIFIED.as_slice(), &[("approved", true), ("delivered", true)]].concat();
    let approved = [THROUGH_VERIFIED.as_slice(), &[("approved", true)]].concat();

    let queued = run(&project, &engineer, Build, Queued, &[], None).await?;
    let running = run(&project, &engineer, Build, Running, &[("sealed", true)], None).await?;
    let delivering = run(&project, &engineer, Build, Approved, &approved, None).await?;
    let assisting = run(&project, &engineer, Assist, Running, &THROUGH_VERIFIED, None).await?;
    let waiting = run(&project, &engineer, Build, AwaitingApproval, &THROUGH_VERIFIED, None).await?;
    let rejected = run(
        &project,
        &engineer,
        Build,
        Rejected,
        &[("sealed", true), ("agent.finished", true), ("scope.checked", false)],
        None,
    )
    .await?;
    let agent_failed = run(
        &project,
        &engineer,
        Build,
        Failed,
        &[("sealed", true), ("agent.finished", false)],
        None,
    )
    .await?;
    let blocked = run(&project, &engineer, Build, Blocked, &approved, None).await?;
    let in_review = run(&project, &engineer, Build, Delivered, &delivered, None).await?;
    let merged = run(
        &project,
        &engineer,
        Build,
        Delivered,
        &delivered,
        Some(OutcomeState::Merged),
    )
    .await?;
    let closed = run(
        &project,
        &engineer,
        Build,
        Delivered,
        &delivered,
        Some(OutcomeState::Closed),
    )
    .await?;
    let taken_home = run(&in_folder, &engineer, Build, Delivered, &delivered, None).await?;
    let analyzed = run(
        &project,
        &engineer,
        Analyze,
        Completed,
        &[("sealed", true), ("agent.finished", true), ("scope.checked", true)],
        None,
    )
    .await?;

    // Delivered and stopped more than a week ago: listed, but not counted.
    for status in [Delivered, Failed] {
        let mut old = run(&project, &engineer, Build, status, &[], None).await?;
        update!(old {
            updated_at: (laravel::now() - 8.days()).timestamp()
        })
        .await?;
    }

    let page = app.get("/runs").acting_as(&engineer).await;
    let page = page.assert_ok().assert_inertia();
    let steps = |run: &AgentRun| states(page.prop(&format!("steps.{}", run.id)));
    let build = |states: [&str; 7]| {
        let keys = [
            "sealed",
            "agent",
            "scope",
            "verified",
            "approved",
            "delivered",
            "merged",
        ];
        expect(&keys.into_iter().zip(states).collect::<Vec<_>>())
    };
    let (d, c, f, w) = ("done", "current", "failed", "waiting");
    assert_eq!(steps(&queued), build([c, w, w, w, w, w, w]), "queued");
    assert_eq!(steps(&running), build([d, c, w, w, w, w, w]), "the agent is at work");
    assert_eq!(
        steps(&delivering),
        build([d, d, d, d, d, c, w]),
        "approved and delivering"
    );
    assert_eq!(steps(&waiting), build([d, d, d, d, c, w, w]), "waiting for approval");
    assert_eq!(
        steps(&rejected),
        build([d, d, f, w, w, w, w]),
        "stopped by the scope check"
    );
    assert_eq!(steps(&agent_failed), build([d, f, w, w, w, w, w]), "the agent failed");
    assert_eq!(steps(&blocked), build([d, d, d, d, d, f, w]), "delivery refused");
    assert_eq!(steps(&in_review), build([d, d, d, d, d, d, c]), "open for review");
    assert_eq!(steps(&merged), build([d, d, d, d, d, d, d]), "merged");
    assert_eq!(steps(&closed), build([d, d, d, d, d, d, f]), "closed unmerged");
    assert_eq!(
        steps(&taken_home),
        expect(&["sealed", "agent", "scope", "verified", "approved", "delivered"].map(|key| (key, d))),
        "nothing says when a folder's owner merges a change"
    );
    assert_eq!(
        steps(&analyzed),
        expect(&[("sealed", d), ("agent", d), ("scope", d), ("finished", d)]),
        "an analysis ends after the scope check"
    );
    assert_eq!(
        steps(&assisting),
        expect(&[
            ("sealed", d),
            ("agent", d),
            ("scope", d),
            ("verified", d),
            ("finished", c)
        ]),
        "an assist run ends after verification, once the run says so"
    );
    let first = page.prop(&format!("steps.{}.0", merged.id)).unwrap();
    assert_eq!(first["label"], "Sealed");
    assert!(first["at"].is_string(), "{first}");

    page.has_count("runs", 15);
    let dashboard = app.get("/dashboard").acting_as(&engineer).await;
    dashboard
        .assert_inertia()
        .equals("counts.in_progress", 4)
        .equals("counts.awaiting_approval", 1)
        .equals("counts.done_this_week", 5)
        .equals("counts.stopped_this_week", 3);

    let shown = app.get(format!("/runs/{}", rejected.id)).acting_as(&engineer).await;
    let shown = shown.assert_ok().assert_inertia();
    assert_eq!(states(shown.prop("steps")), build([d, d, f, w, w, w, w]));

    // Another organization's runs are not listed.
    let outsider = member(&Organization::factory().create().await?, Role::Engineer).await?;
    app.get("/runs")
        .acting_as(&outsider)
        .await
        .assert_inertia()
        .has_count("runs", 0);
    Ok(())
}
