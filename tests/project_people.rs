//! Acceptance: a project is for everyone in its organization until someone in charge limits
//! it, and then nobody else learns anything about it, wherever they look.

mod common;

use app::actions::rules;
use app::models::{
    AgentRun, Improvement, ImprovementKind, ImprovementState, Lesson, LessonState, Organization, PolicyRepository,
    Project, Provider, Role, RuleDocument, RuleLevel, RuleSet, RunMode, RunStatus, Scope, StudiedProject, Study, User,
};
use laravel::model::create;
use laravel::testing::prelude::*;

use common::{Scratch, member};

struct Place {
    chief: User,
    auditor: User,
    named: User,
    other: User,
    secret: Project,
    run: AgentRun,
}

async fn place(app: &Application, scratch: &mut Scratch) -> laravel::Result<Place> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let auditor = member(&organization, Role::Auditor).await?;
    let named = member(&organization, Role::Engineer).await?;
    let other = member(&organization, Role::Engineer).await?;
    let repo = common::demo_repo(scratch);
    let mut secret = common::project(&organization, &repo, &["true"]).await?;
    laravel::model::update!(secret { name: "hidden-project" }).await?;
    let run = create!(AgentRun {
        project_id: secret.id,
        requested_by_id: named.id,
        ticket: "Hidden task",
        mode: RunMode::Build,
        status: RunStatus::Failed,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        budget_reserved_cents: 0_i64,
    })
    .await?;
    app.put(format!("/projects/{}/people", secret.id))
        .acting_as(&chief)
        .json(json!({ "limited": true, "people": [named.id] }))
        .await
        .assert_redirect_to(format!("/projects/{}/edit", secret.id));
    Ok(Place {
        chief,
        auditor,
        named,
        other,
        secret: Project::find_or_fail(secret.id).await?,
        run,
    })
}

#[laravel::test(app = common::app)]
async fn nobody_else_sees_it_on_any_page(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = place(&app, &mut scratch).await?;
    assert!(here.secret.limited);
    let set = create!(RuleSet {
        organization_id: here.secret.organization_id,
        level: RuleLevel::Repo,
        project_id: here.secret.id,
        name: "Hidden rules",
    })
    .await?;
    let version = rules::propose(&set, &here.chief, RuleDocument::default(), false).await?;

    let pages = [
        "/dashboard",
        "/runs",
        "/runs/create",
        "/improvements",
        "/lessons",
        "/structure",
        "/autopilot",
        "/projects",
        "/rule-sets",
        "/people",
        "/notifications",
        "/accounts",
    ];
    for page in pages {
        app.get(page)
            .acting_as(&here.other)
            .await
            .assert_ok()
            .assert_dont_see("hidden-project")
            .assert_dont_see("Hidden task")
            .assert_dont_see("Hidden rules");
    }
    for address in [
        format!("/runs/{}", here.run.id),
        format!("/runs/{}/evidence", here.run.id),
        format!("/rule-sets/{}", set.id),
        format!("/rule-versions/{}", version.id),
    ] {
        app.get(&address).acting_as(&here.other).await.assert_not_found();
    }
    // Narrowing a page to it says the same as for a project that isn't there.
    app.get(format!("/runs?project={}", here.secret.id))
        .acting_as(&here.other)
        .await
        .assert_inertia()
        .equals("choice.missing", true);

    for person in [&here.named, &here.auditor, &here.chief] {
        app.get(format!("/runs/{}", here.run.id))
            .acting_as(person)
            .await
            .assert_ok();
        app.get("/runs").acting_as(person).await.assert_see("Hidden task");
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn nobody_else_does_anything_in_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = place(&app, &mut scratch).await?;
    let proposal = create!(Improvement {
        project_id: here.secret.id,
        kind: ImprovementKind::Test,
        provider: Provider::Sentry,
        external_id: "HIDDEN-1",
        reference: "HIDDEN-1",
        url: "",
        title: "Hidden proposal",
        task: "Hidden task",
        hidden: Vec::<String>::new(),
        digest: "0".repeat(64),
        state: ImprovementState::Proposed,
    })
    .await?;
    let lesson = create!(Lesson {
        project_id: here.secret.id,
        text: "Hidden lesson",
        state: LessonState::Kept,
    })
    .await?;
    let project = here.secret.id.to_string();
    app.post("/runs")
        .acting_as(&here.other)
        .form([
            ("project_id", project.as_str()),
            ("ticket", "Look around"),
            ("mode", "analyze"),
            ("agent", "command"),
        ])
        .await
        .assert_not_found();
    let (_, token) =
        app::actions::tokens::issue(&here.other, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns], 30).await?;
    app.post("/api/runs")
        .token(&token)
        .json(json!({ "project_id": here.secret.id, "ticket": "Look", "mode": "analyze", "agent": "command" }))
        .await
        .assert_not_found();
    app.get(format!("/api/runs/{}", here.run.id))
        .token(&token)
        .await
        .assert_not_found();
    app.post(format!("/improvements/{}/dismissal", proposal.id))
        .acting_as(&here.other)
        .form([("reason", "no")])
        .await
        .assert_not_found();
    app.delete(format!("/lessons/{}", lesson.id))
        .acting_as(&here.other)
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_whoever_is_in_charge_says_who_sees_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = place(&app, &mut scratch).await?;
    let address = format!("/projects/{}/people", here.secret.id);
    for person in [&here.named, &here.auditor] {
        app.put(&address)
            .acting_as(person)
            .json(json!({ "limited": false }))
            .await
            .assert_forbidden();
    }
    app.get(format!("/projects/{}/edit", here.secret.id))
        .acting_as(&here.chief)
        .await
        .assert_inertia()
        .equals("sees.limited", true)
        .equals("sees.may_limit", true)
        .equals("sees.people.0.always", true)
        .equals("sees.people.2.named", true)
        .equals("sees.people.3.named", false);
    // Nobody from outside the organization is named.
    let outsider = User::factory().create().await?;
    app.put(&address)
        .acting_as(&here.chief)
        .json(json!({ "limited": true, "people": [here.other.id, outsider.id] }))
        .await;
    assert_eq!(app::models::ProjectPerson::of(here.secret.id).await?, [here.other.id]);
    app.get(format!("/runs/{}", here.run.id))
        .acting_as(&here.named)
        .await
        .assert_not_found();

    app.put(&address)
        .acting_as(&here.chief)
        .json(json!({ "limited": false }))
        .await;
    app.get(format!("/runs/{}", here.run.id))
        .acting_as(&here.named)
        .await
        .assert_ok();
    Ok(())
}

