mod common;

use app::models::{AgentRun, Organization, Role, RuleLevel, RuleSet, RuleStatus, RuleVersion, RunMode, RunStatus};
use app::support::artifacts::{StoredChange, StoredChangeKind, StoredEntry};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

use common::member;

async fn org_rule_set(organization: &Organization) -> laravel::Result<RuleSet> {
    create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: "Organization rules",
    })
    .await
}

fn document() -> String {
    json!({
        "writable": ["src/**", "migrations/**", "tests/**"],
        "protected": ["tests/**", "migrations/**"],
        "checks": [{ "name": "tests", "command": ["cargo", "test", "--locked"] }],
        "max_changed_files": 20
    })
    .to_string()
}

#[laravel::test]
async fn a_rule_version_cannot_activate_without_a_second_admin(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let second_chief = member(&organization, Role::ChiefEngineer).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let set = org_rule_set(&organization).await?;

    app.post(format!("/rule-sets/{}/versions", set.id))
        .acting_as(&approver)
        .form([("document", document().as_str())])
        .await
        .assert_forbidden();

    app.post(format!("/rule-sets/{}/versions", set.id))
        .acting_as(&chief)
        .form([("document", document().as_str())])
        .await
        .assert_redirect();
    let version = RuleVersion::first_where(RuleVersion::rule_set_id.eq(set.id))
        .await?
        .unwrap();
    assert_eq!(version.status, RuleStatus::Pending);
    assert_eq!(version.proposed_by_id, chief.id);

    for (user, expected) in [(&chief, 403), (&engineer, 403)] {
        app.post(format!("/rule-versions/{}/approval", version.id))
            .acting_as(user)
            .await
            .assert_status(expected);
    }
    assert_eq!(RuleVersion::find_or_fail(version.id).await?.status, RuleStatus::Pending);

    let mut sneaky = RuleVersion::find_or_fail(version.id).await?;
    let refused = update!(sneaky {
        status: RuleStatus::Active,
        approved_by_id: chief.id,
    })
    .await;
    assert!(
        refused.is_err(),
        "the database refuses a proposer approving their own version"
    );

    app.post(format!("/rule-versions/{}/approval", version.id))
        .acting_as(&approver)
        .await
        .assert_redirect();
    let active = RuleVersion::find_or_fail(version.id).await?;
    assert_eq!(active.status, RuleStatus::Active);
    assert_eq!(active.approved_by_id, Some(approver.id));

    app.post(format!("/rule-sets/{}/versions", set.id))
        .acting_as(&second_chief)
        .form([("document", json!({ "protected": ["tests/**"] }).to_string().as_str())])
        .await
        .assert_redirect();
    let next = RuleVersion::first_where(RuleVersion::number.eq(2) & RuleVersion::rule_set_id.eq(set.id))
        .await?
        .unwrap();
    app.post(format!("/rule-versions/{}/approval", next.id))
        .acting_as(&chief)
        .await
        .assert_redirect();
    assert_eq!(RuleVersion::find_or_fail(version.id).await?.status, RuleStatus::Retired);
    assert_eq!(RuleVersion::find_or_fail(next.id).await?.status, RuleStatus::Active);
    Ok(())
}

#[laravel::test]
async fn invalid_or_edited_rules_are_refused(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let set = org_rule_set(&organization).await?;

    for bad in [
        "not json",
        r#"{"protected": ["../etc/**"]}"#,
        r#"{"checks": [{"name": "Tests", "command": ["x"]}]}"#,
        r#"{"protect": ["tests/**"]}"#,
        r#"{"data_class": "top-secret"}"#,
    ] {
        let response = app
            .post(format!("/rule-sets/{}/versions", set.id))
            .acting_as(&chief)
            .form([("document", bad)])
            .await;
        assert!(
            response.status().is_client_error() || response.status().is_redirection(),
            "{bad}: {}",
            response.status()
        );
    }
    assert_eq!(
        RuleVersion::query()
            .filter(RuleVersion::rule_set_id.eq(set.id))
            .count()
            .await?,
        0
    );

    let version = app::actions::rules::propose(&set, &chief, serde_json::from_str(&document())?, false).await?;
    let mut edited = version.document.clone();
    edited.protected.clear();
    let mut stored = version;
    update!(stored { document: edited }).await?;
    assert!(!stored.is_intact());
    assert!(app::actions::rules::combine(&[(set.clone(), stored)]).is_err());
    Ok(())
}

