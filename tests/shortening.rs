//! Acceptance (V55, decision 0138): an instruction file that agents can't take in is shortened by
//! a run like any other. Its old text is moved word for word before the agent starts, the run may
//! change those two files and no other, and its page says what became of them.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use app::actions::harness;
use app::actions::runs::{self, NewRun};
use app::models::{
    AgentRun, AutomaticDocument, CheckSpec, Organization, Project, ReviewDocument, Role, RuleDocument, RuleLevel,
    RuleSet, RuleStatus, RuleVersion, RunMode, RunStatus, TestsDocument, User, WorkerLocation,
};
use app::workers::{Assignment, Work, coordinator};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::workflow;
use serde_json::{Value, json};
use tollgate_core::bundle::Bundle;
use tollgate_core::hash::Digest;
use tollgate_core::patch::Patch;
use tollgate_core::rules::DataClass;
use tollgate_core::seal::Seal;
use tollgate_core::shortening::Shortening;

use common::place::{KEY, Place};
use common::terminal::{self, Terminal, beside};
use common::{Scratch, demo_repo, git, member, org_rules, project, unique_dir, verify_work};

const SHORT: &str = "# Shop\n\nUse whole cents.\n";

/// What agents can't take in: more than 40,000 characters.
fn long() -> String {
    format!(
        "# Shop\n\nUse whole cents.\n\n## Releases\n\n{}\n",
        "Größe ".repeat(8_000)
    )
}

fn claude() -> Shortening {
    Shortening::of("CLAUDE.md").unwrap()
}

fn rules() -> RuleDocument {
    RuleDocument {
        writable: Some(vec!["**".into()]),
        ..org_rules()
    }
}

fn check(script: &str) -> CheckSpec {
    CheckSpec {
        name: "tests".into(),
        command: vec!["sh".into(), "-c".into(), script.into()],
    }
}

struct Here {
    organization: Organization,
    engineer: User,
    project: Project,
}

/// A project whose `CLAUDE.md` is too long, in a Tollgate that one person has to themselves.
async fn here(scratch: &mut Scratch, rules: RuleDocument) -> laravel::Result<Here> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::ChiefEngineer).await?;
    let set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: "Organization rules",
    })
    .await?;
    create!(RuleVersion {
        rule_set_id: set.id,
        number: 1,
        fingerprint: rules.fingerprint(),
        document: rules,
        status: RuleStatus::Active,
        proposed_by_id: engineer.id,
        approved_by_id: engineer.id,
        self_approved: true,
        activated_at: laravel::now(),
    })
    .await?;
    let repo = demo_repo(scratch);
    fs::write(repo.join("CLAUDE.md"), long()).unwrap();
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-qm", "Tell the agents"]);
    Ok(Here {
        project: project(&organization, &repo, &["true"]).await?,
        engineer,
        organization,
    })
}

fn new(agent: &str, mode: RunMode) -> NewRun {
    NewRun {
        ticket: harness::shortening_task(&claude()),
        mode,
        agent: agent.into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
        security: Vec::new(),
    }
}

async fn start(here: &Here) -> laravel::Result<AgentRun> {
    runs::submit_shortening(&here.project, &here.engineer, new("command", RunMode::Build), &claude()).await
}

async fn reloaded(run: &AgentRun) -> laravel::Result<AgentRun> {
    AgentRun::find_or_fail(run.id).await
}

fn changed(run: &AgentRun) -> Vec<String> {
    run.changes
        .as_ref()
        .unwrap()
        .iter()
        .map(|change| change.path.clone())
        .collect()
}

/// What the page of `run` says became of the file.
async fn said(app: &Application, here: &Here, run: &AgentRun) -> Value {
    let page = app.get(format!("/runs/{}", run.id)).acting_as(&here.engineer).await;
    page.assert_ok();
    page.assert_inertia().prop("shortened").cloned().unwrap_or_default()
}

#[laravel::test(app = common::app)]
async fn its_agent_finds_the_old_text_moved_and_the_page_says_what_it_made(app: Application) -> laravel::Result<()> {
    let _workflow = workflow::fake();
    let mut scratch = Scratch::new();
    let here = here(&mut scratch, rules()).await?;
    let run = start(&here).await?;
    assert_eq!(run.shortens.as_deref(), Some("CLAUDE.md"));
    let task = runs::agent_task(&run).await?;
    assert!(task.contains("This run may change no other file"), "{task}");

    let run = verify_work(run.id, |tree| {
        assert!(!tree.join("CLAUDE.md").exists());
        assert_eq!(fs::read_to_string(tree.join("CLAUDE-in-full.md")).unwrap(), long());
        fs::write(tree.join("CLAUDE.md"), SHORT).unwrap();
    })
    .await?;
    assert_eq!(changed(&run), ["CLAUDE-in-full.md", "CLAUDE.md"]);
    runs::propose_candidate(run.id).await?;
    assert_eq!(
        said(&app, &here, &run).await,
        json!({
            "path": "CLAUDE.md",
            "kept": "CLAUDE-in-full.md",
            "kept_whole": true,
            "before": long().chars().count(),
            "after": SHORT.chars().count(),
            "over": false,
        })
    );
    Ok(())
}

