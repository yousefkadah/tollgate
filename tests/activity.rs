//! Acceptance: one page says who did what, for whoever may read the journal, and shows when
//! the journal was changed.

mod common;

use app::models::{Organization, OrganizationEvent, Role, User};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{Scratch, awaiting_approval, member, waiting_workflow};

async fn entries(app: &Application, person: &User, address: &str) -> Vec<(String, Option<String>)> {
    let page = app.get(address).acting_as(person).await;
    let props = Value::Object(page.assert_ok().assert_inertia().page().props.clone());
    props["activity"]["entries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["kind"].as_str().unwrap_or_default().to_string(),
                entry["by"]["name"].as_str().map(String::from),
            )
        })
        .collect()
}

#[laravel::test(app = common::app)]
async fn it_says_who_did_what_newest_first(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;
    let _workflow = waiting_workflow(&app, &fixture.run, &fixture.candidate).await;
    app.post(format!("/runs/{}/decline", fixture.run.id))
        .acting_as(&chief)
        .form([("reason", "Not this way")])
        .await
        .assert_redirect();
    app.put(format!("/organizations/{}/budget", fixture.organization.id))
        .acting_as(&chief)
        .form([("monthly_dollars", "50")])
        .await
        .assert_redirect();

    let all = entries(&app, &chief, "/activity").await;
    assert_eq!(all[0], ("budget.changed".to_string(), Some(chief.name.clone())));
    assert_eq!(all[1], ("declined".to_string(), Some(chief.name.clone())));

    let runs = entries(&app, &chief, "/activity?about=runs").await;
    assert_eq!(runs[0].0, "declined");
    assert!(runs.iter().all(|(kind, _)| kind != "budget.changed"));
    let connections = entries(&app, &chief, "/activity?about=connections").await;
    assert_eq!(connections.len(), 1);
    let project = entries(&app, &chief, &format!("/activity?project={}", fixture.run.project_id)).await;
    assert!(project.iter().any(|(kind, _)| kind == "declined"));
    assert!(project.iter().all(|(kind, _)| kind != "budget.changed"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn older_entries_come_page_by_page(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let auditor = member(&organization, Role::Auditor).await?;
    for number in 0..100 {
        app::actions::journal::record_organization(organization.id, "budget.changed", json!({ "to": number })).await?;
    }
    let mut address = "/activity".to_string();
    let mut seen = Vec::new();
    for _ in 0..3 {
        let page = app.get(&address).acting_as(&auditor).await;
        let props = Value::Object(page.assert_ok().assert_inertia().page().props.clone());
        for entry in props["activity"]["entries"].as_array().unwrap() {
            seen.push(entry["detail"]["to"].as_u64().unwrap());
        }
        match props["activity"]["before"].as_str() {
            Some(before) => address = format!("/activity?before={}", before.replace('+', "%2B")),
            None => break,
        }
    }
    let expected: Vec<u64> = (0..100).rev().collect();
    assert_eq!(seen, expected);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_who_may_read_the_journal_sees_it(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let auditor = member(&organization, Role::Auditor).await?;
    app::actions::journal::record_organization(organization.id, "budget.changed", json!({ "to": 5 })).await?;
    let elsewhere = Organization::factory().create().await?;
    let stranger = member(&elsewhere, Role::ChiefEngineer).await?;

    assert_eq!(entries(&app, &auditor, "/activity").await.len(), 1);
    assert_eq!(entries(&app, &engineer, "/activity").await, []);
    let asked = format!("/activity?organization={}", organization.id);
    assert_eq!(entries(&app, &stranger, &asked).await, []);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_changed_journal_is_said_so(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let auditor = member(&organization, Role::Auditor).await?;
    for number in 0..3 {
        app::actions::journal::record_organization(organization.id, "budget.changed", json!({ "to": number })).await?;
    }
    let check = async || {
        app.get("/activity")
            .acting_as(&auditor)
            .await
            .assert_inertia()
            .load_deferred_props()
            .await
    };
    check().await.equals("check.whole", true);
    update!(OrganizationEvent::query().filter(OrganizationEvent::seq.eq(1)) {
        payload: "{\"to\":999}",
    })
    .await?;
    check().await.equals("check.whole", false);
    Ok(())
}
