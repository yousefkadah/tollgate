mod common;

use std::path::Path;

use app::actions::{rule_packs, rules};
use app::models::{Organization, Role, RuleDocument, RuleSet, RuleStatus, RuleVersion};
use laravel::testing::prelude::*;
use tollgate_core::hash::sha256;
use tollgate_core::scope;
use tollgate_core::tree::{Change, ChangeKind, Entry, EntryKind};

use common::{active_rules, member, org_rules};

fn added(path: &str) -> Change {
    Change {
        path: path.into(),
        kind: ChangeKind::Added,
        before: None,
        after: Some(Entry {
            kind: EntryKind::File { executable: false },
            digest: sha256(b"changed"),
            size: 7,
        }),
    }
}

#[laravel::test(app = common::app)]
async fn each_pack_only_adds_restrictions_once_a_second_admin_approves_it(app: Application) -> laravel::Result<()> {
    let packs = rule_packs::all()?;
    let slugs: Vec<&str> = packs.iter().map(|pack| pack.slug.as_str()).collect();
    assert_eq!(slugs, ["payments", "healthcare", "infrastructure", "open-source"]);

    for pack in packs {
        let organization = Organization::factory().create().await?;
        active_rules(&organization, org_rules()).await?;
        let chief = member(&organization, Role::ChiefEngineer).await?;
        let approver = member(&organization, Role::RuleApprover).await?;
        let project = common::project(&organization, Path::new("/nonexistent"), &["true"]).await?;
        let before = rules::combine(&rules::in_force(&project).await?)?;
        assert!(scope::check(&before.scope, &[added(".github/workflows/ci.yml")]).passed());

        app.post(format!("/organizations/{}/rule-packs", organization.id))
            .acting_as(&chief)
            .form([("pack", pack.slug.as_str())])
            .await
            .assert_redirect();
        let set = RuleSet::first_where(
            RuleSet::organization_id.eq(organization.id) & RuleSet::name.eq(format!("{} pack", pack.name)),
        )
        .await?
        .unwrap();
        let version = RuleVersion::first_where(RuleVersion::rule_set_id.eq(set.id))
            .await?
            .unwrap();
        assert_eq!(version.status, RuleStatus::Pending, "{}", pack.slug);
        assert_eq!(
            rules::combine(&rules::in_force(&project).await?)?.fingerprint,
            before.fingerprint
        );

        app.post(format!("/rule-versions/{}/approval", version.id))
            .acting_as(&approver)
            .await
            .assert_redirect();
        let after = rules::combine(&rules::in_force(&project).await?)?;
        assert!(
            !scope::check(&after.scope, &[added(".github/workflows/ci.yml")]).passed(),
            "{} protects the workflows",
            pack.slug
        );
        assert!(
            scope::check(&after.scope, &[added("src/lib.rs")]).passed(),
            "{}",
            pack.slug
        );
        assert!(
            !scope::check(&after.scope, &[added("tests/add.rs")]).passed(),
            "{}",
            pack.slug
        );
        assert_eq!(
            after.checks, before.checks,
            "{} keeps the organization's checks",
            pack.slug
        );
        assert!(
            after.max_data_class.is_some() && !after.requester_may_approve,
            "{}",
            pack.slug
        );
    }
    Ok(())
}

// Few projects keep such code in a folder of exactly that name.
#[laravel::test(app = common::app)]
async fn packs_know_their_files_by_name_wherever_they_are(_app: Application) -> laravel::Result<()> {
    for (slug, refused, allowed) in [
        (
            "healthcare",
            vec![
                "src/phi/export.rs",
                "PHI/export.rs",
                "src/phi.rs",
                "app/phi_export.py",
                "app/services/patient-phi/read.ts",
                "app/export.phi.ts",
                "src/consent.rs",
                "app/Models/PatientConsent.php",
                "src/consents/store.rs",
                "lib/audit_log.dart",
                "src/auditing/mod.rs",
                "app/AuditTrail.php",
                "docs/hipaa.md",
            ],
            vec!["src/graphics/draw.rs", "docs/philosophy.md", "src/dolphin.rs"],
        ),
        (
            "payments",
            vec![
                "src/ledger.rs",
                "app/Models/LedgerEntry.php",
                "src/settlements/run.rs",
                "src/pci.rs",
                "lib/card_pci.rb",
            ],
            vec!["src/pcie_driver.rs"],
        ),
        (
            "infrastructure",
            vec![
                "modules/iam.tf",
                "iam_roles.tf",
                "prod.tfvars",
                "charts/values-prod.yaml",
                "compose.production.yaml",
                "envs/production/main.tf",
            ],
            vec!["src/products.rs", "docs/diameter.md", "charts/values-staging.yaml"],
        ),
    ] {
        let organization = Organization::factory().create().await?;
        let project = common::project(&organization, Path::new("/nonexistent"), &["true"]).await?;
        let pack = rule_packs::all()?.into_iter().find(|pack| pack.slug == slug).unwrap();
        active_rules(
            &organization,
            RuleDocument {
                writable: Some(vec!["**".into()]),
                protected: pack.rules.protected,
                ..org_rules()
            },
        )
        .await?;
        let scope = rules::combine(&rules::in_force(&project).await?)?.scope;
        for path in refused {
            assert!(!scope::check(&scope, &[added(path)]).passed(), "{slug}: {path}");
        }
        for path in allowed {
            assert!(scope::check(&scope, &[added(path)]).passed(), "{slug}: {path}");
        }
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_people_who_propose_rules_can_add_a_pack_and_only_once(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let outsider = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    let url = format!("/organizations/{}/rule-packs", organization.id);

    for user in [&approver, &engineer] {
        app.post(&url)
            .acting_as(user)
            .form([("pack", "payments")])
            .await
            .assert_forbidden();
    }
    // Other organizations are not revealed.
    app.post(&url)
        .acting_as(&outsider)
        .form([("pack", "payments")])
        .await
        .assert_not_found();
    app.post(&url)
        .acting_as(&chief)
        .form([("pack", "anything-goes")])
        .await
        .assert_invalid(&["pack"]);
    app.post(&url)
        .acting_as(&chief)
        .form([("pack", "payments")])
        .await
        .assert_redirect();
    app.post(&url)
        .acting_as(&chief)
        .form([("pack", "payments")])
        .await
        .assert_invalid(&["pack"]);
    assert_eq!(
        RuleSet::query()
            .filter(RuleSet::organization_id.eq(organization.id))
            .count()
            .await?,
        1
    );

    app.get("/rule-sets")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .has_count("packs", 4)
        .has_count("organizations", 1);
    app.get("/rule-sets")
        .acting_as(&engineer)
        .await
        .assert_inertia()
        .has_count("packs", 4)
        .has_count("organizations", 0);
    Ok(())
}

// The packs are made for a kind of work, and what they say about the code's sensitivity can stop
// every project someone has. The card says so before the pack is added.
#[laravel::test(app = common::app)]
async fn a_pack_names_the_projects_it_would_stop(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    active_rules(&organization, org_rules()).await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    // Projects are internal unless someone says otherwise.
    let project = common::project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    let stopped = json!([{ "organization": organization.id, "projects": [{ "id": project.id, "name": "demo" }] }]);

    app.get("/rule-sets")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("packs.0.slug", "payments")
        .equals("packs.0.stops", json!([]))
        .equals("packs.3.slug", "open-source")
        .equals("packs.3.stops", stopped);
    // Someone who can't add one isn't told what it would do.
    app.get("/rule-sets")
        .acting_as(&engineer)
        .await
        .assert_inertia()
        .equals("packs.3.stops", json!([]));
    Ok(())
}
