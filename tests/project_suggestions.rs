//! Acceptance (V22): the owner's own Claude Code reads their projects and prepares them.
//! Tollgate builds the image from the committed files and tries the checks itself. Nothing
//! is a project until the owner, alone in the organization, adds it as they read it.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use app::actions::project_suggestions;
use app::actions::rules;
use app::models::{
    CodeHost, Integration, Organization, OrganizationEvent, Project, ProjectSuggestion, ProjectUse, Provider, Role,
    RuleDocument, RuleLevel, RuleSet, TrialStep, User,
};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use tollgate_core::sandbox::Stop;

use common::{IMAGE, Scratch, demo_repo, docker_ready, git, member, unique_dir};

const PASSES: &str = "grep -q 'a - b' src/lib.rs";

async fn alone() -> laravel::Result<(Organization, User)> {
    let organization = Organization::factory().create().await?;
    let person = member(&organization, Role::ChiefEngineer).await?;
    let set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: "Organization rules",
    })
    .await?;
    let anywhere = RuleDocument {
        writable: Some(vec!["**".into()]),
        ..RuleDocument::default()
    };
    rules::activate(rules::propose(&set, &person, anywhere, false).await?, &person).await?;
    Ok((organization, person))
}

/// What the skill writes for the repository at `repo`, with `more` on top.
fn prepared(name: &str, repo: &Path, more: Value) -> Value {
    let mut project = json!({
        "folder": repo.display().to_string(),
        "name": name,
        "about": "Adds numbers.",
        "branch": "main",
        "image": IMAGE,
        "checks": [{ "name": "tests", "command": PASSES }],
        "protected": ["tests/**"],
    });
    for (key, value) in more.as_object().unwrap() {
        project[key] = value.clone();
        if value.is_null() {
            project.as_object_mut().unwrap().remove(key);
        }
    }
    project
}

fn file(scratch: &mut Scratch, projects: &[Value]) -> PathBuf {
    let folder = scratch.keep(unique_dir("suggested"));
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join("projects.json");
    fs::write(&file, json!({ "projects": projects }).to_string()).unwrap();
    file
}

fn suggest(file: &Path) -> String {
    format!("tollgate:suggest-projects {}", file.display())
}

async fn the_only() -> laravel::Result<ProjectSuggestion> {
    let mut all = ProjectSuggestion::query().get().await?;
    assert_eq!(all.len(), 1);
    Ok(all.remove(0))
}

