//! The proposals list says how far each proposal got: its run's status, whether its
//! change merged, and whether its signal came back. The rules list says, for each rule
//! set, which version is in force and how many wait for a second admin or run in shadow.

mod common;

use app::integrations::{Outcome, OutcomeState};
use app::models::{
    AgentRun, Improvement, ImprovementKind, ImprovementOutcome, ImprovementState, Organization, Project, Provider,
    Role, RuleDocument, RuleLevel, RuleSet, RuleStatus, RuleVersion, RunMode, RunStatus, User,
};
use laravel::db::Json;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

use common::{Scratch, demo_repo, member, project};

/// A Sentry proposal in `state`, with a run in `run` if it was started.
async fn proposal(
    project: &Project,
    engineer: &User,
    reference: &str,
    state: ImprovementState,
    run: Option<(RunStatus, Option<OutcomeState>)>,
    outcome: Option<ImprovementOutcome>,
) -> laravel::Result<Improvement> {
    let run = match run {
        Some((status, merge)) => Some(
            create!(AgentRun {
                project_id: project.id,
                requested_by_id: engineer.id,
                ticket: "A regression test.",
                mode: RunMode::Build,
                status,
                rule_version_ids: Vec::<u64>::new(),
                agent: "command",
                base_ref: "main",
                improvement: Some(ImprovementKind::Test),
                outcome: merge.map(|state| {
                    Json(Outcome {
                        state,
                        at: laravel::now().timestamp(),
                        head: None,
                    })
                }),
            })
            .await?,
        ),
        None => None,
    };
    create!(Improvement {
        project_id: project.id,
        kind: ImprovementKind::Test,
        provider: Provider::Sentry,
        external_id: reference,
        reference,
        url: "",
        title: format!("Error {reference}"),
        task: "The task.",
        hidden: Vec::<String>::new(),
        digest: "0".repeat(64),
        state,
        agent_run_id: run.map(|run| run.id),
        decided_by_id: (state != ImprovementState::Proposed).then_some(engineer.id),
        outcome,
    })
    .await
}

#[laravel::test(app = common::app)]
async fn the_proposals_list_shows_how_far_each_proposal_got(app: Application) -> laravel::Result<()> {
    use ImprovementState::{Dismissed, Proposed, Started};

    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let project = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;

    let waiting = proposal(&project, &engineer, "W-1", Proposed, None, None).await?;
    let dismissed = proposal(&project, &engineer, "D-1", Dismissed, None, None).await?;
    let running = proposal(
        &project,
        &engineer,
        "R-1",
        Started,
        Some((RunStatus::Running, None)),
        None,
    )
    .await?;
    let in_review = proposal(
        &project,
        &engineer,
        "V-1",
        Started,
        Some((RunStatus::Delivered, None)),
        None,
    )
    .await?;
    let closed = proposal(
        &project,
        &engineer,
        "C-1",
        Started,
        Some((RunStatus::Delivered, Some(OutcomeState::Closed))),
        None,
    )
    .await?;
    let came_back = proposal(
        &project,
        &engineer,
        "B-1",
        Started,
        Some((RunStatus::Delivered, Some(OutcomeState::Merged))),
        Some(ImprovementOutcome::CameBack),
    )
    .await?;
    let stayed_away = proposal(
        &project,
        &engineer,
        "S-1",
        Started,
        Some((RunStatus::Delivered, Some(OutcomeState::Merged))),
        Some(ImprovementOutcome::StayedAway),
    )
    .await?;

    let page = app.get("/improvements").acting_as(&engineer).await;
    let page = page.assert_ok().assert_inertia();
    let listed = page
        .prop("improvements")
        .and_then(Value::as_array)
        .expect("improvements")
        .clone();
    assert_eq!(listed.len(), 7);
    let row = |improvement: &Improvement| {
        let row = listed
            .iter()
            .find(|row| row["id"] == improvement.id)
            .expect("listed")
            .clone();
        (row["run_status"].clone(), row["merged"].clone(), row["outcome"].clone())
    };
    assert_eq!(row(&waiting), (Value::Null, json!(false), Value::Null));
    assert_eq!(row(&dismissed), (Value::Null, json!(false), Value::Null));
    assert_eq!(row(&running), (json!("running"), json!(false), Value::Null));
    assert_eq!(row(&in_review), (json!("delivered"), json!(false), Value::Null));
    assert_eq!(row(&closed), (json!("delivered"), json!(false), Value::Null));
    assert_eq!(row(&came_back), (json!("delivered"), json!(true), json!("came_back")));
    assert_eq!(
        row(&stayed_away),
        (json!("delivered"), json!(true), json!("stayed_away"))
    );

    // Another organization's proposals and runs stay out.
    let outsider = member(&Organization::factory().create().await?, Role::Engineer).await?;
    app.get("/improvements")
        .acting_as(&outsider)
        .await
        .assert_inertia()
        .has_count("improvements", 0);
    Ok(())
}

async fn version(
    set: &RuleSet,
    number: i32,
    status: RuleStatus,
    admins: &(User, User),
) -> laravel::Result<RuleVersion> {
    let document = RuleDocument {
        max_changed_files: Some(number as u32),
        ..RuleDocument::default()
    };
    let fingerprint = document.fingerprint();
    let approved = status != RuleStatus::Pending;
    create!(RuleVersion {
        rule_set_id: set.id,
        number,
        document,
        fingerprint,
        status,
        proposed_by_id: admins.0.id,
        approved_by_id: approved.then_some(admins.1.id),
        activated_at: approved.then(|| laravel::now().timestamp()),
    })
    .await
}

#[laravel::test(app = common::app)]
async fn each_rule_set_shows_its_version_in_force_and_what_waits(app: Application) -> laravel::Result<()> {
    use RuleStatus::{Active, Pending, Retired, Shadow};

    let organization = Organization::factory().create().await?;
    let admins = (
        member(&organization, Role::ChiefEngineer).await?,
        member(&organization, Role::RuleApprover).await?,
    );
    let engineer = member(&organization, Role::Engineer).await?;
    let org_set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: "Organization rules",
    })
    .await?;
    for (number, status) in [(1, Retired), (2, Active), (3, Pending), (4, Pending)] {
        version(&org_set, number, status, &admins).await?;
    }
    let repo_set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Repo,
        name: "checkout",
    })
    .await?;
    version(&repo_set, 1, Shadow, &admins).await?;
    version(&repo_set, 2, Pending, &admins).await?;

    app.get("/rule-sets")
        .acting_as(&engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("ruleSets", 2)
        .equals(
            &format!("standing.{}", org_set.id),
            json!({ "active": 2, "pending": 2, "shadow": 0, "drafts": 0 }),
        )
        .equals(
            &format!("standing.{}", repo_set.id),
            json!({ "active": null, "pending": 1, "shadow": 1, "drafts": 0 }),
        );

    let outsider = member(&Organization::factory().create().await?, Role::Engineer).await?;
    app.get("/rule-sets")
        .acting_as(&outsider)
        .await
        .assert_inertia()
        .has_count("ruleSets", 0)
        .equals("standing", json!({}));
    Ok(())
}
