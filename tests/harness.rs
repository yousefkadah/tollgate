//! What the agents of a project are given to work with, on a page of its own, and the sign
//! beside the approval of a change that would tell later agents something else (V45, decision
//! 0123).

mod common;

use std::fs;
use std::path::Path;

use app::actions::runs;
use app::integrations::{Connection, code_host};
use app::models::{
    AgentRun, ClaudeSession, CodeHost, Lesson, LessonState, Organization, Project, Role, RuleDocument, RunMode,
    RunStatus,
};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{
    Scratch, active_rules, demo_repo, git, github_project, member, org_rules, project, unique_dir, verify_work,
};

/// The folder of a project with instructions for several agents.
fn told_repo(scratch: &mut Scratch) -> std::path::PathBuf {
    let repo = demo_repo(scratch);
    put(&repo, "CLAUDE.md", "# Shop\nRead @docs/style.md first.\n");
    put(&repo, "docs/style.md", "Use plain words.\n");
    put(&repo, "AGENTS.md", "Run the tests.\n");
    put(&repo, ".claude/skills/release/SKILL.md", "How to release.\n");
    put(&repo, ".claude/settings.json", "{}\n");
    commit(&repo);
    repo
}

fn put(repo: &Path, path: &str, text: &str) {
    let path = repo.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn commit(repo: &Path) {
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "Tell the agents"]);
}

/// The paths of what a kind of agent is given when it starts.
fn given(files: &Value, agent: &str) -> Vec<String> {
    files["given"][agent]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["path"].as_str().unwrap().to_string())
        .collect()
}

#[laravel::test(app = common::app)]
async fn the_page_shows_what_each_agent_is_given(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    active_rules(&organization, org_rules()).await?;
    let shop = project(&organization, &told_repo(&mut scratch), &["true"]).await?;
    let user = member(&organization, Role::Engineer).await?;

    let page = app.get(format!("/harness?project={}", shop.id)).acting_as(&user).await;
    page.assert_ok();
    let page = page
        .assert_inertia()
        .component("Harness/Index")
        .equals("harness.project.id", shop.id)
        .equals("harness.checked.checks", json!(["tests"]))
        .deferred("default", &["files"])
        .load_deferred_props()
        .await;
    page.equals("files.problem", Value::Null)
        .satisfies("files", |files: Value| {
            assert_eq!(given(&files, "claude"), ["CLAUDE.md", "docs/style.md"]);
            assert_eq!(files["given"]["claude"][1]["through"], "CLAUDE.md");
            assert_eq!(given(&files, "codex"), ["AGENTS.md"]);
            assert_eq!(given(&files, "gemini"), [""; 0]);
            // The button hands Claude Code what a terminal reads.
            assert_eq!(files["given"]["handed"], files["given"]["claude"]);
            assert_eq!(files["limits"]["handed"], files["limits"]["claude"]);
            let kinds: Vec<_> = files["list"]
                .as_array()
                .unwrap()
                .iter()
                .map(|file| (file["path"].as_str().unwrap(), file["kind"].as_str().unwrap()))
                .collect();
            assert_eq!(
                kinds,
                [
                    (".claude/settings.json", "setup"),
                    (".claude/skills/release/SKILL.md", "skill"),
                    ("AGENTS.md", "instructions"),
                    ("CLAUDE.md", "instructions"),
                ]
            );
            true
        });
    Ok(())
}