/// A deployment whose agents run on this machine, without Docker.
fn local_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

// The whole way, with an agent that runs commands. Its first try misses what a check asks for, so
// another attempt goes on from the change so far: started afresh, it would have to read it all
// again.
#[laravel::test(app = local_app)]
async fn another_attempt_goes_on_from_the_change_so_far(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let retrying = RuleDocument {
        automatic: Some(AutomaticDocument {
            retry_checks: Some(true),
            ..AutomaticDocument::default()
        }),
        review: Some(ReviewDocument {
            attempts: Some(2),
            ..ReviewDocument::default()
        }),
        checks: vec![check("grep -q 'whole cents' CLAUDE.md && grep -q Releases CLAUDE.md")],
        ..rules()
    };
    let mut here = here(&mut scratch, retrying).await?;
    let work = "if [ -e CLAUDE.md ]; then echo 'Releases: see CLAUDE-in-full.md' >> CLAUDE.md; else echo 'Use whole cents.' > CLAUDE.md; fi";
    let project = &mut here.project;
    update!(project {
        agent_command: vec!["sh".to_string(), "-c".to_string(), work.to_string()]
    })
    .await?;
    let first = start(&here).await?;
    let mut next = None;
    terminal::until("no other attempt was started", async || {
        next = AgentRun::first_where(AgentRun::previous_run_id.eq(first.id))
            .await
            .unwrap();
        next.is_some()
    })
    .await;
    let mut next = next.unwrap();
    assert!(next.carries_on);
    assert_eq!(next.shortens.as_deref(), Some("CLAUDE.md"));
    let passed = |run: &AgentRun| {
        run.report
            .as_ref()
            .is_some_and(|report| report.checks.iter().all(|check| check.passed))
    };
    terminal::until("the next attempt never ended", async || {
        next = reloaded(&next).await.unwrap();
        passed(&next)
    })
    .await;
    assert_eq!(changed(&next), ["CLAUDE-in-full.md", "CLAUDE.md"]);
    let told = said(&app, &here, &next).await;
    assert_eq!(told["kept_whole"], true);
    assert_eq!(
        told["after"],
        "Use whole cents.\nReleases: see CLAUDE-in-full.md\n".len()
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn it_may_change_no_other_file(app: Application) -> laravel::Result<()> {
    let _workflow = workflow::fake();
    let mut scratch = Scratch::new();
    let here = here(&mut scratch, rules()).await?;
    let run = start(&here).await?;
    runs::seal(run.id).await?;
    let tree = runs::prepare_work_tree(&reloaded(&run).await?).await?;
    fs::write(tree.join("CLAUDE.md"), SHORT).unwrap();
    fs::write(tree.join("src/lib.rs"), "// gone\n").unwrap();
    assert!(!runs::inspect(run.id).await?);
    let run = reloaded(&run).await?;
    assert_eq!(run.status, RunStatus::Rejected);
    assert!(run.failure.unwrap().contains("src/lib.rs"));

    // One that wrote nothing has nothing to approve.
    let run = start(&here).await?;
    runs::seal(run.id).await?;
    runs::prepare_work_tree(&reloaded(&run).await?).await?;
    assert!(!runs::inspect(run.id).await?);
    let run = reloaded(&run).await?;
    assert_eq!(run.status, RunStatus::Failed);
    assert_eq!(
        run.failure.as_deref(),
        Some("The agent wrote no shorter CLAUDE.md, so there is nothing to check.")
    );

    // An old text that was changed after all is said, not hidden.
    let run = start(&here).await?;
    let run = verify_work(run.id, |tree| {
        fs::write(tree.join("CLAUDE.md"), "é".repeat(40_001)).unwrap();
        fs::write(tree.join("CLAUDE-in-full.md"), "Less.\n").unwrap();
    })
    .await?;
    let told = said(&app, &here, &run).await;
    assert_eq!((&told["kept_whole"], &told["after"]), (&json!(false), &Value::Null));

    let run = start(&here).await?;
    let run = verify_work(run.id, |tree| {
        fs::write(tree.join("CLAUDE.md"), "é".repeat(40_001)).unwrap();
    })
    .await?;
    let told = said(&app, &here, &run).await;
    assert_eq!((&told["over"], &told["after"]), (&json!(true), &json!(40_001)));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn it_does_not_start_where_it_could_not_end_well(_app: Application) -> laravel::Result<()> {
    let _workflow = workflow::fake();
    let mut scratch = Scratch::new();
    let closed = RuleDocument {
        protected: vec!["CLAUDE.md".into()],
        ..rules()
    };
    let there = here(&mut scratch, closed).await?;
    let refused = start(&there).await.unwrap_err().to_string();
    assert!(refused.contains("keep agents from changing CLAUDE.md"), "{refused}");

    // Rules that ask for tests first mean code. Nobody can write a test for words.
    let always = RuleDocument {
        tests: Some(TestsDocument {
            always: Some(true),
            ..TestsDocument::default()
        }),
        ..rules()
    };
    let there = here(&mut scratch, always).await?;
    assert!(!start(&there).await?.tests_first);

    let there = here(&mut scratch, rules()).await?;
    for new in [
        new("command", RunMode::Analyze),
        NewRun {
            tests_first: true,
            ..new("command", RunMode::Build)
        },
    ] {
        let refused = runs::submit_shortening(&there.project, &there.engineer, new, &claude()).await;
        assert!(refused.is_err());
    }

    // A place that was taken since the page was opened ends the run with the reason.
    let repo = Path::new(&there.project.repo);
    fs::write(repo.join("CLAUDE-in-full.md"), "From an earlier time.\n").unwrap();
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-qm", "Keep the old text"]);
    let run = start(&there).await?;
    runs::seal(run.id).await?;
    let run = reloaded(&run).await?;
    assert_eq!(run.status, RunStatus::Failed);
    let failure = run.failure.unwrap();
    assert!(failure.contains("already a file"), "{failure}");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_person_starts_it_from_the_form(app: Application) -> laravel::Result<()> {
    let _workflow = workflow::fake();
    let mut scratch = Scratch::new();
    let here = here(&mut scratch, rules()).await?;
    let form = format!(
        "/runs/create?project_id={}&shorten=CLAUDE.md&agent=codex",
        here.project.id
    );
    let page = app.get(&form).acting_as(&here.engineer).await;
    page.assert_inertia().equals("preview.agent", "codex");
    let asked = page.assert_inertia().prop("shorten").cloned().unwrap();
    assert_eq!(
        (&asked["kept"], &asked["closed"]),
        (&json!("CLAUDE-in-full.md"), &Value::Null)
    );
    let task = asked["task"].as_str().unwrap();
    assert!(task.starts_with("Write a shorter CLAUDE.md."), "{task}");
    assert!(task.contains("30,000 characters at most"), "{task}");

    // Nothing starts before they press it.
    assert_eq!(AgentRun::query().count().await?, 0);
    let project = here.project.id.to_string();
    let sent = [
        ("project_id", project.as_str()),
        ("mode", "build"),
        ("agent", "command"),
        ("ticket", task),
        ("shorten", "CLAUDE.md"),
    ];
    app.post("/runs")
        .acting_as(&here.engineer)
        .form(sent)
        .await
        .assert_redirect();
    let run = AgentRun::query().first().await?.unwrap();
    assert_eq!(run.shortens.as_deref(), Some("CLAUDE.md"));

    for path in ["src/lib.rs", "../CLAUDE.md", ".claude/rules/style.md"] {
        let form = format!("/runs/create?project_id={project}&shorten={path}");
        let page = app.get(&form).acting_as(&here.engineer).await;
        page.assert_inertia().equals("shorten", Value::Null);
        let mut sent = sent;
        sent[4].1 = path;
        app.post("/runs")
            .acting_as(&here.engineer)
            .form(sent)
            .await
            .assert_invalid(&["ticket"]);
    }

    let viewer = member(&here.organization, Role::Viewer).await?;
    app.post("/runs").acting_as(&viewer).form(sent).await.assert_forbidden();
    let page = app.get(&form).acting_as(&viewer).await;
    page.assert_inertia().equals("shorten", Value::Null);
    assert_eq!(AgentRun::query().count().await?, 1);

    // Turned back, it is tried again as what it was.
    let run = reloaded(&run).await?;
    app::actions::runs::stop(&run, &here.engineer).await?;
    let again = format!("/runs/create?project_id={project}&again={}", run.id);
    let page = app.get(&again).acting_as(&here.engineer).await;
    page.assert_inertia().equals("shorten.path", "CLAUDE.md");
    Ok(())
}

/// A deployment that hands agents and checks to workers.
fn workers_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_EXECUTION", "workers")
        .create()
}

#[laravel::test(app = workers_app)]
async fn a_worker_gets_the_old_text_moved_too(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = here(&mut scratch, rules()).await?;
    let (_, token) = coordinator::register(
        &here.organization,
        "build-1",
        WorkerLocation::Private,
        DataClass::Internal,
    )
    .await?;
    let run = start(&here).await?;
    let mut claimed = None;
    terminal::until("the agent's job never came", async || {
        let asked = app.post("/api/worker/claims").token(&token);
        let answer = asked.json(json!({ "sandbox": "docker" })).await;
        claimed = (answer.status().as_u16() == 200).then(|| answer.json());
        claimed.is_some()
    })
    .await;
    let assignment: Assignment = serde_json::from_value(claimed.unwrap()).unwrap();
    let Work::Agent(job) = &assignment.work else {
        panic!("not an agent's job")
    };
    let sealed = app
        .get(format!("/api/worker/jobs/{}/seal", assignment.job))
        .token(&token)
        .await
        .bytes()
        .to_vec();
    let dir = scratch.keep(unique_dir("worker"));
    fs::create_dir_all(&dir).unwrap();
    let tree: PathBuf = dir.join("tree");
    let seal = Seal {
        base_commit: assignment.base_commit.clone(),
        included: Vec::new(),
        manifest: Bundle::from_bytes(&sealed).unwrap().unpack(&tree).unwrap(),
        submodules: Vec::new(),
        dir: tree,
    };
    let begun = job.goes_on_from.as_ref().expect("the old text, moved");
    let patch = Patch::new(
        STANDARD.decode(&begun.patch).unwrap(),
        Digest::from_hex(&begun.tree).unwrap(),
    );
    patch.apply(&seal, &dir.join("changed")).unwrap();
    assert!(!dir.join("changed/CLAUDE.md").exists());
    assert_eq!(
        fs::read_to_string(dir.join("changed/CLAUDE-in-full.md")).unwrap(),
        long()
    );
    assert_eq!(reloaded(&run).await?.status, RunStatus::Running);
    Ok(())
}

// The person's own Claude Code, started with the button: it runs no command, so this is the only
// way it could ever move hundreds of pages.
#[laravel::test]
async fn claude_code_writes_it_on_a_persons_computer() -> laravel::Result<()> {
    let place = Place::new(KEY);
    let app = beside(&place);
    app.scope(async || -> laravel::Result<()> {
        laravel::db::migrate().await?;
        let mut scratch = Scratch::new();
        let own = RuleDocument {
            own_computer: Some(true),
            checks: vec![check("test -s CLAUDE-in-full.md")],
            ..rules()
        };
        let here = here(&mut scratch, own).await?;
        terminal::claude(
            &place,
            &format!(
                "cat > \"{}/told\"\ntest ! -e CLAUDE.md || exit 1\nprintf '{}' > CLAUDE.md\nprintf '%s\\n' '{}'",
                place.work.display(),
                SHORT.replace('\n', "\\n"),
                json!({ "type": "result", "subtype": "success", "is_error": false, "result": "It is short now." })
            ),
        );
        let run = runs::submit_shortening(
            &here.project,
            &here.engineer,
            new("claude-code-local", RunMode::Assist),
            &claude(),
        )
        .await?;
        let asked = app::actions::claude_sessions::Asked::default();
        let session = app::actions::claude_sessions::ask(&run, &here.engineer, asked).await?;
        let mut program = Terminal::types(&place, &["tollgate:claude-alone", &session.id.to_string()]);
        program.ends();
        let run = reloaded(&run).await?;
        assert_eq!(run.status, RunStatus::Completed, "{:?} {}", run.failure, program.said());
        assert_eq!(changed(&run), ["CLAUDE-in-full.md", "CLAUDE.md"]);
        // It is told about the file by its task, and not that it should have read it before.
        let told = fs::read_to_string(place.work.join("told")).unwrap();
        assert!(told.contains("Write a shorter CLAUDE.md."), "{told}");
        assert!(!told.contains("too long to be given to you here"), "{told}");
        assert_eq!(said(&app, &here, &run).await["kept_whole"], true);
        Ok(())
    })
    .await?;
    drop(app);
    place.gone();
    Ok(())
}
