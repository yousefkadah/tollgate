//! The review gate on real runs: how many people must approve a change and who, the
//! risk score the run page shows, and delivery counting the approvals again.

mod common;

use app::actions::runs::{self, approval_token};
use app::models::{
    AgentRun, Approval, HighRiskReview, Membership, Organization, PathReview, Project, ProjectPerson, ReviewDocument,
    Role, RuleDocument, RunMode, RunStatus, User,
};
use app::workflows::RunAgent;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{AwaitingApproval, Scratch, awaiting_approval_under, member, org_rules};

fn rules(review: ReviewDocument) -> RuleDocument {
    RuleDocument {
        review: Some(review),
        ..org_rules()
    }
}

/// The run's workflow, waiting for approval, as the runner would have left it.
macro_rules! waiting {
    ($app:expr, $fixture:expr) => {{
        let workflow = $app
            .workflow(RunAgent {
                agent_run_id: $fixture.run.id,
                mode: RunMode::Build,
                on_workers: false,
                on_own_computer: false,
            })
            .with_step("seal", ())
            .with_step("agent", true)
            .with_step("inspect", true)
            .with_step("verify", true)
            .with_step("candidate", $fixture.candidate.clone())
            .await;
        workflow.assert_waiting_for(&approval_token($fixture.run.id, &$fixture.candidate));
        workflow
    }};
}

async fn approve(app: &Application, fixture: &AwaitingApproval, user: &User) -> TestResponse {
    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(user)
        .form([("code", fixture.code.as_str())])
        .await
}

async fn status(fixture: &AwaitingApproval) -> laravel::Result<RunStatus> {
    Ok(AgentRun::find_or_fail(fixture.run.id).await?.status)
}

/// What the run page says is still needed: (approvals, have, role) for each requirement.
fn still_needed(page: &Value) -> Vec<(u64, u64, Option<String>)> {
    page.as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["approvals"].as_u64().unwrap(),
                s["have"].as_u64().unwrap(),
                s["role"].as_str().map(String::from),
            )
        })
        .collect()
}

/// Who the run page names under each requirement.
fn who_can(page: &Value) -> Vec<Vec<u64>> {
    let people = |one: &Value| {
        let mut ids: Vec<u64> = one["people"]
            .as_array()
            .unwrap()
            .iter()
            .map(|person| person["id"].as_u64().unwrap())
            .collect();
        ids.sort_unstable();
        ids
    };
    page.as_array().unwrap().iter().map(people).collect()
}

