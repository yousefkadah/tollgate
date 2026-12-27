mod common;

use app::models::{
    AgentRun, Organization, Project, ProjectPerson, Role, RuleDocument, RuleLevel, RuleSet, RuleStatus, RuleVersion,
    RunMode, RunStatus,
};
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

    // Runs on code above the version's limit wouldn't have started.
    let public = RuleDocument {
        writable: Some(vec!["**".into()]),
        ..up_to("public")
    };
    let public = app::actions::rules::propose(&set, &chief, public, false).await?;
    let replays = app::actions::rules::replay(&public, &[project.id]).await?;
    assert_eq!(replays.len(), 2);
    for replay in replays {
        assert!(replay.passed_then && !replay.passes_now);
        assert_eq!(
            replay.violations,
            ["The rules allow runs on public code at most, and this project is internal."]
        );
    }

    let outsider = app::models::User::factory().create().await?;
    app.get(format!("/rule-versions/{}", version.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    Ok(())
}

/// A project of `organization` whose code is `data_class`.
async fn classed(organization: &Organization, name: &str, data_class: &str) -> laravel::Result<Project> {
    let mut project = common::project(organization, std::path::Path::new("/nonexistent"), &["true"]).await?;
    update!(project {
        name: name,
        data_class: data_class,
    })
    .await?;
    Ok(project)
}

fn up_to(data_class: &str) -> RuleDocument {
    RuleDocument {
        data_class: Some(data_class.into()),
        ..RuleDocument::default()
    }
}

// A limit on how sensitive the code may be refuses every run of a project above it, so whoever
// approves one is told which projects those are, before and not after.
#[laravel::test(app = common::app)]
async fn a_version_names_the_projects_it_would_stop_before_anyone_approves_it(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    common::active_rules(&organization, common::org_rules()).await?;
    let site = classed(&organization, "site", "public").await?;
    let shop = classed(&organization, "shop", "internal").await?;
    // Nobody can say what this is, so it counts as the most sensitive.
    let vault = classed(&organization, "vault", "secret").await?;
    let mut hidden = classed(&organization, "hidden", "internal").await?;
    update!(hidden { limited: true }).await?;
    create!(ProjectPerson {
        project_id: hidden.id,
        user_id: chief.id,
    })
    .await?;
    let mut gone = classed(&organization, "gone", "internal").await?;
    update!(gone {
        removed_at: laravel::now()
    })
    .await?;
    classed(&Organization::factory().create().await?, "elsewhere", "internal").await?;

    let set = org_rule_set(&organization).await?;
    let version = app::actions::rules::propose(&set, &chief, up_to("public"), false).await?;
    let page = format!("/rule-versions/{}", version.id);
    let of = |project: &Project, data_class: &str, stopped: bool| json!({ "id": project.id, "name": project.name, "data_class": data_class, "stopped": stopped });
    app.get(&page).acting_as(&approver).await.assert_inertia().equals(
        "reach",
        json!({
            "limit": "public",
            "projects": [
                of(&hidden, "internal", true),
                of(&shop, "internal", true),
                of(&site, "public", false),
                of(&vault, "restricted", true),
            ],
        }),
    );
    // What someone doesn't see isn't named to them.
    app.get(&page)
        .acting_as(&engineer)
        .await
        .assert_dont_see("hidden")
        .assert_see("shop");

    // It says what then happens.
    let refused = async |project: &Project| -> laravel::Result<bool> {
        let rules = app::actions::rules::combine(&app::actions::rules::in_force(project).await?)?;
        Ok(app::actions::budgets::allowed_class(project, &rules).is_err())
    };
    for project in [&site, &shop, &vault] {
        assert!(!refused(project).await?, "{}", project.name);
    }
    app.post(format!("{page}/approval"))
        .acting_as(&approver)
        .await
        .assert_redirect();
    assert!(!refused(&site).await?);
    assert!(refused(&shop).await? && refused(&vault).await?);

    // Nothing is stopped twice: a next version with the same limit changes nothing for them.
    let next = app::actions::rules::propose(&set, &chief, up_to("public"), false).await?;
    app.get(format!("/rule-versions/{}", next.id))
        .acting_as(&approver)
        .await
        .assert_inertia()
        .equals("reach", json!(null));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_limit_that_every_project_is_under_is_no_news(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    classed(&organization, "shop", "internal").await?;
    let vault = classed(&organization, "vault", "restricted").await?;
    let set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Repo,
        project_id: vault.id,
        name: "The vault",
    })
    .await?;
    for (document, reach) in [
        (up_to("restricted"), json!(null)),
        (RuleDocument::default(), json!(null)),
        // Only the project the rules are for.
        (
            up_to("internal"),
            json!({
                "limit": "internal",
                "projects": [{ "id": vault.id, "name": "vault", "data_class": "restricted", "stopped": true }],
            }),
        ),
    ] {
        let version = app::actions::rules::propose(&set, &chief, document, false).await?;
        app.get(format!("/rule-versions/{}", version.id))
            .acting_as(&chief)
            .await
            .assert_inertia()
            .equals("reach", reach);
    }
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
