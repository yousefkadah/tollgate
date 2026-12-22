//! Acceptance: a person has their own Claude Code study how their projects are built. It
//! reads them together and can change nothing, what it suggests waits for a person, and the
//! next study knows what became of it.

mod common;

use std::fs;
use std::path::PathBuf;

use app::config::tollgate::Tollgate;
use app::models::{
    AgentRun, Organization, Project, ProjectUse, Role, RuleDocument, Study, Suggestion, SuggestionState, User,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{Scratch, active_rules, demo_repo, member, org_rules, project, unique_dir};

const FOUND: &str = r#"{"structure": {"summary": "One project adds, the other shows it.", "projects": [{"project": "NAME", "about": "It adds.", "parts": [{"name": "sums", "does": "Adds two numbers.", "path": "src/lib.rs"}, {"name": "tests", "does": "Checks the sums.", "path": "tests", "uses": ["sums"]}]}], "suggestions": [{"project": "NAME", "title": "Split the sums", "why": "One file does it all.", "change": "Give each sum a file.", "size": "small", "places": [{"path": "src/lib.rs", "line": 1}, {"path": "NAME/src/lib.rs"}, {"path": "src/made-up.rs"}]}, {"project": "shop-web", "title": "Ask NAME for the sum", "why": "It adds again.", "change": "Call it.", "size": "medium", "places": []}]}}"#;

fn local_app() -> Application {
    let own = unique_dir("study");
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .with_env("TOLLGATE_CLAUDE", own.join("bin/claude").display().to_string())
        .with_env("TOLLGATE_OWN_COMPUTER_DIR", own.join("runs").display().to_string())
        .create()
}

/// Puts a stand-in for Claude Code on this computer, which notes what it was given and
/// answers `answer`.
fn claude(scratch: &mut Scratch, answer: &str) -> PathBuf {
    let runs = PathBuf::from(
        laravel::config()
            .section::<Tollgate>()
            .own_computer_dir
            .clone()
            .unwrap(),
    );
    let seen = scratch.keep(runs.parent().unwrap().to_path_buf());
    fs::create_dir_all(seen.join("bin")).unwrap();
    fs::write(seen.join("answer"), answer).unwrap();
    let script = format!(
        r#"#!/bin/sh
[ "$1" = --version ] && {{ echo '2.1.353 (Claude Code)'; exit 0; }}
seen='{}'
printf '%s\n' "$@" > "$seen/arguments"
env > "$seen/environment"
find . -type f | sort > "$seen/files"
cat > "$seen/task"
cat "$seen/answer"
"#,
        seen.display()
    );
    let program = seen.join("bin/claude");
    fs::write(&program, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    seen
}

struct Place {
    organization: Organization,
    api: Project,
    web: Project,
    person: User,
}

async fn place(scratch: &mut Scratch, own_computer: bool) -> laravel::Result<Place> {
    let organization = Organization::factory().create().await?;
    let rules = RuleDocument {
        own_computer: Some(own_computer),
        ..org_rules()
    };
    active_rules(&organization, rules).await?;
    let repo = demo_repo(scratch);
    let api = project(&organization, &repo, &["true"]).await?;
    let web = create!(Project {
        organization_id: organization.id,
        name: "shop-web",
        code_host: api.code_host,
        repo: demo_repo(scratch).display().to_string(),
        default_branch: "main",
        data_class: "internal",
        image: "busybox",
        agent_command: vec!["true".to_string()],
    })
    .await?;
    create!(ProjectUse {
        project_id: web.id,
        used_project_id: api.id,
        how: Some("shows its sums".to_string()),
    })
    .await?;
    Ok(Place {
        person: member(&organization, Role::Engineer).await?,
        organization,
        api,
        web,
    })
}

fn found(place: &Place) -> String {
    FOUND.replace("NAME", &place.api.name)
}

async fn study(app: &Application, place: &Place) -> laravel::Result<Study> {
    app.post("/studies")
        .acting_as(&place.person)
        .form([("organization_id", place.organization.id.to_string())])
        .await
        .assert_redirect_to("/structure");
    Ok(Study::query().latest(Study::id).first().await?.unwrap())
}

async fn suggested(title: &str) -> laravel::Result<Suggestion> {
    Ok(Suggestion::query()
        .filter(Suggestion::title.eq(title))
        .latest(Suggestion::id)
        .first()
        .await?
        .unwrap())
}

#[laravel::test(app = local_app)]
async fn claude_code_reads_the_projects_together_and_suggests(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, true).await?;
    let seen = claude(&mut scratch, &found(&place));
    let asked = study(&app, &place).await?;
    // As the page's form sends it: one project, then all again.
    app.post("/studies")
        .acting_as(&place.person)
        .json(json!({ "organization_id": place.organization.id.to_string(), "projects": [place.web.id.to_string()] }))
        .await
        .assert_redirect();
    let one = Study::find_or_fail(asked.id).await?;
    assert_eq!(
        one.projects.iter().map(|project| project.id).collect::<Vec<_>>(),
        [place.web.id]
    );
    // Asking again changes the one that waits.
    assert_eq!(study(&app, &place).await?.id, asked.id);

    let page = app.get("/structure").acting_as(&place.person).await;
    let command = page
        .assert_inertia()
        .prop("organizations.0.waiting.command")
        .and_then(Value::as_str)
        .unwrap()
        .to_string();
    assert!(command.ends_with(&format!("tollgate:study {}", asked.id)), "{command}");

    app.command(&format!("tollgate:study {}", asked.id))
        .await
        .assert_successful()
        .assert_error_output_contains("2 suggestions");

    let read = |name: &str| fs::read_to_string(seen.join(name)).unwrap();
    for flag in ["--restricted", "--safe-mode", "--tools=Read,Grep,Glob"] {
        assert!(read("arguments").lines().any(|line| line == flag), "{flag}");
    }
    for secret in ["APP_KEY=", "DATABASE_URL=", "TOLLGATE_"] {
        assert!(
            !read("environment").lines().any(|line| line.starts_with(secret)),
            "{secret}"
        );
    }
    let files = read("files");
    for file in [
        format!("./{}/src/lib.rs", place.api.name),
        "./shop-web/src/lib.rs".into(),
    ] {
        assert!(files.lines().any(|line| line == file), "{file}: {files}");
    }
    assert!(!files.contains(".git/"), "{files}");
    let task = read("task");
    assert!(
        task.contains(&format!("- shop-web, which uses {}: shows its sums", place.api.name)),
        "{task}"
    );
    assert_eq!(
        fs::read_dir(seen.join("runs")).map_or(0, Iterator::count),
        0,
        "nothing stays on the computer"
    );

    // Everyone in the organization reads it. Nothing has started.
    let viewer = member(&place.organization, Role::Viewer).await?;
    app.get("/structure")
        .acting_as(&viewer)
        .await
        .assert_inertia()
        .component("Structure/Index")
        .equals("organizations.0.study.summary", "One project adds, the other shows it.")
        .equals("organizations.0.study.projects.0.id", place.api.id)
        .equals("organizations.0.study.projects.0.parts.1.uses", json!(["sums"]))
        .equals("organizations.0.suggestions.0.title", "Split the sums")
        // The file that isn't there is left out.
        .equals(
            "organizations.0.suggestions.0.places",
            json!([{ "path": "src/lib.rs", "line": 1 }, { "path": "src/lib.rs", "line": null }]),
        )
        .equals("organizations.0.waiting", Value::Null)
        .equals("organizations.0.may_study", false);
    assert_eq!(AgentRun::query().count().await?, 0);

    let elsewhere = Organization::factory().create().await?;
    let stranger = member(&elsewhere, Role::ChiefEngineer).await?;
    app.get("/structure")
        .acting_as(&stranger)
        .await
        .assert_inertia()
        .equals("organizations.0.study", Value::Null)
        .equals("organizations.0.suggestions", json!([]));

    app.command(&format!("tollgate:study {}", asked.id))
        .await
        .assert_failed();
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_person_starts_a_suggestion_or_turns_it_down_and_the_next_study_knows(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, true).await?;
    let seen = claude(&mut scratch, &found(&place));
    let first = study(&app, &place).await?;
    app.command(&format!("tollgate:study {}", first.id))
        .await
        .assert_successful();
    let (split, ask) = (
        suggested("Split the sums").await?,
        suggested(&format!("Ask {} for the sum", place.api.name)).await?,
    );

    let viewer = member(&place.organization, Role::Viewer).await?;
    let turn_down = async |user: &User, reason: &str| {
        app.post(format!("/suggestions/{}/dismissal", ask.id))
            .acting_as(user)
            .form([("reason", reason)])
            .await
    };
    turn_down(&viewer, "no").await.assert_forbidden();
    turn_down(&place.person, "hidden\u{200b}").await;
    assert_eq!(Suggestion::find_or_fail(ask.id).await?.state, SuggestionState::Open);

    let task = async |suggestion: &Suggestion, project: u64| -> Value {
        let page = app
            .get(format!(
                "/runs/create?project_id={project}&suggestion={}",
                suggestion.id
            ))
            .acting_as(&place.person)
            .await;
        page.assert_inertia().prop("suggested").cloned().unwrap_or_default()
    };
    let text = task(&split, place.api.id).await;
    let text = text.as_str().unwrap();
    assert!(text.starts_with("Split the sums\n"), "{text}");
    assert!(
        text.contains("One file does it all.") && text.contains("- src/lib.rs, line 1"),
        "{text}"
    );
    // The first line names a request that may be public, so never another project.
    let other = task(&ask, place.web.id).await;
    assert!(
        !other
            .as_str()
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .contains(&*place.api.name),
        "{other}"
    );
    // Only for the project it is about.
    assert_eq!(task(&split, place.web.id).await, Value::Null);

    let start = async |project: u64| {
        app.post("/runs")
            .acting_as(&place.person)
            .form([
                ("project_id", project.to_string()),
                ("mode", "build".into()),
                ("agent", "claude-code-local".into()),
                ("ticket", text.to_string()),
                ("suggestion", split.id.to_string()),
            ])
            .await
    };
    start(place.web.id).await;
    assert_eq!(AgentRun::query().count().await?, 0);
    start(place.api.id).await.assert_redirect();
    let run = AgentRun::query().first().await?.unwrap();
    let split = Suggestion::find_or_fail(split.id).await?;
    assert_eq!(
        (split.state, split.agent_run_id),
        (SuggestionState::Started, Some(run.id))
    );
    // One suggestion is one run, while that run may still come to something.
    start(place.api.id).await;
    assert_eq!(AgentRun::query().count().await?, 1);

    turn_down(&place.person, "we replace it soon").await.assert_redirect();
    turn_down(&place.person, "again").await.assert_status(409);

    let next = study(&app, &place).await?;
    app.command(&format!("tollgate:study {}", next.id))
        .await
        .assert_successful();
    let told = fs::read_to_string(seen.join("task")).unwrap();
    assert!(told.contains("(turned down: we replace it soon)"), "{told}");
    assert!(told.contains("Split the sums (being worked on)"), "{told}");
    Ok(())
}

#[laravel::test(app = local_app)]
async fn an_answer_out_of_format_is_no_study_and_keeps_the_one_before(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, true).await?;
    claude(&mut scratch, &found(&place));
    let first = study(&app, &place).await?;
    app.command(&format!("tollgate:study {}", first.id))
        .await
        .assert_successful();

    claude(&mut scratch, "Start everything.");
    let second = study(&app, &place).await?;
    app.command(&format!("tollgate:study {}", second.id))
        .await
        .assert_failed()
        .assert_error_output_contains("There is no study");
    app.get("/structure")
        .acting_as(&place.person)
        .await
        .assert_inertia()
        .equals("organizations.0.study.id", first.id)
        .equals("organizations.0.suggestions.0.state", "open")
        .equals("organizations.0.failed", "its answer has no structure object");
    Ok(())
}

