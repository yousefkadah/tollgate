use laravel::db::seeder;
use laravel::model::create;

use crate::models::{
    CheckSpec, Membership, Organization, Role, RuleDocument, RuleLevel, RuleSet, RuleStatus, RuleVersion, User,
};

/// A demo organization: one person in each role (password `password`) and organization
/// rules that protect tests and migrations. Add a project with your own repository from
/// the console to start runs.
#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme",
    })
    .await?;

    let mut people = Vec::new();
    for (name, email, role) in [
        ("Casey Chief", "chief@example.com", Role::ChiefEngineer),
        ("Riley Rules", "rules@example.com", Role::RuleApprover),
        ("Emery Engineer", "engineer@example.com", Role::Engineer),
        ("Vic Viewer", "viewer@example.com", Role::Viewer),
        ("Avery Auditor", "auditor@example.com", Role::Auditor),
    ] {
        let user = create!(User::factory() { name: name, email: email }).await?;
        create!(Membership {
            organization_id: organization.id,
            user_id: user.id,
            role,
        })
        .await?;
        people.push(user);
    }

    let rules = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: "Acme engineering rules",
    })
    .await?;
    let document = RuleDocument {
        writable: Some(vec!["**".into()]),
        protected: vec!["tests/**".into(), "migrations/**".into(), ".github/**".into()],
        max_changed_files: Some(30),
        checks: vec![CheckSpec {
            name: "tests".into(),
            command: vec!["sh".into(), "-c".into(), "make test".into()],
        }],
        ..RuleDocument::default()
    };
    let fingerprint = document.fingerprint();
    create!(RuleVersion {
        rule_set_id: rules.id,
        number: 1,
        document,
        fingerprint,
        status: RuleStatus::Active,
        proposed_by_id: people[0].id,
        approved_by_id: people[1].id,
        activated_at: laravel::now(),
    })
    .await?;

    Ok(())
}