#[laravel::test(app = common::app)]
async fn a_prepared_project_is_tried_and_added_only_by_its_owner(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    if !docker_ready() {
        return Ok(());
    }
    let (organization, person) = alone().await?;
    let repo = demo_repo(&mut scratch);
    let more = json!({
        "why_here": "The smallest.",
        "sensitive": ["src/billing/**"],
        "wait_for": ["ci / browser*"],
        "watch_out": ["Merging into main deploys."],
        // One that can't notice broken code may stand beside one that does.
        "checks": [
            { "name": "tests", "command": PASSES },
            { "name": "no-keys", "command": "! grep -rq BEGIN.PRIVATE.KEY src" },
        ],
    });
    let file = file(&mut scratch, &[prepared("adder", &repo, more)]);
    app.command(&suggest(&file))
        .await
        .assert_successful()
        .assert_output_contains("tests passed")
        .assert_output_contains("Nothing is added until its owner adds it there.");
    assert_eq!(Project::query().count().await?, 0, "a suggestion is no project");
    let left = fs::read_dir(common::work_dir().join("trials")).map_or(0, Iterator::count);
    assert_eq!(left, 0, "a trial leaves nothing behind");

    let suggestion = the_only().await?;
    app.get("/projects")
        .acting_as(&person)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("organizations.0.suggestions.0.name", "adder")
        .equals("organizations.0.suggestions.0.proven", true)
        .equals("organizations.0.suggestions.0.checks.0.command", PASSES)
        .equals("organizations.0.suggestions.0.checks.1.name", "no-keys")
        .equals("organizations.0.suggestions.0.trial.checks.0.name", "no-keys")
        .equals("organizations.0.suggestions.0.trial.checks.0.came_to", "proves_nothing")
        .equals("organizations.0.suggestions.0.trial.checks.1.came_to", "passed")
        .equals(
            "organizations.0.suggestions.0.watch_out.0",
            "Merging into main deploys.",
        )
        .equals("organizations.0.suggestions.0.wait_for.0", "ci / browser*")
        .equals("organizations.0.suggestions.0.places.0.host", "local")
        .equals("organizations.0.suggestions.0.seen", suggestion.fingerprint()?);

    let add = async |seen: &str, who: &User| {
        app.post(format!("/project-suggestions/{}/project", suggestion.id))
            .from("/projects")
            .acting_as(who)
            .form([("seen", seen), ("host", "local")])
            .await
    };
    let stranger = User::factory().create().await?;
    add(&suggestion.fingerprint()?, &stranger).await.assert_not_found();
    stranger.delete().await?;
    // Only what they read: anything else, and they read it again.
    add("something else", &person).await.assert_invalid(&["seen"]);
    assert_eq!(Project::query().count().await?, 0);

    add(&suggestion.fingerprint()?, &person).await.assert_redirect();
    let project = Project::first_where(Project::name.eq("adder")).await?.unwrap();
    assert_eq!(project.organization_id, organization.id);
    assert_eq!((project.code_host, project.image.as_str()), (CodeHost::Local, IMAGE));
    let in_force = rules::combine(&rules::in_force(&project).await?)?;
    let commands: Vec<_> = in_force.checks.iter().map(|check| check.command.clone()).collect();
    assert!(commands.contains(&["sh", "-c", PASSES].map(String::from).to_vec()));
    // A folder has no pull request to wait on.
    assert!(in_force.request.checks().is_empty());
    let added = OrganizationEvent::first_where(OrganizationEvent::kind.eq("project.added"))
        .await?
        .unwrap();
    let added: Value = serde_json::from_str(&added.payload)?;
    assert_eq!(added["by"]["id"], json!(person.id));

    // It is a project now, so it isn't suggested any more, or twice.
    app.get("/projects")
        .acting_as(&person)
        .await
        .assert_inertia()
        .has_count("organizations.0.suggestions", 0);
    add(&the_only().await?.fingerprint()?, &person)
        .await
        .assert_invalid(&["seen"]);
    app.command(&suggest(&file))
        .await
        .assert_failed()
        .assert_output_contains("It is a project already, named adder");
    assert_eq!(Project::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_check_that_fails_or_proves_nothing_cannot_be_added(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    if !docker_ready() {
        return Ok(());
    }
    let (_, person) = alone().await?;
    let repo = demo_repo(&mut scratch);
    for (command, says) in [
        ("cat src/lib.rs; exit 3", "a - b"),
        ("grep -q nothing src/lib.rs || true", "so it proves nothing"),
        ("wget -T 2 http://1.1.1.1", "failed after"),
    ] {
        let checks = json!({ "checks": [{ "name": "tests", "command": command }] });
        let file = file(&mut scratch, &[prepared("adder", &repo, checks)]);
        app.command(&suggest(&file))
            .await
            .assert_failed()
            .assert_output_contains(says);
        // Suggested again, it takes the place of the one before.
        let suggestion = the_only().await?;
        assert!(!suggestion.proven(), "{command}");
        app.post(format!("/project-suggestions/{}/project", suggestion.id))
            .from("/projects")
            .acting_as(&person)
            .form([("seen", suggestion.fingerprint()?), ("host", "local".to_string())])
            .await
            .assert_invalid(&["seen"]);
    }
    assert_eq!(Project::query().count().await?, 0);

    let suggestion = the_only().await?;
    app.delete(format!("/project-suggestions/{}", suggestion.id))
        .acting_as(&person)
        .await
        .assert_redirect();
    assert_eq!(ProjectSuggestion::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn rules_that_allow_no_change_say_so(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    if !docker_ready() {
        return Ok(());
    }
    let (_, _person) = alone().await?;
    let repo = demo_repo(&mut scratch);
    let file = file(
        &mut scratch,
        &[prepared("adder", &repo, json!({ "protected": ["**"] }))],
    );
    app.command(&suggest(&file))
        .await
        .assert_failed()
        .assert_output_contains("The rules let an agent change none of its files.");
    Ok(())
}

/// Claude Code goes on from what Tollgate has: it reads it, changes it and hands it in again.
#[laravel::test(app = common::app)]
async fn a_prepared_project_can_be_picked_up_again(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    if !docker_ready() {
        return Ok(());
    }
    let (_, person) = alone().await?;
    let (api, web) = (demo_repo(&mut scratch), demo_repo(&mut scratch));
    let more = json!({ "sensitive": ["src/**"], "watch_out": ["Slow."], "uses": [{ "project": "web" }] });
    let both = file(
        &mut scratch,
        &[prepared("api", &api, more), prepared("web", &web, json!({}))],
    );
    app.command(&suggest(&both)).await.assert_successful();

    let named = async || {
        let api = ProjectSuggestion::name.eq("api");
        ProjectSuggestion::first_where(api).await.unwrap().unwrap()
    };
    let api = named().await;
    app.command("tollgate:suggest-projects --show --only api")
        .await
        .assert_successful()
        .assert_output_contains(PASSES)
        .assert_output_contains("tests passed")
        .assert_output_missing(&web.display().to_string());
    let folder = scratch.keep(unique_dir("again"));
    fs::create_dir_all(&folder)?;
    let again = folder.join("projects.json");
    fs::write(
        &again,
        json!({ "projects": [project_suggestions::as_file(&api)] }).to_string(),
    )?;
    app.command(&suggest(&again)).await.assert_successful();
    let mut handed_in = named().await;
    assert_ne!(handed_in.id, api.id);
    assert_eq!(handed_in.document, api.document);
    // It keeps its place, though it came alone.
    assert_eq!(handed_in.position, 1);

    // The page shows what Tollgate is doing with it, unless that was long ago.
    let shows = async |doing: Value| {
        app.get("/projects")
            .acting_as(&person)
            .await
            .assert_inertia()
            .equals("organizations.0.suggestions.0.doing", doing);
    };
    shows(Value::Null).await;
    update!(handed_in {
        doing: Some(TrialStep::BrokenCode)
    })
    .await?;
    shows(json!("broken_code")).await;
    app.travel(2.hours());
    shows(Value::Null).await;
    app.command("tollgate:suggest-projects --show --only nothing")
        .await
        .assert_failed();
    Ok(())
}

/// The owner may press "Don't add it" while Tollgate is still trying it.
#[laravel::test(app = common::app)]
async fn turned_down_while_it_is_tried_it_stays_away(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    if !docker_ready() {
        return Ok(());
    }
    let (_, person) = alone().await?;
    let repo = demo_repo(&mut scratch);
    app.command(&suggest(&file(&mut scratch, &[prepared("adder", &repo, json!({}))])))
        .await
        .assert_successful();
    let mut tried = ProjectSuggestion::query().first_or_fail().await?;
    app.delete(format!("/project-suggestions/{}", tried.id))
        .acting_as(&person)
        .await
        .assert_redirect_to("/projects");
    let trial = project_suggestions::try_out(&mut tried, &Stop::new(), |_| {}).await?;
    assert!(trial.as_ref().is_some_and(|trial| trial.passed()), "{trial:?}");
    assert_eq!(ProjectSuggestion::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn its_image_is_built_from_the_committed_files_alone(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    if !docker_ready() {
        return Ok(());
    }
    let (_, _person) = alone().await?;
    let repo = demo_repo(&mut scratch);
    fs::write(repo.join(".gitignore"), ".env\n").unwrap();
    git(&repo, &["add", ".gitignore"]);
    git(&repo, &["commit", "--quiet", "-m", "ignore"]);
    fs::write(repo.join(".env"), "SECRET=1\n").unwrap();

    let name = format!("trial-{}", std::process::id());
    let from = |line: &str| json!({ "image": null, "dockerfile": format!("FROM {IMAGE}\n{line}\n") });
    let ignored = file(&mut scratch, &[prepared(&name, &repo, from("COPY .env /"))]);
    app.command(&suggest(&ignored))
        .await
        .assert_failed()
        .assert_output_contains("The image didn't build.");
    let suggestion = the_only().await?;
    assert!(suggestion.image.is_none() && !suggestion.proven());

    let more = json!({
        "image": null,
        "dockerfile": format!("FROM {IMAGE}\nCOPY README.md /packages/\n"),
        "checks": [{ "name": "tests", "command": format!("cat /packages/README.md && {PASSES}") }],
    });
    let committed = file(&mut scratch, &[prepared(&name, &repo, more)]);
    let ran = app.command(&suggest(&committed)).await;
    let suggestion = the_only().await?;
    if let Some(image) = &suggestion.image {
        let tag = image.split('@').next().unwrap();
        let removed = Command::new("docker")
            .args(["image", "rm", "--force", tag])
            .output()
            .unwrap();
        assert!(removed.status.success());
    }
    ran.assert_successful().assert_output_contains("tests passed");
    assert!(suggestion.image.as_ref().unwrap().contains("@sha256:"));
    assert!(suggestion.proven());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn projects_that_use_each_other_are_linked_once_both_are_added(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    if !docker_ready() {
        return Ok(());
    }
    let (_, person) = alone().await?;
    let (api, web) = (demo_repo(&mut scratch), demo_repo(&mut scratch));
    let uses = json!({ "uses": [{ "project": "api", "how": "calls its API" }] });
    let file = file(
        &mut scratch,
        &[prepared("api", &api, json!({})), prepared("web", &web, uses)],
    );
    app.command(&suggest(&file)).await.assert_successful();
    // In the order advised, however they are added.
    app.get("/projects")
        .acting_as(&person)
        .await
        .assert_inertia()
        .equals("organizations.0.suggestions.0.name", "api")
        .equals("organizations.0.suggestions.1.name", "web");
    for name in ["web", "api"] {
        assert_eq!(ProjectUse::query().count().await?, 0);
        let suggestion = ProjectSuggestion::first_where(ProjectSuggestion::name.eq(name))
            .await?
            .unwrap();
        app.post(format!("/project-suggestions/{}/project", suggestion.id))
            .acting_as(&person)
            .form([("seen", suggestion.fingerprint()?), ("host", "local".to_string())])
            .await
            .assert_redirect();
    }
    let link = ProjectUse::query().first().await?.unwrap();
    assert_eq!(Project::find_or_fail(link.project_id).await?.name, "web");
    assert_eq!(Project::find_or_fail(link.used_project_id).await?.name, "api");
    assert_eq!(link.how.as_deref(), Some("calls its API"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn its_changes_can_go_to_the_code_host_its_remote_names(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    if !docker_ready() {
        return Ok(());
    }
    let (organization, person) = alone().await?;
    let repo = demo_repo(&mut scratch);
    // The sign-in some clones keep in the address is neither shown nor stored.
    git(
        &repo,
        &["remote", "add", "origin", "https://sam:sesame@github.com/acme/demo.git"],
    );
    let more = json!({ "wait_for": ["ci / browser*"] });
    let file = file(&mut scratch, &[prepared("adder", &repo, more)]);
    app.command(&suggest(&file)).await.assert_successful();
    let suggestion = the_only().await?;
    assert_eq!(suggestion.code_host, Some(CodeHost::Github));
    assert_eq!(suggestion.host_repo.as_deref(), Some("acme/demo"));

    let add = async || {
        app.post(format!("/project-suggestions/{}/project", suggestion.id))
            .from("/projects")
            .acting_as(&person)
            .form([
                ("seen", suggestion.fingerprint().unwrap()),
                ("host", "github".to_string()),
            ])
            .await
    };
    app.get("/projects")
        .acting_as(&person)
        .await
        .assert_dont_see("sesame")
        .assert_inertia()
        .equals("organizations.0.suggestions.0.places.0.host", "github")
        .equals("organizations.0.suggestions.0.places.0.connected", false);
    add().await.assert_invalid(&["seen"]);

    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({}),
        token: "ghs_test_token",
    })
    .await?;
    let _github = client::fake()
        .with(
            "api.github.com/repos/acme/demo",
            json!({ "full_name": "Acme/demo", "default_branch": "main" }),
        )
        .with(
            "api.github.com/repos/acme/demo/git/trees/*",
            json!({ "truncated": false, "tree": [] }),
        )
        .prevent_stray_requests();
    add().await.assert_redirect();
    let project = Project::first_where(Project::name.eq("adder")).await?.unwrap();
    assert_eq!(
        (project.code_host, project.repo.as_str()),
        (CodeHost::Github, "Acme/demo")
    );
    let in_force = rules::combine(&rules::in_force(&project).await?)?;
    assert_eq!(in_force.request.checks()[0].as_str(), "ci / browser*");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn in_a_team_nobody_adds_a_project_this_way(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (organization, person) = alone().await?;
    member(&organization, Role::Viewer).await?;
    let repo = demo_repo(&mut scratch);
    let file = file(&mut scratch, &[prepared("adder", &repo, json!({}))]);
    app.command(&suggest(&file))
        .await
        .assert_failed()
        .assert_error_output_contains("Your organization has other people in it");
    assert_eq!(ProjectSuggestion::query().count().await?, 0);
    app.get("/projects")
        .acting_as(&person)
        .await
        .assert_inertia()
        .equals("skill", Value::Null);
    app.post("/claude-skill").acting_as(&person).await.assert_forbidden();
    Ok(())
}

#[test]
fn the_file_is_read_strictly() {
    let repo = Path::new("/code/adder");
    let read = |more: Value| {
        let file = json!({ "projects": [prepared("adder", repo, more)] });
        project_suggestions::read(&file.to_string()).map(|projects| projects.len())
    };
    assert_eq!(read(json!({})), Ok(1));
    for (more, says) in [
        (json!({ "approved": true }), "unknown field `approved`"),
        (json!({ "checks": [] }), "it has no checks"),
        (json!({ "image": null }), "give either dockerfile or image"),
        (
            json!({ "dockerfile": "FROM scratch" }),
            "give either dockerfile or image",
        ),
        (json!({ "about": "Adds\u{200b} numbers." }), "hidden characters"),
        (json!({ "watch_out": ["one\ntwo"] }), "one line"),
        (json!({ "name": " " }), "can't be empty"),
        (
            json!({ "checks": [{ "name": "Unit tests", "command": "make test" }] }),
            "such as unit-tests",
        ),
        (
            json!({ "checks": [{ "name": "tests", "command": "a\u{202e}b" }] }),
            "hidden characters",
        ),
    ] {
        let problem = read(more).unwrap_err();
        assert!(problem.contains(says), "{problem}");
    }
    let twice = json!({ "projects": [prepared("a", repo, json!({})), prepared("a", repo, json!({}))] });
    assert!(
        project_suggestions::read(&twice.to_string())
            .unwrap_err()
            .contains("Two projects are named a")
    );
    assert!(project_suggestions::read(r#"{"projects": []}"#).is_err());
}

fn with_a_claude_folder() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("CLAUDE_CONFIG_DIR", unique_dir("claude").display().to_string())
        .create()
}

#[laravel::test(app = with_a_claude_folder)]
async fn one_click_gives_claude_code_both_skills(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let folder = laravel::config()
        .section::<app::config::tollgate::Tollgate>()
        .claude_config_dir
        .clone()
        .unwrap();
    let skills = scratch.keep(PathBuf::from(folder)).join("skills");
    let file = skills.join("add-to-tollgate/SKILL.md");
    let (_, person) = alone().await?;
    let standing = async |skill: &str| {
        app.get("/projects")
            .acting_as(&person)
            .await
            .assert_inertia()
            .equals("skill", skill);
    };
    standing("missing").await;
    let give = async || {
        app.post("/claude-skill")
            .from("/projects")
            .acting_as(&person)
            .await
            .assert_redirect_to("/projects");
    };
    give().await;
    standing("ready").await;

    let skill = fs::read_to_string(&file)?;
    // Claude Code reads the first lines, and only the person can start it.
    assert!(skill.starts_with("---\nname: add-to-tollgate\n"));
    assert!(skill.contains("\ndisable-model-invocation: true\n"));
    assert!(!skill.contains("{{"), "this Tollgate's own command is in it");
    assert!(skill.contains("tollgate:suggest-projects"));

    // The one that helps on every page came with it.
    let help = fs::read_to_string(skills.join("tollgate/SKILL.md"))?;
    assert!(help.starts_with("---\nname: tollgate\n"));
    assert!(help.contains("\ndisable-model-invocation: true\n"));
    assert!(!help.contains("{{"));

    fs::write(&file, "from an older version").unwrap();
    standing("different").await;
    give().await;
    standing("ready").await;
    // Whoever had only the first gets the second the same way.
    fs::remove_file(skills.join("tollgate/SKILL.md"))?;
    standing("different").await;
    give().await;
    standing("ready").await;
    Ok(())
}

/// The example in the skill is what Claude Code follows, so it has to be one Tollgate reads.
#[test]
fn the_skills_own_example_is_one_tollgate_reads() {
    let skill = fs::read_to_string("skills/add-to-tollgate/SKILL.md").unwrap();
    let example = skill.split("```json\n").nth(1).unwrap().split("```").next().unwrap();
    assert_eq!(project_suggestions::read(example).unwrap()[0].name, "shop-api");
}