#[laravel::test]
async fn rule_pages_show_the_diff_and_replay_recent_runs(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    member(&organization, Role::RuleApprover).await?;
    let set = org_rule_set(&organization).await?;
    let version = app::actions::rules::propose(&set, &chief, serde_json::from_str(&document())?, false).await?;

    app.get(format!("/rule-versions/{}", version.id))
        .acting_as(&chief)
        .await
        .assert_ok()
        .assert_inertia()
        .component("RuleVersions/Show")
        .equals("canApprove", false)
        .equals("intact", true)
        .has("changes");

    app.get(format!("/rule-versions/{}/replay", version.id))
        .acting_as(&chief)
        .await
        .assert_ok()
        .assert_inertia()
        .component("RuleVersions/Replay")
        .has("replays");

    let project = common::project(&organization, std::path::Path::new("/nonexistent"), &["true"]).await?;
    let entry = |text: &[u8]| StoredEntry {
        kind: "file".into(),
        digest: tollgate_core::hash::sha256(text).to_hex(),
        size: text.len() as u64,
    };
    for path in ["src/lib.rs", "migrations/0001.sql"] {
        create!(AgentRun {
            project_id: project.id,
            requested_by_id: chief.id,
            ticket: format!("Change {path}"),
            mode: RunMode::Build,
            status: RunStatus::Delivered,
            rule_version_ids: Vec::<u64>::new(),
            agent: "command",
            base_ref: "main",
            changes: vec![StoredChange {
                path: path.into(),
                kind: StoredChangeKind::Modified,
                before: Some(entry(b"old")),
                after: Some(entry(b"new")),
            }],
            violations: Vec::<String>::new(),
        })
        .await?;
    }
    let replays = app::actions::rules::replay(&version, &[project.id]).await?;
    let blocked: Vec<&str> = replays
        .iter()
        .filter(|r| !r.passes_now)
        .map(|r| r.ticket.as_str())
        .collect();
    assert_eq!(replays.len(), 2);
    assert_eq!(blocked, ["Change migrations/0001.sql"]);

    let outsider = app::models::User::factory().create().await?;
    app.get(format!("/rule-versions/{}", version.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test]
async fn the_rules_editor_works_on_the_document_and_keeps_refusals_on_the_form(
    app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let set = org_rule_set(&organization).await?;
    let first = app::actions::rules::propose(&set, &chief, serde_json::from_str(&document())?, false).await?;
    app.post(format!("/rule-versions/{}/approval", first.id))
        .acting_as(&approver)
        .await
        .assert_redirect();

    let create = format!("/rule-sets/{}/versions/create", set.id);
    app.get(&create)
        .acting_as(&chief)
        .await
        .assert_ok()
        .assert_inertia()
        .component("RuleVersions/Create")
        .equals("document.protected", json!(["tests/**", "migrations/**"]))
        .equals("document.max_changed_files", 20)
        .equals("document.budget_cents", Value::Null)
        .equals(
            "options.agents",
            json!(["command", "claude-code", "codex", "gemini", "acp", "claude-code-local"]),
        )
        .equals("options.sandboxes", json!(["docker", "gvisor", "kata", "e2b"]))
        .equals(
            "options.data_classes",
            json!(["public", "internal", "confidential", "restricted"]),
        )
        .equals("options.approving_roles", json!(["chief_engineer", "engineer"]))
        .equals("options.severities", json!(["low", "medium", "high", "critical"]))
        .has("options.models");

    for refused in [
        r#"{"sandboxes": ["vm"]}"#,
        r#"{"review": {"require": [{"paths": ["db/**"], "role": "viewer"}]}}"#,
        r#"{"improvements": {"tests": []}}"#,
    ] {
        app.post(format!("/rule-sets/{}/versions", set.id))
            .acting_as(&chief)
            .from(&create)
            .form([("document", refused)])
            .await
            .assert_redirect_back_with_errors(&["document"]);
    }
    assert_eq!(
        RuleVersion::query()
            .filter(RuleVersion::rule_set_id.eq(set.id))
            .count()
            .await?,
        1
    );

    let mut changed: Value = serde_json::from_str(&document())?;
    changed["protected"] = json!(["tests/**"]);
    let second = app::actions::rules::propose(&set, &chief, serde_json::from_value(changed)?, false).await?;
    app.get(format!("/rule-versions/{}", second.id))
        .acting_as(&chief)
        .await
        .assert_ok()
        .assert_inertia()
        .component("RuleVersions/Show")
        .equals("before.protected", json!(["tests/**", "migrations/**"]))
        .equals("after.protected", json!(["tests/**"]))
        .has("changes");
    Ok(())
}