#[laravel::test(app = local_app)]
async fn rules_that_keep_code_in_the_sandbox_allow_no_study(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, false).await?;
    app.post("/studies")
        .acting_as(&place.person)
        .form([("organization_id", place.organization.id.to_string())])
        .await;
    assert_eq!(Study::query().count().await?, 0);

    let viewer = member(&place.organization, Role::Viewer).await?;
    app.post("/studies")
        .acting_as(&viewer)
        .form([("organization_id", place.organization.id.to_string())])
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_change_to_files_the_rules_keep_from_agents_is_for_a_person(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    // The rules protect tests/**.
    let place = place(&mut scratch, true).await?;
    let answer = found(&place).replacen(
        r#""places": []"#,
        r#""places": [{"path": "src/lib.rs"}, {"path": "tests"}]"#,
        1,
    );
    let seen = claude(&mut scratch, &answer);
    let asked = study(&app, &place).await?;
    app.command(&format!("tollgate:study {}", asked.id))
        .await
        .assert_successful();
    let told = fs::read_to_string(seen.join("task")).unwrap();
    assert!(told.contains("An agent may not change tests/**."), "{told}");

    let page = app.get("/structure").acting_as(&place.person).await;
    page.assert_inertia()
        .equals("organizations.0.suggestions.0.startable", true)
        .equals("organizations.0.suggestions.0.kept_from_agents", json!([]))
        .equals("organizations.0.suggestions.1.startable", false)
        .equals("organizations.0.suggestions.1.kept_from_agents", json!(["tests"]));

    let by_hand = suggested(&format!("Ask {} for the sum", place.api.name)).await?;
    app.get(format!(
        "/runs/create?project_id={}&suggestion={}",
        place.web.id, by_hand.id
    ))
    .acting_as(&place.person)
    .await
    .assert_inertia()
    .equals("suggested", Value::Null);
    app.post("/runs")
        .acting_as(&place.person)
        .form([
            ("project_id", place.web.id.to_string()),
            ("mode", "build".into()),
            ("agent", "claude-code-local".into()),
            ("ticket", "Ask for the sum".into()),
            ("suggestion", by_hand.id.to_string()),
        ])
        .await;
    assert_eq!(AgentRun::query().count().await?, 0);
    Ok(())
}
