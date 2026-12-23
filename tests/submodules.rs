//! Acceptance (V24): a project whose repository links to others, such as folders someone
//! committed by accident, can be tried and worked on. The links are left out of every copy,
//! which the person and the agent are told, and no change may touch them.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use app::actions::runs::{self, RunDirs};
use app::actions::{project_suggestions, rules};
use app::models::{
    AgentRun, CameTo, Organization, ProjectSuggestion, Role, RuleDocument, RuleLevel, RuleSet, RunEvent, RunMode,
    RunStatus, User,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tollgate_core::sandbox::Stop;

use common::{IMAGE, Scratch, active_rules, demo_repo, docker_ready, git, git_output, member, org_rules, project};

const LINKS: [&str; 2] = [".worktrees/agent-one", ".worktrees/agent-two"];

/// The demo repository, with two work trees of its own committed by accident.
fn linked_repo(scratch: &mut Scratch) -> PathBuf {
    let repo = demo_repo(scratch);
    let commit = git_output(&repo, &["rev-parse", "HEAD"]);
    for link in LINKS {
        let entry = format!("160000,{commit},{link}");
        git(&repo, &["update-index", "--add", "--cacheinfo", &entry]);
    }
    git(&repo, &["commit", "--quiet", "-m", "oops"]);
    repo
}

/// A run on `repo` that is sealed, under rules that let its agent write anywhere but in the
/// tests, with the person who started it.
async fn sealed_run(repo: &Path) -> laravel::Result<(AgentRun, User)> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let version = active_rules(&organization, org_rules()).await?;
    let project = project(&organization, repo, &["true"]).await?;
    let run = create!(AgentRun {
        project_id: project.id,
        requested_by_id: engineer.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Queued,
        rule_version_ids: vec![version.id],
        agent: "command",
        base_ref: "main",
    })
    .await?;
    runs::seal(run.id).await?;
    Ok((AgentRun::find_or_fail(run.id).await?, engineer))
}

#[laravel::test(app = common::app)]
async fn a_run_leaves_the_links_out_and_says_so(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (run, engineer) = sealed_run(&linked_repo(&mut scratch)).await?;
    assert_eq!(
        run.submodules.as_deref().map(Vec::as_slice),
        Some(&LINKS.map(String::from)[..])
    );

    let sealed = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq("sealed"))
        .first_or_fail()
        .await?;
    let told: Value = serde_json::from_str(&sealed.payload)?;
    assert_eq!(told["submodules"], json!(LINKS));

    let work = runs::prepare_work_tree(&run).await?;
    assert!(!work.join(".worktrees").exists());
    // So the agent neither misses them nor puts something there.
    let task = runs::agent_task(&run).await?;
    assert!(
        task.contains("Fix add") && task.contains(".worktrees/agent-one"),
        "{task}"
    );

    fs::write(work.join("src/lib.rs"), "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").unwrap();
    assert!(runs::inspect(run.id).await?);
    let patch = AgentRun::find_or_fail(run.id).await?.patch_text().unwrap();
    assert!(patch.contains("src/lib.rs") && !patch.contains(".worktrees"), "{patch}");

    app.get(format!("/runs/{}", run.id))
        .acting_as(&engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("run.submodules", json!(LINKS));

    // A run on a repository without links says nothing about them.
    let (plain, _) = sealed_run(&demo_repo(&mut scratch)).await?;
    assert_eq!(plain.submodules, None);
    assert_eq!(runs::agent_task(&plain).await?, "Fix add");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_change_inside_a_link_is_refused(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (run, _) = sealed_run(&linked_repo(&mut scratch)).await?;
    let work = runs::prepare_work_tree(&run).await?;
    fs::create_dir_all(work.join(LINKS[0])).unwrap();
    fs::write(work.join(LINKS[0]).join("notes.md"), "mine\n").unwrap();

    assert!(!runs::inspect(run.id).await?);
    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::Rejected);
    assert!(run.patch.is_none());
    let why = run.failure.as_deref().unwrap();
    assert!(why.contains(LINKS[0]) && why.contains("another repository"), "{why}");
    assert!(!RunDirs::of(run.id).root.exists());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_prepared_project_with_links_can_be_tried(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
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

    let repo = linked_repo(&mut scratch);
    let file = repo.join("prepared.json");
    let prepared = json!({ "projects": [{
        "folder": repo.display().to_string(),
        "name": "adder",
        "about": "Adds numbers.",
        "branch": "main",
        "image": IMAGE,
        "checks": [{ "name": "tests", "command": "grep -q 'a - b' src/lib.rs" }],
    }] });
    fs::write(&file, prepared.to_string()).unwrap();
    app.command(&format!("tollgate:suggest-projects {}", file.display()))
        .await
        .assert_successful()
        .assert_output_contains("tests passed")
        .assert_output_contains(".worktrees/agent-one")
        .assert_output_contains("committed by accident");

    app.get("/projects")
        .acting_as(&person)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("organizations.0.suggestions.0.proven", true)
        .equals("organizations.0.suggestions.0.trial.submodules", json!(LINKS))
        .equals("organizations.0.suggestions.0.trial.stray_submodules", true);

    // One that says where its links come from means to have them.
    let sources = "[submodule \"one\"]\n\tpath = .worktrees/agent-one\n\turl = https://example.com/one.git\n";
    fs::write(repo.join(".gitmodules"), sources).unwrap();
    git(&repo, &["add", ".gitmodules"]);
    git(&repo, &["commit", "--quiet", "-m", "mean it"]);
    let mut suggestion = ProjectSuggestion::query().first_or_fail().await?;
    let trial = project_suggestions::try_out(&mut suggestion, &Stop::new(), |_| {})
        .await?
        .unwrap();
    assert!(
        trial.checks.iter().all(|check| check.came_to == CameTo::Passed),
        "{trial:?}"
    );
    assert_eq!((trial.submodules.len(), trial.stray_submodules), (2, false));
    Ok(())
}
