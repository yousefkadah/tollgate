//! Changing a project, removing it, and bringing it back. Someone alone changes one in the
//! console; in a team whoever runs Tollgate does, since the image decides what the checks
//! run in. A run keeps the image it started with.

mod common;

use app::actions::runs::{self, NewRun};
use app::actions::{evidence, journal, projects};
use app::models::{
    AgentRun, CodeHost, Organization, OrganizationEvent, Project, ProjectUse, Role, RuleLevel, RuleSet, RunMode,
    RunStatus, TicketWatch, User,
};
use laravel::model::{create, update};
use laravel::process;
use laravel::testing::prelude::*;
use laravel::workflow;
use serde_json::{Value, json};

use common::{IMAGE, Scratch, active_rules, awaiting_approval, demo_repo, git, member, org_rules};

const NODE: &str = "node:24-bookworm-slim";

fn digest(c: &str) -> String {
    format!("sha256:{}", c.repeat(64))
}

async fn journaled(organization_id: u64, kind: &str) -> laravel::Result<Option<Value>> {
    let event = OrganizationEvent::query()
        .filter(OrganizationEvent::organization_id.eq(organization_id) & OrganizationEvent::kind.eq(kind))
        .order_by(OrganizationEvent::seq.desc())
        .first()
        .await?;
    Ok(event.map(|event| serde_json::from_str(&event.payload)).transpose()?)
}

/// Someone alone, with a project in a folder and the rule set it came with.
async fn alone(scratch: &mut Scratch) -> laravel::Result<(User, Project)> {
    let organization = Organization::factory().create().await?;
    let person = member(&organization, Role::ChiefEngineer).await?;
    let repo = demo_repo(scratch);
    git(&repo, &["branch", "develop"]);
    let project = common::project(&organization, &repo, &["true"]).await?;
    create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Repo,
        project_id: project.id,
        name: "demo",
    })
    .await?;
    Ok((person, project))
}

fn build(ticket: &str) -> NewRun {
    NewRun {
        ticket: ticket.into(),
        mode: RunMode::Build,
        agent: "command".into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
        security: Vec::new(),
    }
}

