mod common;

use app::actions::journal;
use app::models::{AgentRun, Project, ReviewerRun, Role, RuleStatus, RuleVersion, RunMode, RunStatus};
use app::workflows::RunAgent;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

use common::{Scratch, awaiting_approval, member, org_rules};

async fn ended(project: &Project, requested_by: u64, status: RunStatus, spent: i64) -> laravel::Result<AgentRun> {
    create!(AgentRun {
        project_id: project.id,
        requested_by_id: requested_by,
        ticket: "Fix add",
        mode: RunMode::Build,
        status,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        budget_spent_cents: spent,
    })
    .await
}

#[laravel::test(app = common::app)]
async fn metrics_count_what_the_gate_did_and_name_what_they_cannot_measure(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let workflow = app
        .workflow(RunAgent {
            agent_run_id: fixture.run.id,
            mode: RunMode::Build,
            on_workers: false,
            on_own_computer: false,
        })
        .with_step("seal", ())
        .with_step("agent", true)
        .with_step("inspect", true)
        .with_step("verify", true)
        .with_step("candidate", fixture.candidate.clone())
        .await;
    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("code", fixture.code.as_str())])
        .await
        .assert_redirect();
    common::to_its_end(&workflow).await.assert_completed();
    let mut delivered = AgentRun::find_or_fail(fixture.run.id).await?;
    update!(delivered {
        budget_spent_cents: 120_i64
    })
    .await?;

    let project = Project::find_or_fail(fixture.run.project_id).await?;
    let requester = fixture.engineer.id;
    ended(&project, requester, RunStatus::Rejected, 0).await?;
    ended(&project, requester, RunStatus::Blocked, 0).await?;
    let failed = ended(&project, requester, RunStatus::Failed, 30).await?;
    journal::record(&failed, "verified", json!({ "passed": false })).await?;
    // What a run's reviewers spent is charged apart from its agent, and counts too.
    create!(ReviewerRun {
        agent_run_id: delivered.id,
        name: "security",
        agent: "codex",
        tree: "0".repeat(64),
        budget_spent_cents: 25_i64,
    })
    .await?;

    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;
    let metrics = "organizations.0.metrics";
    app.get("/metrics")
        .acting_as(&chief)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Metrics/Index")
        .equals(&format!("{metrics}.runs"), 4)
        .equals(&format!("{metrics}.delivered"), 1)
        .equals(&format!("{metrics}.scope_rejections"), 1)
        .equals(&format!("{metrics}.integrity_blocks"), 1)
        .equals(&format!("{metrics}.verification_failures"), 1)
        .equals(&format!("{metrics}.self_approvals"), 1)
        .equals(&format!("{metrics}.time_to_delivery.count"), 1)
        .equals(&format!("{metrics}.review_wait.count"), 1)
        .equals(&format!("{metrics}.spent_cents"), 175)
        .equals(&format!("{metrics}.cost_per_delivered_change_cents"), 175)
        .equals(
            &format!("{metrics}.approvals_by_reviewer.0.0"),
            fixture.engineer.name.as_str(),
        )
        .has_count(&format!("{metrics}.not_measured"), 3);

    // Engineers see runs, not metrics about their reviewers.
    app.get("/metrics")
        .acting_as(&fixture.engineer)
        .await
        .assert_inertia()
        .has_count("organizations", 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_shadow_rule_version_reports_what_it_would_have_stopped(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let in_force = RuleVersion::find_or_fail(fixture.run.rule_version_ids[0]).await?;
    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;
    let mut stricter = org_rules();
    stricter.protected.push("src/**".into());
    let fingerprint = stricter.fingerprint();
    let shadow = create!(RuleVersion {
        rule_set_id: in_force.rule_set_id,
        number: 2,
        document: stricter,
        fingerprint,
        status: RuleStatus::Shadow,
        proposed_by_id: chief.id,
        approved_by_id: member(&fixture.organization, Role::RuleApprover).await?.id,
        activated_at: laravel::now(),
    })
    .await?;
    let project = Project::find_or_fail(fixture.run.project_id).await?;
    let other = ended(&project, fixture.engineer.id, RunStatus::Delivered, 0).await?;
    journal::record(
        &fixture.run,
        "shadow.checked",
        json!({ "rule_version": shadow.id, "passed": false, "violations": ["src/lib.rs is protected"] }),
    )
    .await?;
    journal::record(
        &other,
        "shadow.checked",
        json!({ "rule_version": shadow.id, "passed": true, "violations": [] }),
    )
    .await?;

    app.get(format!("/rule-versions/{}", shadow.id))
        .acting_as(&chief)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("shadow.checked", 2)
        .equals("shadow.would_block", 1)
        .equals("shadow.examples.0.0", fixture.run.id)
        .equals("shadow.examples.0.1.0", "src/lib.rs is protected");
    app.get(format!("/rule-versions/{}", in_force.id))
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("shadow", json!(null));
    Ok(())
}
