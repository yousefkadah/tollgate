//! Acceptance: where the rules name an agent that studies projects, it does so in
//! Tollgate's sandbox, as a run that can change nothing, under the strictest of the rules
//! of every project it reads.

mod common;

use app::actions::rules;
use app::actions::runs::RunDirs;
use app::models::{
    AgentRun, GuideSpec, Organization, Project, Role, RuleDocument, RuleLevel, RuleSet, RuleStatus, RuleVersion,
    RunMode, RunStatus, Study, User,
};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{IMAGE, Scratch, active_rules, demo_repo, docker_ready, member, org_rules, project, unique_dir};

/// Answers only if it was given both projects and the task that names them.
const STUDIES: &str = r#"
[ -f demo/src/lib.rs ] && [ -f shop-web/src/lib.rs ] || { echo 'a project is missing'; exit 0; }
case "$TOLLGATE_TICKET" in *'- demo'*'- shop-web'*) ;; *) echo 'the task is missing'; exit 0;; esac
printf '%s\n' '{"structure": {"summary": "Two that add.", "projects": [{"project": "demo", "about": "It adds.", "parts": []}], "suggestions": [{"project": "shop-web", "title": "Ask for the sum", "why": "It adds again.", "change": "Call it.", "size": "small", "places": [{"path": "src/lib.rs", "line": 1}, {"path": "src/made-up.rs"}]}]}}'
"#;

fn local_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

fn studied_by(script: &str) -> Option<GuideSpec> {
    Some(GuideSpec {
        agent: "command".into(),
        image: Some(IMAGE.into()),
        command: vec!["sh".into(), "-c".into(), script.into()],
    })
}

struct Place {
    organization: Organization,
    demo: Project,
    web: Project,
    person: User,
}

async fn place(scratch: &mut Scratch, document: RuleDocument) -> laravel::Result<Place> {
    let organization = Organization::factory().create().await?;
    active_rules(&organization, document).await?;
    let repo = demo_repo(scratch);
    let demo = project(&organization, &repo, &["true"]).await?;
    let web = create!(Project {
        organization_id: organization.id,
        name: "shop-web",
        code_host: demo.code_host,
        repo: demo_repo(scratch).display().to_string(),
        default_branch: "main",
        data_class: "internal",
        image: IMAGE,
        agent_command: vec!["true".to_string()],
    })
    .await?;
    Ok(Place {
        person: member(&organization, Role::Engineer).await?,
        organization,
        demo,
        web,
    })
}

/// Rules of `project`'s own, on top of its organization's.
async fn own_rules(place: &Place, project: &Project, document: RuleDocument) -> laravel::Result<()> {
    let set = create!(RuleSet {
        organization_id: place.organization.id,
        level: RuleLevel::Repo,
        name: format!("{} rules", project.name),
        project_id: Some(project.id),
    })
    .await?;
    let fingerprint = document.fingerprint();
    create!(RuleVersion {
        rule_set_id: set.id,
        number: 1,
        document,
        fingerprint,
        status: RuleStatus::Active,
        shadow: false,
        proposed_by_id: place.person.id,
    })
    .await?;
    Ok(())
}

async fn ask(app: &Application, place: &Place, user: &User) -> TestResponse {
    app.post("/studies")
        .acting_as(user)
        .json(json!({
            "organization_id": place.organization.id.to_string(),
            "projects": [place.demo.id.to_string(), place.web.id.to_string()],
            "place": "sandbox",
        }))
        .await
}

#[laravel::test(app = local_app)]
async fn the_agent_the_rules_name_studies_the_projects_in_the_sandbox(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(
        &mut scratch,
        RuleDocument {
            study: studied_by(STUDIES),
            ..org_rules()
        },
    )
    .await?;
    app.get("/structure")
        .acting_as(&place.person)
        .await
        .assert_inertia()
        .equals("organizations.0.readable", json!([]))
        .equals("organizations.0.sandboxed", json!([place.demo.id, place.web.id]));

    let viewer = member(&place.organization, Role::Viewer).await?;
    ask(&app, &place, &viewer).await.assert_forbidden();
    ask(&app, &place, &place.person).await.assert_redirect_to("/structure");

    let run = AgentRun::query().first().await?.unwrap();
    assert_eq!(
        (run.mode, run.status),
        (RunMode::Analyze, RunStatus::Completed),
        "{:?} {:?}",
        run.failure,
        run.findings
    );
    let study = Study::query().first().await?.unwrap();
    assert_eq!((study.agent_run_id, study.failure.clone()), (Some(run.id), None));
    assert!(study.finished_at.is_some());
    assert!(study.projects.iter().all(|one| one.commit.is_some()));
    app.get(format!("/runs/{}", run.id))
        .acting_as(&place.person)
        .await
        .assert_inertia()
        .equals("study", true);
    app.get("/structure")
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .equals("organizations.0.study.summary", "Two that add.")
        .equals("organizations.0.suggestions.0.title", "Ask for the sum")
        .equals("organizations.0.suggestions.0.project_id", place.web.id)
        .equals(
            "organizations.0.suggestions.0.places",
            json!([{ "path": "src/lib.rs", "line": 1 }]),
        )
        .equals("organizations.0.waiting", Value::Null);
    assert!(!RunDirs::of(run.id).root.exists(), "no source stays behind");
    Ok(())
}

