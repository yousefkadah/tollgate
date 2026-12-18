mod common;

use std::path::Path;

use app::actions::{rule_packs, rules};
use app::models::{Organization, Role, RuleSet, RuleStatus, RuleVersion};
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