#[laravel::test(app = common::app)]
async fn someone_alone_changes_a_projects_image_branch_and_name(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (person, project) = alone(&mut scratch).await?;
    let page = format!("/projects/{}/edit", project.id);
    app.get(&page)
        .acting_as(&person)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Projects/Edit")
        .equals("project.image", IMAGE)
        .equals("refusal", Value::Null);

    let docker = process::fake()
        .with("docker image inspect *", format!("[\"node@{}\"]\n", digest("c")))
        .prevent_stray_processes();
    let change = async |name: &str, branch: &str, image: &str| {
        app.put(format!("/projects/{}", project.id))
            .from(&page)
            .acting_as(&person)
            .form([("name", name), ("branch", branch), ("image", image)])
            .await
    };
    // Only the name: the image stays exactly as it was, not pinned again.
    change("adder", "main", IMAGE).await.assert_redirect_to(&page);
    assert_eq!(Project::find_or_fail(project.id).await?.image, IMAGE);
    drop(docker);

    let _docker = process::fake().with("docker image inspect *", format!("[\"node@{}\"]\n", digest("c")));
    change("adder", "develop", NODE).await.assert_redirect_to(&page);
    let changed = Project::find_or_fail(project.id).await?;
    assert_eq!(changed.name, "adder");
    assert_eq!(changed.default_branch, "develop");
    assert_eq!(changed.image, format!("{NODE}@{}", digest("c")));
    let set = RuleSet::first_where(RuleSet::project_id.eq(project.id)).await?.unwrap();
    assert_eq!(set.name, "adder");

    let said = journaled(project.organization_id, "project.changed").await?.unwrap();
    assert_eq!(said["before"]["image"], IMAGE);
    assert_eq!(said["after"]["image"], changed.image);
    assert_eq!(said["by"]["id"], json!(person.id));
    journal::verify_organization(project.organization_id).await?;

    // A slip changes nothing and is explained beside its field.
    let other = common::project(&project.load_organization().await?, "/srv/other".as_ref(), &["true"]).await?;
    for (field, name, branch, image) in [
        ("name", other.name.as_str(), "develop", IMAGE),
        ("branch", "adder", "no-such-branch", IMAGE),
        ("branch", "adder", "--upload-pack=x", IMAGE),
        ("image", "adder", "develop", "--privileged"),
    ] {
        change(name, branch, image)
            .await
            .assert_redirect_back_with_errors(&[field]);
    }
    assert_eq!(Project::find_or_fail(project.id).await?.image, changed.image);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn in_a_team_whoever_runs_tollgate_changes_a_project(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (chief, project) = alone(&mut scratch).await?;
    let organization = project.load_organization().await?;
    let engineer = member(&organization, Role::Engineer).await?;

    let form = [("name", "demo"), ("branch", "main"), ("image", NODE)];
    app.put(format!("/projects/{}", project.id))
        .acting_as(&chief)
        .form(form)
        .await
        .assert_forbidden();
    let page = app
        .get(format!("/projects/{}/edit", project.id))
        .acting_as(&chief)
        .await;
    let why = page.assert_ok().assert_inertia().prop("refusal").cloned().unwrap();
    assert!(why.as_str().unwrap().contains("tollgate:change-project"), "{why}");
    app.get(format!("/projects/{}/edit", project.id))
        .acting_as(&engineer)
        .await
        .assert_forbidden();

    let _docker = process::fake().with("docker image inspect *", format!("[\"node@{}\"]\n", digest("d")));
    let command = |rest: &str| format!("tollgate:change-project {} demo {rest}", organization.slug);
    for refused in ["--data-class secret", "--branch=-x", "--image --privileged@sha256:0"] {
        app.command(&command(refused)).await.assert_failed();
    }
    app.command(&command(&format!("--image {NODE} --data-class restricted")))
        .await
        .assert_successful();
    let changed = Project::find_or_fail(project.id).await?;
    assert_eq!(changed.image, format!("{NODE}@{}", digest("d")));
    assert_eq!(changed.data_class, "restricted");
    assert_eq!(changed.default_branch, "main");
    let said = journaled(organization.id, "project.changed").await?.unwrap();
    assert_eq!(said["by"], Value::Null);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_run_keeps_the_image_it_started_with(_app: Application) -> laravel::Result<()> {
    let _workflows = workflow::fake();
    let mut scratch = Scratch::new();
    let (person, mut project) = alone(&mut scratch).await?;
    active_rules(&project.load_organization().await?, org_rules()).await?;
    let before = runs::submit(&project, &person, build("Fix add")).await?;

    // Its branch can't move while a change is still to go there; its image can.
    let settings = projects::Settings {
        default_branch: "develop".into(),
        ..projects::Settings::of(&project)
    };
    let refused = projects::change(&mut project, settings, None).await?.unwrap_err();
    assert!(refused.reason().contains("1 change still goes to main"));
    let image = format!("{NODE}@{}", digest("e"));
    let settings = projects::Settings {
        image: image.clone(),
        ..projects::Settings::of(&project)
    };
    assert_eq!(projects::change(&mut project, settings, None).await?, Ok(true));

    let after = runs::submit(&project, &person, build("Fix add again")).await?;
    let project = Project::find_or_fail(project.id).await?;
    let before = AgentRun::find_or_fail(before.id).await?;
    assert_eq!(before.image_in(&project), IMAGE);
    assert_eq!(AgentRun::find_or_fail(after.id).await?.image_in(&project), image);
    assert_eq!(evidence::agent(&before, &project).await?["image"], IMAGE);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn nothing_starts_in_a_removed_project_until_it_is_brought_back(app: Application) -> laravel::Result<()> {
    let _workflows = workflow::fake();
    let mut scratch = Scratch::new();
    let (chief, project) = alone(&mut scratch).await?;
    let organization = project.load_organization().await?;
    active_rules(&organization, org_rules()).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let other = create!(Project {
        organization_id: organization.id,
        name: "other",
        code_host: CodeHost::Local,
        repo: "/srv/other",
        default_branch: "main",
        data_class: "internal",
        image: IMAGE,
        agent_command: vec!["true".to_string()],
    })
    .await?;
    create!(ProjectUse {
        project_id: project.id,
        used_project_id: other.id
    })
    .await?;
    let done = create!(AgentRun {
        project_id: project.id,
        requested_by_id: engineer.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Delivered,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
    })
    .await?;

    let path = format!("/projects/{}", project.id);
    app.delete(&path).acting_as(&engineer).await.assert_forbidden();
    app.delete(&path)
        .acting_as(&chief)
        .await
        .assert_redirect_to("/projects");
    app.get("/projects")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("organizations.0.projects.0.name", "other")
        .missing("organizations.0.projects.1")
        .equals("organizations.0.uses", json!([]))
        .equals("organizations.0.removed.0.name", "demo");
    app.get("/runs/create")
        .acting_as(&engineer)
        .await
        .assert_inertia()
        .equals("projects.0.name", "other")
        .missing("projects.1");
    // What it did stays where it was.
    app.get("/runs")
        .acting_as(&engineer)
        .await
        .assert_inertia()
        .equals("runs.0.id", done.id);
    app.get(format!("/runs/{}", done.id))
        .acting_as(&engineer)
        .await
        .assert_ok();

    // Neither a person nor Tollgate itself starts anything there.
    app.post("/runs")
        .acting_as(&engineer)
        .form([
            ("project_id", project.id.to_string()),
            ("ticket", "Fix add".into()),
            ("mode", "build".into()),
            ("agent", "command".into()),
        ])
        .await
        .assert_forbidden();
    let refused = runs::submit(&project, &engineer, build("Fix add")).await.unwrap_err();
    assert_eq!(refused.status().as_u16(), 409);
    assert_eq!(AgentRun::query().count().await?, 1);

    app.post(format!("{path}/restoration"))
        .acting_as(&engineer)
        .await
        .assert_forbidden();
    app.post(format!("{path}/restoration"))
        .acting_as(&chief)
        .await
        .assert_redirect_to("/projects");
    runs::submit(&project, &engineer, build("Fix add")).await?;
    for kind in ["project.removed", "project.restored"] {
        let said = journaled(organization.id, kind).await?.unwrap();
        assert_eq!(said["project"]["name"], "demo", "{kind}");
        assert_eq!(said["by"]["id"], json!(chief.id), "{kind}");
    }

    // Whoever runs Tollgate can do the same, once nothing is under way.
    let command = format!("tollgate:remove-project {} demo", organization.slug);
    app.command(&command)
        .await
        .assert_failed()
        .assert_error_output_contains("1 change is open");
    update!(AgentRun::query() { status: RunStatus::Failed }).await?;
    app.command(&command).await.assert_successful();
    assert!(Project::find_or_fail(project.id).await?.removed_at.is_some());
    app.command(&format!("{command} --undo")).await.assert_successful();
    assert!(Project::find_or_fail(project.id).await?.removed_at.is_none());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_project_with_a_change_waiting_is_not_removed(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;
    app.delete(format!("/projects/{}", fixture.run.project_id))
        .acting_as(&chief)
        .await;
    let project = Project::find_or_fail(fixture.run.project_id).await?;
    assert!(project.removed_at.is_none());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn marked_tickets_of_a_removed_project_are_not_read(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (person, mut project) = alone(&mut scratch).await?;
    create!(TicketWatch {
        project_id: project.id,
        started_by_id: person.id,
        provider: app::models::Provider::Github,
        place: "acme/api",
        agent: "command",
    })
    .await?;
    projects::remove(&mut project, Some(&person)).await?.unwrap();
    let checked = app::actions::marked_tickets::check_all().await?;
    assert!(checked.failed.is_empty(), "{:?}", checked.failed);
    let watch = TicketWatch::query().first().await?.unwrap();
    assert!(watch.checked_at.is_none());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_removed_projects_name_is_still_taken(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (person, mut project) = alone(&mut scratch).await?;
    projects::remove(&mut project, Some(&person)).await?.unwrap();
    let folder = project.repo.clone();
    let page = format!("/organizations/{}/projects/create", project.organization_id);
    app.post(format!("/organizations/{}/projects", project.organization_id))
        .from(&page)
        .acting_as(&person)
        .form([
            ("host", "local"),
            ("repo", folder.as_str()),
            ("name", "demo"),
            ("branch", "main"),
            ("check", "true"),
            ("image", IMAGE),
        ])
        .await
        .assert_redirect_back_with_errors(&["name"]);
    assert_eq!(Project::query().count().await?, 1);
    Ok(())
}