// Rules that need two approvals keep the run waiting after the first; the same person
// can't approve twice, and the second person's approval delivers it. The run page says
// what is still needed and why the change scored what it did, and the evidence names
// both approvers.
#[laravel::test(app = common::app)]
async fn a_change_that_needs_two_approvals_waits_for_the_second(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval_under(
        &mut scratch,
        rules(ReviewDocument {
            approvals: Some(2),
            ..ReviewDocument::default()
        }),
    )
    .await?;
    let workflow = waiting!(app, fixture);
    let second = member(&fixture.organization, Role::Engineer).await?;

    app.get(format!("/runs/{}", fixture.run.id))
        .acting_as(&fixture.engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Runs/Show")
        .equals("canApprove", true)
        .equals("run.review.risk.score", 2)
        .equals("run.review.risk.tier", "low")
        .equals("run.review.risk.factors.0.name", "files")
        .equals("run.review.risk.factors.0.reason", "Changes 1 file.")
        .satisfies("stillNeeded", |needed: Value| still_needed(&needed) == [(2, 0, None)]);

    approve(&app, &fixture, &fixture.engineer).await.assert_redirect();
    assert_eq!(status(&fixture).await?, RunStatus::AwaitingApproval);
    workflow.assert_waiting_for(approval_token(fixture.run.id, &fixture.candidate));
    app.get(format!("/runs/{}", fixture.run.id))
        .acting_as(&fixture.engineer)
        .await
        .assert_inertia()
        .equals("canApprove", false)
        .satisfies("stillNeeded", |needed: Value| still_needed(&needed) == [(2, 1, None)]);
    approve(&app, &fixture, &fixture.engineer).await.assert_status(409);
    assert_eq!(Approval::query().count().await?, 1);

    approve(&app, &fixture, &second).await.assert_redirect();
    common::to_its_end(&workflow)
        .await
        .assert_step_ran("deliver")
        .assert_completed();
    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);

    let statement = run
        .evidence
        .as_ref()
        .expect("evidence was issued")
        .0
        .statement()
        .unwrap();
    let approvers: Vec<u64> = statement["predicate"]["approvals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|approval| approval["by"]["id"].as_u64().unwrap())
        .collect();
    assert_eq!(approvers, [fixture.engineer.id, second.id]);
    assert_eq!(statement["predicate"]["approvals"][1]["role"], json!("engineer"));
    assert_eq!(statement["predicate"]["review"]["score"], json!(2));
    assert_eq!(
        statement["predicate"]["review"]["requirements"][0]["approvals"],
        json!(2)
    );
    Ok(())
}

// A change to a path the rules hand to chief engineers waits until one approves:
// engineers' approvals count toward every change's requirement, not toward that one.
#[laravel::test(app = common::app)]
async fn a_change_to_a_path_that_needs_a_chief_engineer_waits_for_one(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval_under(
        &mut scratch,
        rules(ReviewDocument {
            require: vec![PathReview {
                paths: vec!["src/**".into()],
                approvals: 1,
                role: Some(Role::ChiefEngineer),
            }],
            ..ReviewDocument::default()
        }),
    )
    .await?;
    let workflow = waiting!(app, fixture);
    let engineer = member(&fixture.organization, Role::Engineer).await?;
    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;

    approve(&app, &fixture, &fixture.engineer).await.assert_redirect();
    approve(&app, &fixture, &engineer).await.assert_redirect();
    assert_eq!(status(&fixture).await?, RunStatus::AwaitingApproval);
    app.get(format!("/runs/{}", fixture.run.id))
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("canApprove", true)
        .satisfies("stillNeeded", |needed: Value| {
            still_needed(&needed) == [(1, 0, Some("chief_engineer".into()))]
        });

    approve(&app, &fixture, &chief).await.assert_redirect();
    common::to_its_end(&workflow)
        .await
        .assert_step_ran("deliver")
        .assert_completed();
    assert_eq!(status(&fixture).await?, RunStatus::Delivered);
    // The evidence says which of them was the chief engineer it needed.
    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    let statement = run.evidence.unwrap().0.statement().unwrap();
    let approvals = statement["predicate"]["approvals"].as_array().unwrap().iter();
    assert_eq!(
        approvals.map(|one| one["role"].as_str().unwrap()).collect::<Vec<_>>(),
        ["engineer", "engineer", "chief_engineer"]
    );
    Ok(())
}

// A role is no help to somebody who has to ask a person: the page names everyone whose
// approval would count, and nobody else.
#[laravel::test(app = common::app)]
async fn the_page_names_who_can_still_approve(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval_under(
        &mut scratch,
        RuleDocument {
            requester_may_approve: None,
            ..rules(ReviewDocument {
                approvals: Some(2),
                require: vec![PathReview {
                    paths: vec!["src/**".into()],
                    approvals: 1,
                    role: Some(Role::ChiefEngineer),
                }],
                ..ReviewDocument::default()
            })
        },
    )
    .await?;
    let _workflow = waiting!(app, fixture);
    let engineer = member(&fixture.organization, Role::Engineer).await?;
    member(&fixture.organization, Role::Viewer).await?;
    let elsewhere = Organization::factory().create().await?;
    member(&elsewhere, Role::ChiefEngineer).await?;
    // The chief engineer who proposed the rules has gone on to other work.
    let proposer = Membership::query()
        .filter(Membership::organization_id.eq(fixture.organization.id) & Membership::role.eq(Role::ChiefEngineer));
    assert_eq!(update!(proposer { role: Role::Viewer }).await?, 1);
    let names = async |user: &User| {
        let page = app.get(format!("/runs/{}", fixture.run.id)).acting_as(user).await;
        who_can(page.assert_inertia().prop("stillNeeded").unwrap())
    };

    // Whoever started the run may not approve it here, and no chief engineer is around.
    assert_eq!(names(&fixture.engineer).await, [vec![engineer.id], vec![]]);
    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;
    assert_eq!(
        names(&fixture.engineer).await,
        [vec![engineer.id, chief.id], vec![chief.id]]
    );

    // Somebody who approved is not asked twice.
    approve(&app, &fixture, &engineer).await.assert_redirect();
    assert_eq!(names(&engineer).await, [vec![chief.id], vec![chief.id]]);

    // Nor is somebody the project isn't shown to.
    let mut project = Project::find_or_fail(fixture.run.project_id).await?;
    update!(project { limited: true }).await?;
    member(&fixture.organization, Role::Engineer).await?;
    assert_eq!(names(&chief).await, [vec![chief.id], vec![chief.id]]);
    Ok(())
}

// A change the rules call sensitive scores past their high-risk threshold and needs
// their extra approvals; the same rules let a plain change through with one.
#[laravel::test(app = common::app)]
async fn a_high_risk_change_needs_the_rules_extra_approvals(app: Application) -> laravel::Result<()> {
    let high_risk = Some(HighRiskReview {
        score: Some(12),
        approvals: 2,
        role: None,
    });
    let mut scratch = Scratch::new();
    let sensitive = awaiting_approval_under(
        &mut scratch,
        rules(ReviewDocument {
            sensitive: vec!["src/**".into()],
            high_risk: high_risk.clone(),
            ..ReviewDocument::default()
        }),
    )
    .await?;
    let workflow = waiting!(app, sensitive);
    app.get(format!("/runs/{}", sensitive.run.id))
        .acting_as(&sensitive.engineer)
        .await
        .assert_inertia()
        .equals("run.review.risk.score", 12)
        .equals("run.review.risk.factors.1.name", "sensitive")
        .equals("run.review.risk.factors.1.paths.0", "src/lib.rs")
        .satisfies("stillNeeded", |needed: Value| {
            still_needed(&needed) == [(1, 0, None), (2, 0, None)]
        });
    approve(&app, &sensitive, &sensitive.engineer).await.assert_redirect();
    assert_eq!(status(&sensitive).await?, RunStatus::AwaitingApproval);
    approve(
        &app,
        &sensitive,
        &member(&sensitive.organization, Role::Engineer).await?,
    )
    .await
    .assert_redirect();
    common::to_its_end(&workflow)
        .await
        .assert_step_ran("deliver")
        .assert_completed();
    assert_eq!(status(&sensitive).await?, RunStatus::Delivered);

    let plain = awaiting_approval_under(
        &mut scratch,
        rules(ReviewDocument {
            high_risk,
            ..ReviewDocument::default()
        }),
    )
    .await?;
    let workflow = waiting!(app, plain);
    approve(&app, &plain, &plain.engineer).await.assert_redirect();
    common::to_its_end(&workflow)
        .await
        .assert_step_ran("deliver")
        .assert_completed();
    assert_eq!(status(&plain).await?, RunStatus::Delivered);
    Ok(())
}

// Delivery doesn't take the approval step's word for it: it counts the approvals again,
// as the approvers' roles stand now, and blocks a run whose approvals don't meet the
// rules, whether one was written straight into the database or an approver has since
// lost the right to approve.
#[laravel::test(app = common::app)]
async fn delivery_counts_the_approvals_again(_app: Application) -> laravel::Result<()> {
    let two = || {
        rules(ReviewDocument {
            approvals: Some(2),
            ..ReviewDocument::default()
        })
    };
    let mut scratch = Scratch::new();

    let short = awaiting_approval_under(&mut scratch, two()).await?;
    let only = recorded(&short, &short.engineer).await?;
    assert!(!runs::deliver(short.run.id, only.id).await?);
    let run = AgentRun::find_or_fail(short.run.id).await?;
    assert_eq!(run.status, RunStatus::Blocked);
    assert!(
        run.failure.as_deref().unwrap_or_default().contains("review rules"),
        "{:?}",
        run.failure
    );
    assert!(!runs::RunDirs::delivered_patch(run.id).exists());

    let demoted = awaiting_approval_under(&mut scratch, two()).await?;
    let colleague = member(&demoted.organization, Role::Engineer).await?;
    recorded(&demoted, &demoted.engineer).await?;
    let last = recorded(&demoted, &colleague).await?;
    let membership = Membership::query().filter(Membership::user_id.eq(colleague.id));
    update!(membership { role: Role::Viewer }).await?;
    assert!(!runs::deliver(demoted.run.id, last.id).await?);
    assert_eq!(status(&demoted).await?, RunStatus::Blocked);
    assert!(!runs::RunDirs::delivered_patch(demoted.run.id).exists());

    // Nor does the approval of someone who doesn't see the project anymore.
    let unseen = awaiting_approval_under(&mut scratch, two()).await?;
    let colleague = member(&unseen.organization, Role::Engineer).await?;
    recorded(&unseen, &colleague).await?;
    let last = recorded(&unseen, &unseen.engineer).await?;
    let project = Project::query().filter(Project::id.eq(unseen.run.project_id));
    update!(project { limited: true }).await?;
    create!(ProjectPerson {
        project_id: unseen.run.project_id,
        user_id: unseen.engineer.id,
    })
    .await?;
    assert!(!runs::deliver(unseen.run.id, last.id).await?);
    assert_eq!(status(&unseen).await?, RunStatus::Blocked);

    // The rules don't let the requester approve, so their approval counts for nothing.
    let separate = awaiting_approval_under(
        &mut scratch,
        RuleDocument {
            requester_may_approve: Some(false),
            ..two()
        },
    )
    .await?;
    let colleague = member(&separate.organization, Role::Engineer).await?;
    recorded(&separate, &separate.engineer).await?;
    let last = recorded(&separate, &colleague).await?;
    assert!(!runs::deliver(separate.run.id, last.id).await?);
    assert_eq!(status(&separate).await?, RunStatus::Blocked);
    Ok(())
}

/// An approval written straight into the database, as someone with access might.
async fn recorded(fixture: &AwaitingApproval, user: &User) -> laravel::Result<Approval> {
    create!(Approval {
        agent_run_id: fixture.run.id,
        approver_id: user.id,
        candidate_hash: fixture.candidate.as_str(),
        created_at: laravel::now(),
    })
    .await
}

// Review rules that name a role that can't approve changes, or ask for no approvals,
// are refused when they are proposed.
#[laravel::test]
async fn review_rules_that_cannot_be_met_are_refused(app: Application) -> laravel::Result<()> {
    let organization = app::models::Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let set = create!(app::models::RuleSet {
        organization_id: organization.id,
        level: app::models::RuleLevel::Org,
        name: "Organization rules",
    })
    .await?;

    for bad in [
        json!({ "review": { "approvals": 0 } }),
        json!({ "review": { "approvals": 11 } }),
        json!({ "review": { "require": [{ "paths": ["src/**"], "role": "viewer" }] } }),
        json!({ "review": { "require": [{ "paths": ["src/**"], "role": "auditor" }] } }),
        json!({ "review": { "require": [{ "paths": [], "approvals": 2 }] } }),
        json!({ "review": { "sensitive": ["../secrets/**"] } }),
        json!({ "review": { "high_risk": { "score": 0, "approvals": 2 } } }),
        json!({ "review": { "reviewers": 2 } }),
    ] {
        let response = app
            .post(format!("/rule-sets/{}/versions", set.id))
            .acting_as(&chief)
            .form([("document", bad.to_string().as_str())])
            .await;
        assert!(
            response.status().is_client_error() || response.status().is_redirection(),
            "{bad}: {}",
            response.status()
        );
    }
    assert_eq!(
        app::models::RuleVersion::query()
            .filter(app::models::RuleVersion::rule_set_id.eq(set.id))
            .count()
            .await?,
        0
    );

    let good = json!({ "review": {
        "approvals": 2,
        "sensitive": ["src/billing/**"],
        "require": [{ "paths": ["migrations/**"], "role": "chief_engineer" }],
        "high_risk": { "approvals": 3 },
    } });
    app.post(format!("/rule-sets/{}/versions", set.id))
        .acting_as(&chief)
        .form([("document", good.to_string().as_str())])
        .await
        .assert_redirect();
    assert_eq!(app::models::RuleVersion::query().count().await?, 1);
    Ok(())
}