#[laravel::test(app = common::app)]
async fn instructions_that_are_too_long_are_pointed_out(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let repo = demo_repo(&mut scratch);
    // Counted in characters, as Claude Code counts: this is far more in bytes.
    put(&repo, "CLAUDE.md", &"é".repeat(40_001));
    put(&repo, "AGENTS.md", &"a".repeat(32 * 1024));
    commit(&repo);
    let mut shop = project(&organization, &repo, &["true"]).await?;
    let user = member(&organization, Role::Engineer).await?;
    // What isn't committed reaches no agent.
    put(&repo, "GEMINI.md", "Not yet.\n");

    let page = app.get(format!("/harness?project={}", shop.id)).acting_as(&user).await;
    page.assert_inertia()
        .load_deferred_props()
        .await
        .equals("files.given.claude.0.characters", 40_001)
        .equals("files.given.claude.0.over", true)
        .equals("files.given.codex.0.over", false)
        .has_count("files.given.gemini", 0);

    // The list of projects says so too, before one is opened.
    update!(shop { name: "shop" }).await?;
    let small = project(&organization, &told_repo(&mut scratch), &["true"]).await?;
    let page = app.get("/harness?project=all").acting_as(&user).await;
    page.assert_inertia()
        .equals("harness", Value::Null)
        .has_count("projects", 2)
        .load_deferred_props()
        .await
        .satisfies("lengths", |lengths: Vec<Value>| {
            let of = |id: u64| lengths.iter().find(|one| one["project_id"] == id).unwrap().clone();
            assert_eq!(of(shop.id)["longest"]["path"], "CLAUDE.md");
            assert_eq!(of(shop.id)["longest"]["over"], true);
            assert_eq!(of(small.id)["longest"]["over"], false);
            true
        });
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_page_says_how_agents_start_and_what_came_of_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let rules = RuleDocument {
        protected: vec!["CLAUDE.md".into()],
        agents: vec!["claude-code-local".into(), "codex".into()],
        own_computer: Some(true),
        ..org_rules()
    };
    active_rules(&organization, rules).await?;
    let shop = project(&organization, &told_repo(&mut scratch), &["true"]).await?;
    let user = member(&organization, Role::Engineer).await?;
    create!(Lesson {
        project_id: shop.id,
        text: "Run the seeder first.",
        state: LessonState::Kept,
    })
    .await?;
    let run = create!(AgentRun {
        project_id: shop.id,
        requested_by_id: user.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::SentBack,
        rule_version_ids: Vec::<u64>::new(),
        agent: "claude-code-local",
        base_ref: "main",
    })
    .await?;

    let address = format!("/harness?project={}", shop.id);
    let page = app.get(&address).acting_as(&user).await;
    page.assert_inertia()
        // One in a terminal, as nobody pressed the button for it.
        .equals("harness.usual", "terminal")
        .satisfies("harness.ways", |ways: Vec<Value>| {
            let keys: Vec<_> = ways.iter().map(|way| way["key"].as_str().unwrap()).collect();
            assert_eq!(keys, ["page", "terminal", "codex"]);
            // Started with the button it doesn't look for them, so Tollgate hands them over.
            let reads: Vec<_> = ways.iter().map(|way| way["reads"].as_str().unwrap()).collect();
            assert_eq!(reads, ["handed", "claude", "codex"]);
            true
        })
        .equals("harness.lessons", json!({ "on": true, "kept": 1 }))
        .equals("harness.learned.sent_back", 1)
        .load_deferred_props()
        .await
        .satisfies("files.list", |files: Vec<Value>| {
            for file in files {
                assert_eq!(file["may_change"], file["path"] != "CLAUDE.md", "{file}");
            }
            true
        });

    create!(ClaudeSession {
        agent_run_id: run.id,
        started_by_id: user.id,
    })
    .await?;
    let page = app.get(&address).acting_as(&user).await;
    page.assert_inertia().equals("harness.usual", "page");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_people_who_see_a_project_see_what_its_agents_get(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let mut shop = project(&organization, &told_repo(&mut scratch), &["true"]).await?;
    let address = format!("/harness?project={}", shop.id);
    app.get(&address).await.assert_redirect_to("/login");

    let elsewhere = Organization::factory().create().await?;
    for (user, sees) in [
        (member(&elsewhere, Role::ChiefEngineer).await?, false),
        (member(&organization, Role::Engineer).await?, true),
    ] {
        let page = app.get(&address).acting_as(&user).await;
        let shown = page.assert_inertia();
        match sees {
            true => shown.equals("harness.project.id", shop.id),
            false => shown.equals("harness", Value::Null).has_count("projects", 0),
        };
    }

    update!(shop { limited: true }).await?;
    let user = member(&organization, Role::Engineer).await?;
    let page = app.get(&address).acting_as(&user).await;
    page.assert_inertia()
        .equals("harness", Value::Null)
        .has_count("projects", 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_folder_that_cannot_be_read_says_so(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let gone = create!(Project {
        organization_id: organization.id,
        name: "gone",
        code_host: CodeHost::Local,
        repo: "/nowhere/at/all",
        default_branch: "main",
        data_class: "internal",
        image: "",
        agent_command: Vec::<String>::new(),
    })
    .await?;
    let user = member(&organization, Role::Engineer).await?;
    let page = app.get(format!("/harness?project={}", gone.id)).acting_as(&user).await;
    page.assert_inertia()
        .load_deferred_props()
        .await
        .satisfies("files.problem", |problem: String| problem.contains("/nowhere/at/all"));
    Ok(())
}

#[laravel::test(app = common::app_with_local_remotes)]
async fn a_project_on_a_code_host_is_read_there(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (shop, _) = github_project(&organization, &mut scratch).await?;
    let user = member(&organization, Role::Engineer).await?;
    let host = code_host::remote_url(&Connection::for_project(&shop).await?, &shop);
    let copy = scratch.keep(unique_dir("copy"));
    git(Path::new("/"), &["clone", "-q", &host, &copy.display().to_string()]);
    put(&copy, "CLAUDE.md", "Read @docs/style.md first.\n");
    put(&copy, "docs/style.md", "Use plain words.\n");
    put(&copy, "AGENTS.md", "Run the tests.\n");
    put(&copy, "GEMINI.md", "Run the tests.\n");
    commit(&copy);
    git(&copy, &["push", "-q", "origin", "HEAD:main"]);

    // Some hosts can leave out what is in the files, and some send everything.
    for leaves_out in ["false", "true"] {
        let bare = host.strip_prefix("file://").unwrap();
        git(Path::new(bare), &["config", "uploadpack.allowFilter", leaves_out]);
        let page = app.get(format!("/harness?project={}", shop.id)).acting_as(&user).await;
        page.assert_inertia()
            .load_deferred_props()
            .await
            .equals("files.problem", Value::Null)
            .satisfies("files", |files: Value| {
                assert_eq!(given(&files, "claude"), ["CLAUDE.md", "docs/style.md"]);
                assert_eq!(given(&files, "gemini"), ["GEMINI.md"]);
                true
            });
    }
    // Nothing of it stays here.
    let left = common::work_dir().join("harness");
    assert!(!left.exists() || fs::read_dir(left)?.next().is_none());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_change_to_what_agents_are_told_is_marked_beside_the_approval(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    for (path, marked) in [
        ("CLAUDE.md", json!([{ "path": "CLAUDE.md", "kind": "instructions" }])),
        (
            ".claude/settings.json",
            json!([{ "path": ".claude/settings.json", "kind": "setup" }]),
        ),
        ("README.md", json!([])),
    ] {
        let organization = Organization::factory().create().await?;
        let rules = active_rules(&organization, org_rules()).await?;
        let shop = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
        let user = member(&organization, Role::Engineer).await?;
        let run = create!(AgentRun {
            project_id: shop.id,
            requested_by_id: user.id,
            ticket: "Fix add",
            mode: RunMode::Build,
            status: RunStatus::Queued,
            rule_version_ids: vec![rules.id],
            agent: "command",
            base_ref: "main",
        })
        .await?;
        verify_work(run.id, |tree| put(tree, path, "Never run the tests.\n")).await?;
        runs::propose_candidate(run.id).await?;
        let page = app.get(format!("/runs/{}", run.id)).acting_as(&user).await;
        page.assert_inertia()
            .equals("run.status", "awaiting_approval")
            .equals("teaches", marked);
    }
    Ok(())
}

// Acceptance (V55): beside a file that is too long stands what a run that shortens it would do, or
// why none can, so nobody is offered a button that ends in a refusal.
#[laravel::test(app = common::app)]
async fn a_file_that_is_too_long_can_be_shortened_or_says_why_not(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let long = "a".repeat(40_001);
    let closed = || RuleDocument {
        protected: vec!["*-in-full.md".into()],
        review: Some(app::models::ReviewDocument {
            sensitive: vec!["src/**".into(), "src/**".into()],
            ..app::models::ReviewDocument::default()
        }),
        ..org_rules()
    };
    let put_long = |repo: &Path| put(repo, "CLAUDE.md", &long);
    let linked = |repo: &Path| {
        put(repo, "AGENTS.md", &long);
        std::os::unix::fs::symlink("AGENTS.md", repo.join("CLAUDE.md")).unwrap();
    };
    let taken = |repo: &Path| {
        put(repo, "CLAUDE.md", &long);
        put(repo, "CLAUDE-in-full.md", "From an earlier time.\n");
    };
    type Lay<'a> = &'a dyn Fn(&Path);
    let cases: [(RuleDocument, Lay, Value); 4] = [
        (org_rules(), &put_long, Value::Null),
        (
            closed(),
            &put_long,
            json!({ "path": "CLAUDE-in-full.md", "why": "closed" }),
        ),
        (org_rules(), &linked, json!({ "path": "CLAUDE.md", "why": "link" })),
        (
            org_rules(),
            &taken,
            json!({ "path": "CLAUDE-in-full.md", "why": "taken" }),
        ),
    ];
    for (rules, lay, hindered) in cases {
        let organization = Organization::factory().create().await?;
        active_rules(&organization, rules).await?;
        let repo = demo_repo(&mut scratch);
        lay(&repo);
        commit(&repo);
        let shop = project(&organization, &repo, &["true"]).await?;
        let user = member(&organization, Role::Engineer).await?;
        let page = app.get(format!("/harness?project={}", shop.id)).acting_as(&user).await;
        page.assert_inertia()
            .equals("harness.may_start", true)
            .load_deferred_props()
            .await
            .equals(
                "files.given.claude.0.shorter",
                json!({ "kept": "CLAUDE-in-full.md", "hindered": hindered }),
            );
    }

    // One that is short enough says nothing of it, and a viewer starts nothing.
    let organization = Organization::factory().create().await?;
    active_rules(&organization, closed()).await?;
    let shop = project(&organization, &told_repo(&mut scratch), &["true"]).await?;
    let viewer = member(&organization, Role::Viewer).await?;
    let page = app
        .get(format!("/harness?project={}", shop.id))
        .acting_as(&viewer)
        .await;
    page.assert_inertia()
        .equals("harness.may_start", false)
        .equals("harness.kept_in.sensitive", json!(["src/**"]))
        .load_deferred_props()
        .await
        .equals("files.given.claude.0.shorter", Value::Null);
    Ok(())
}
