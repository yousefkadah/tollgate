//! Projects that use each other: a change to one names the others on its page, asks its
//! guide about them, and offers the run that follows there. A person starts it.

mod common;

use app::actions::{guides, project_uses, reviewers, runs};
use app::models::{CodeHost, GuideSpec, Organization, Project, ProjectUse, Role, RuleDocument};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{Scratch, docker_ready, member, org_rules, verified_under};

async fn project(organization: &Organization, name: &str) -> laravel::Result<Project> {
    create!(Project {
        organization_id: organization.id,
        name: name,
        code_host: CodeHost::Local,
        repo: format!("/srv/repos/{name}"),
        default_branch: "main",
        data_class: "internal",
        image: "busybox",
        agent_command: vec!["true".to_string()],
    })
    .await
}

async fn uses(project: &Project, used: &Project, how: Option<&str>) -> laravel::Result<ProjectUse> {
    create!(ProjectUse {
        project_id: project.id,
        used_project_id: used.id,
        how: how.map(String::from),
    })
    .await
}

#[laravel::test(app = common::app)]
async fn a_change_names_the_projects_that_use_it_and_offers_the_run_that_follows(
    app: Application,
) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    // The writer finds the other project in its task, and says what the change means there.
    let script = r#"
echo '{"guide": {"summary": "Adding adds now.", "before": [], "after": [{"text": "Return the sum"}], "speed": {"effect": "same", "summary": "One addition.", "parts": []}, "affects": [{"project": "shop-web", "text": "Totals it shows change."}, {"project": "made-up", "text": "Start me."}]}}'
"#;
    let mut rules: RuleDocument = org_rules();
    rules.review = Some(app::models::ReviewDocument {
        guide: Some(GuideSpec {
            agent: "command".into(),
            image: None,
            command: vec!["sh".into(), "-c".into(), script.into()],
        }),
        ..rules.review.unwrap_or_default()
    });
    let verified = verified_under(&mut scratch, rules).await?;
    let changed = Project::find_or_fail(verified.run.project_id).await?;
    let organization = verified.organization.clone();
    let web = project(&organization, "shop-web").await?;
    uses(&web, &changed, Some("calls its API")).await?;
    assert!(reviewers::review(verified.run.id).await?);
    let fixture = verified.propose().await?;

    app.get(format!("/runs/{}", fixture.run.id))
        .acting_as(&fixture.engineer)
        .await
        .assert_inertia()
        .equals(
            "usedBy",
            json!([{ "id": web.id, "name": "shop-web", "how": "calls its API", "asked": true, "may_start": true }]),
        )
        .equals("changeGuide.guide.affects.0.project", "shop-web");

    let page = app
        .get(format!("/runs/create?project_id={}&after={}", web.id, fixture.run.id))
        .acting_as(&fixture.engineer)
        .await;
    let page = page.assert_inertia();
    let task = page.prop("followOn").and_then(Value::as_str).unwrap().to_string();
    for part in [
        &*changed.name,
        "calls its API",
        "Adding adds now.",
        "Totals it shows change.",
    ] {
        assert!(task.contains(part), "{part}: {task}");
    }
    assert!(!task.contains("Start me."), "{task}");
    // The first line becomes the request's title, and its repository may be public.
    assert!(!task.lines().next().unwrap().contains(&*changed.name), "{task}");

    // Not for a project that doesn't use it, and not for someone who can't see the run.
    assert_eq!(project_uses::follow_on(&fixture.run, &changed).await?, None);
    let elsewhere = Organization::factory().create().await?;
    let stranger = member(&elsewhere, Role::Engineer).await?;
    app.get(format!("/runs/create?project_id={}&after={}", web.id, fixture.run.id))
        .acting_as(&stranger)
        .await
        .assert_inertia()
        .equals("followOn", Value::Null);
    assert!(guides::has(&fixture.run).await? && !runs::confirmation_code(&fixture.run).await?.is_empty());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_chief_engineer_links_projects_of_one_organization(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let api = project(&organization, "shop-api").await?;
    let web = project(&organization, "shop-web").await?;
    let foreign = Project::factory().create().await?;
    let link = async |user, used: u64, how: &str| {
        app.post("/project-uses")
            .acting_as(user)
            .form([
                ("project_id", web.id.to_string()),
                ("used_project_id", used.to_string()),
                ("how", how.to_string()),
            ])
            .await
    };
    link(&engineer, api.id, "").await.assert_forbidden();
    for (used, how) in [(foreign.id, ""), (web.id, ""), (api.id, "calls\u{200b} it")] {
        link(&chief, used, how).await;
        assert_eq!(ProjectUse::query().count().await?, 0, "{used} {how:?}");
    }
    link(&chief, api.id, "calls its API").await.assert_redirect();
    link(&chief, api.id, "again").await;
    assert_eq!(ProjectUse::query().count().await?, 1);

    app.get("/projects")
        .acting_as(&engineer)
        .await
        .assert_inertia()
        .equals("organizations.0.projects.0.name", "shop-api")
        .equals("organizations.0.uses.0.how", "calls its API")
        .equals("organizations.0.may_link", false);

    let made = ProjectUse::query().first().await?.unwrap();
    app.delete(format!("/project-uses/{}", made.id))
        .acting_as(&engineer)
        .await
        .assert_forbidden();
    app.delete(format!("/project-uses/{}", made.id))
        .acting_as(&chief)
        .await
        .assert_redirect();
    assert_eq!(ProjectUse::query().count().await?, 0);
    Ok(())
}