// Rules for a whole organization are tried on every project's runs, and what those were for
// and which files they changed stays with those who see them.
#[laravel::test(app = common::app)]
async fn trying_rules_out_says_nothing_about_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = place(&app, &mut scratch).await?;
    let set = create!(RuleSet {
        organization_id: here.secret.organization_id,
        level: RuleLevel::Org,
        name: "Everyone",
    })
    .await?;
    let version = rules::propose(&set, &here.chief, RuleDocument::default(), false).await?;
    let mut run = AgentRun::find_or_fail(here.run.id).await?;
    laravel::model::update!(run {
        changes: Vec::<app::support::artifacts::StoredChange>::new(),
    })
    .await?;
    let replay = format!("/rule-versions/{}/replay", version.id);
    app.get(&replay).acting_as(&here.named).await.assert_see("Hidden task");
    app.get(&replay)
        .acting_as(&here.other)
        .await
        .assert_ok()
        .assert_dont_see("Hidden task")
        .assert_inertia()
        .equals("replays", json!([]));

    laravel::model::update!(app::models::RuleVersion::query().filter(app::models::RuleVersion::id.eq(version.id)) {
        status: app::models::RuleStatus::Shadow,
    })
    .await?;
    app::actions::journal::record(
        &run,
        "shadow.checked",
        json!({ "rule_version": version.id, "passed": false, "violations": ["src/hidden.rs is protected"] }),
    )
    .await?;
    let page = format!("/rule-versions/{}", version.id);
    app.get(&page)
        .acting_as(&here.named)
        .await
        .assert_inertia()
        .equals("shadow.would_block", 1);
    app.get(&page)
        .acting_as(&here.other)
        .await
        .assert_dont_see("src/hidden.rs")
        .assert_inertia()
        .equals("shadow.checked", 0);
    Ok(())
}

// A study in the sandbox is a run of one project, and its answer is about all it read.
#[laravel::test(app = common::app)]
async fn a_study_that_read_it_is_for_those_who_see_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = place(&app, &mut scratch).await?;
    let organization = Organization::find_or_fail(here.secret.organization_id).await?;
    let open = common::project(&organization, &common::demo_repo(&mut scratch), &["true"]).await?;
    let run = create!(AgentRun {
        project_id: open.id,
        requested_by_id: here.chief.id,
        ticket: "Study the structure of 2 projects",
        mode: RunMode::Analyze,
        status: RunStatus::Completed,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        findings: "The hidden one has three parts",
    })
    .await?;
    let read = |project: &Project| StudiedProject {
        id: project.id,
        folder: format!("project-{}", project.id),
        commit: None,
        rule_version_ids: Vec::new(),
    };
    create!(Study {
        organization_id: organization.id,
        requested_by_id: here.chief.id,
        projects: laravel::db::Json(vec![read(&open), read(&here.secret)]),
        agent_run_id: run.id,
    })
    .await?;
    let page = format!("/runs/{}", run.id);
    app.get(&page).acting_as(&here.other).await.assert_not_found();
    app.get(&page).acting_as(&here.named).await.assert_see("three parts");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn that_it_is_there_is_not_said_either(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = place(&app, &mut scratch).await?;
    let mut secret = here.secret.clone();
    laravel::model::update!(secret {
        team: Some("hidden-team".to_string()),
        removed_at: Some(laravel::now().timestamp()),
    })
    .await?;
    create!(PolicyRepository {
        organization_id: secret.organization_id,
        code_host: app::models::CodeHost::Local,
        repo: "rules",
        branch: "main",
        directory: "",
        files: laravel::db::Json(std::collections::BTreeMap::from([(
            "1".to_string(),
            "hidden-project.json".to_string()
        )])),
        problems: laravel::db::Json(Vec::new()),
    })
    .await?;
    app.get("/people")
        .acting_as(&here.other)
        .await
        .assert_inertia()
        .equals("organizations.0.limited", 0);
    for page in ["/notifications", "/rule-sets"] {
        app.get(page)
            .acting_as(&here.other)
            .await
            .assert_ok()
            .assert_dont_see("hidden-team")
            .assert_dont_see("hidden-project");
    }
    // A removed one says it was removed only to those who see it.
    let project = secret.id.to_string();
    let task = [
        ("project_id", project.as_str()),
        ("ticket", "Look around"),
        ("mode", "analyze"),
        ("agent", "command"),
    ];
    app.post("/runs")
        .acting_as(&here.other)
        .form(task)
        .await
        .assert_not_found();
    app.post("/runs")
        .acting_as(&here.named)
        .form(task)
        .await
        .assert_forbidden();
    Ok(())
}