#[laravel::test(app = local_app)]
async fn every_projects_rules_hold_for_a_study_that_reads_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(
        &mut scratch,
        RuleDocument {
            study: studied_by(STUDIES),
            ..org_rules()
        },
    )
    .await?;
    // The other project's rules take only a sandbox this server doesn't have.
    own_rules(
        &place,
        &place.web,
        RuleDocument {
            sandboxes: vec!["docker".into()],
            ..RuleDocument::default()
        },
    )
    .await?;
    ask(&app, &place, &place.person).await;
    assert_eq!(AgentRun::query().count().await?, 0);
    assert_eq!(Study::query().count().await?, 0, "a refused study leaves nothing");
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_run_keeps_the_rules_of_every_project_it_reads(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let mut place = place(
        &mut scratch,
        RuleDocument {
            study: studied_by(STUDIES),
            ..org_rules()
        },
    )
    .await?;
    own_rules(
        &place,
        &place.web,
        RuleDocument {
            models: vec!["only-this".into()],
            budget_cents: Some(7),
            ..RuleDocument::default()
        },
    )
    .await?;
    let web = &mut place.web;
    update!(web {
        data_class: "confidential"
    })
    .await?;
    ask(&app, &place, &place.person).await.assert_redirect();
    let run = AgentRun::query().first().await?.unwrap();
    // The most sensitive project's class decides which routes and workers may see it all.
    assert_eq!(run.project_id, place.web.id);
    let web = &mut place.web;
    update!(web { data_class: "public" }).await?;

    ask(&app, &place, &place.person).await.assert_redirect();
    let run = AgentRun::query().latest(AgentRun::id).first().await?.unwrap();
    assert_eq!(run.project_id, place.demo.id);
    let held = rules::for_run(&run).await?;
    assert_eq!(held.models, Some(vec!["only-this".to_string()]));
    assert_eq!(held.budget_cents, Some(7));
    Ok(())
}

#[laravel::test(app = local_app)]
async fn projects_that_name_different_agents_are_not_studied_together(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(
        &mut scratch,
        RuleDocument {
            study: studied_by(STUDIES),
            ..org_rules()
        },
    )
    .await?;
    own_rules(
        &place,
        &place.web,
        RuleDocument {
            study: studied_by("true"),
            ..RuleDocument::default()
        },
    )
    .await?;
    ask(&app, &place, &place.person).await;
    assert_eq!(AgentRun::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_study_that_changes_a_file_or_answers_badly_is_none(app: Application) -> laravel::Result<()> {
    for (script, status) in [
        ("echo 'Start everything.'".to_string(), RunStatus::Completed),
        (format!("echo x > demo/new.rs\n{STUDIES}"), RunStatus::Rejected),
        ("exit 3".to_string(), RunStatus::Failed),
    ] {
        let mut scratch = Scratch::new();
        let place = place(
            &mut scratch,
            RuleDocument {
                study: studied_by(&script),
                ..org_rules()
            },
        )
        .await?;
        ask(&app, &place, &place.person).await.assert_redirect();
        let run = AgentRun::query().latest(AgentRun::id).first().await?.unwrap();
        assert_eq!(run.status, status, "{script}");
        let page = app.get("/structure").acting_as(&place.person).await;
        page.assert_inertia()
            .equals("organizations.0.study", Value::Null)
            .equals("organizations.0.suggestions", json!([]))
            .equals("organizations.0.waiting", Value::Null);
        assert!(
            page.assert_inertia()
                .prop("organizations.0.failed")
                .is_some_and(Value::is_string),
            "{script}"
        );
    }
    Ok(())
}

// The same in Docker, where the agent can't write to what it reads.
#[laravel::test(app = common::app)]
async fn in_docker_the_agent_cannot_change_what_it_reads(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let script = format!("echo x > demo/src/lib.rs && {{ echo 'it could write'; exit 0; }}\n{STUDIES}");
    let place = place(
        &mut scratch,
        RuleDocument {
            study: studied_by(&script),
            ..org_rules()
        },
    )
    .await?;
    ask(&app, &place, &place.person).await.assert_redirect();
    let run = AgentRun::query().first().await?.unwrap();
    let study = Study::query().first().await?.unwrap();
    assert_eq!(
        (run.status, study.failure),
        (RunStatus::Completed, None),
        "{:?} {:?}",
        run.failure,
        run.findings
    );
    Ok(())
}
