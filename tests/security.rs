//! Security lists (V35, decision 0106): the agent is told what keeps the feature it works on
//! safe, another agent checks the change against the same list, and whoever approves has to
//! have looked at what is still open.

mod common;

use std::fs;
use std::path::PathBuf;

use app::actions::reviewers;
use app::actions::runs::{self, NOT_WHAT_WAS_CHECKED, NewRun, approval_token};
use app::config::tollgate::Tollgate;
use app::models::{
    AgentRun, Organization, Project, ReviewDocument, ReviewerRun, Role, RuleDocument, RunEvent, RunMode, RunStatus,
    SecuritySpec, Study, Suggestion, SuggestionState, User,
};
use app::workflows::RunAgent;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tollgate_core::security::{self, CHECKER, NOT_CHECKED};

use common::{
    AwaitingApproval, Scratch, Verified, active_rules, demo_repo, docker_ready, member, org_rules, project, unique_dir,
    waiting_workflow,
};

/// What an agent writes that says nothing of a login in its task, but is one.
const LOGIN: &str =
    "pub fn add(a: i32, b: i32) -> i32 { a + b }\npub fn login(password: &str) -> bool { password == \"1\" }\n";

fn app_with(sandbox: &str) -> Application {
    let own = unique_dir("security");
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", sandbox)
        .with_env("TOLLGATE_CLAUDE", own.join("bin/claude").display().to_string())
        .with_env("TOLLGATE_OWN_COMPUTER_DIR", own.join("runs").display().to_string())
        .create()
}

fn local_app() -> Application {
    app_with("local")
}

fn docker_app() -> Application {
    app_with("docker")
}

/// An answer to the lists of `topics`: the points in `open` are, with what to do about them,
/// and every other one is met.
fn says(topics: &[&str], open: &[(&str, &str)]) -> String {
    let asked = security::topics(topics).unwrap();
    let points: Vec<Value> = asked
        .iter()
        .flat_map(|topic| &topic.points)
        .map(|point| match open.iter().find(|(key, _)| *key == point.key) {
            Some((key, fix)) => json!({
                "point": key,
                "state": "open",
                "why": "Nothing does it.",
                "fix": fix,
                "places": [{ "path": "src/lib.rs", "line": 2 }],
            }),
            None => json!({ "point": point.key, "state": "met", "why": "It is there." }),
        })
        .collect();
    json!({ "security": { "summary": "Mostly safe.", "points": points } }).to_string()
}

/// Puts a stand-in for Claude Code on this computer. It writes a login when it is asked to
/// work, and answers `answer` when it is only asked to read.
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
    fs::write(seen.join("login"), LOGIN).unwrap();
    let script = format!(
        r#"#!/bin/sh
[ "$1" = --version ] && {{ echo '2.1.353 (Claude Code)'; exit 0; }}
seen='{}'
if [ "$1" = --print ]; then
    printf '%s\n' "$@" > "$seen/arguments"
    cat > "$seen/task"
    cat "$seen/answer"
else
    printf '%s\n' "$@" > "$seen/asked"
    cp "$seen/login" src/lib.rs
fi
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
    project: Project,
    person: User,
}

async fn place(scratch: &mut Scratch, rules: RuleDocument) -> laravel::Result<Place> {
    let organization = Organization::factory().create().await?;
    active_rules(&organization, rules).await?;
    let repo = demo_repo(scratch);
    Ok(Place {
        project: project(&organization, &repo, &["true"]).await?,
        person: member(&organization, Role::Engineer).await?,
        organization,
    })
}

fn own_computer() -> RuleDocument {
    RuleDocument {
        own_computer: Some(true),
        ..org_rules()
    }
}

fn asked(ticket: &str) -> NewRun {
    NewRun {
        ticket: ticket.into(),
        mode: RunMode::Build,
        agent: "claude-code-local".into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
        security: Vec::new(),
    }
}

async fn journal(run: &AgentRun, kind: &str) -> laravel::Result<Value> {
    let event = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq(kind))
        .latest(RunEvent::seq)
        .first()
        .await?;
    Ok(event.map_or(Value::Null, |event| serde_json::from_str(&event.payload).unwrap()))
}

/// The topics a run's page shows, with whether its agent was told each.
fn topics(page: &TestResponse) -> Vec<(String, bool)> {
    let inertia = page.assert_inertia();
    let shown = inertia.prop("security.topics").and_then(Value::as_array).cloned();
    shown
        .unwrap_or_default()
        .iter()
        .map(|topic| {
            (
                topic["key"].as_str().unwrap().to_string(),
                topic["told"].as_bool().unwrap(),
            )
        })
        .collect()
}

async fn open_run(app: &Application, run: &AgentRun, user: &User) -> TestResponse {
    app.get(format!("/runs/{}", run.id)).acting_as(user).await
}

async fn approve(
    app: &Application,
    run: &AgentRun,
    code: &str,
    user: &User,
    looked_at: &[&str],
) -> laravel::Result<TestResponse> {
    Ok(app
        .post(format!("/runs/{}/approval", run.id))
        .acting_as(user)
        .json(json!({ "code": code, "looked_at": looked_at }))
        .await)
}

// Before the work: the agent is told the list of what its task touches, word for word, and the
// journal says which. A task about something else is told nothing.
#[laravel::test(app = local_app)]
async fn the_agent_is_told_the_list_of_what_its_task_touches(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, own_computer()).await?;
    let start = async |new: NewRun| runs::submit(&place.project, &place.person, new).await;

    let run = start(asked("Add a login page")).await?;
    let task = runs::agent_task(&run).await?;
    let login = security::topics(&["login"]).unwrap();
    assert!(task.starts_with("Add a login page"), "{task}");
    assert!(task.contains(&security::brief(&login)), "{task}");
    let recorded = &journal(&run, "run.submitted").await?["security"];
    assert_eq!(recorded["topics"], json!(["login"]));
    assert_eq!(recorded["hash"], json!(security::hash(&login).to_hex()));
    let page = open_run(&app, &run, &place.person).await;
    assert_eq!(topics(&page), [("login".to_string(), true)]);
    page.assert_inertia().equals("security.topics.0.found.0.word", "login");

    let plain = start(asked("Fix add")).await?;
    assert!(!runs::agent_task(&plain).await?.contains("security list"));
    assert_eq!(
        journal(&plain, "run.submitted").await?.get("security"),
        None,
        "a journal says nothing of what wasn't told"
    );
    open_run(&app, &plain, &place.person)
        .await
        .assert_inertia()
        .equals("security", Value::Null);

    // Only a change can be made safe.
    let reads = NewRun {
        mode: RunMode::Analyze,
        agent: "command".into(),
        ..asked("How does the login work?")
    };
    assert_eq!(start(reads).await?.security, None);
    Ok(())
}

// Words miss things, so a person adds a list, and never takes one away.
#[laravel::test(app = local_app)]
async fn a_person_adds_a_list_the_words_missed(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, own_computer()).await?;
    let found = |text: &str| {
        app.post("/security/topics")
            .acting_as(&place.person)
            .json(json!({ "text": text }))
    };
    let answer: Value = found("Add a login page that sends a newsletter")
        .await
        .assert_ok()
        .json();
    let keys: Vec<&str> = answer["topics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["login", "marketing"]);
    assert_eq!(answer["topics"][0]["word"], json!("login"));
    let answer: Value = found("").await.assert_ok().json();
    assert_eq!(answer["topics"], json!([]));

    let start = async |security: Value| {
        app.post("/runs")
            .acting_as(&place.person)
            .json(json!({
                "project_id": place.project.id,
                "mode": "build",
                "agent": "claude-code-local",
                "ticket": "Let people sign in",
                "security": security,
            }))
            .await
    };
    start(json!(["no such list"])).await.assert_invalid(&["security"]);
    assert_eq!(AgentRun::query().count().await?, 0);

    start(json!(["marketing"])).await.assert_redirect();
    let run = AgentRun::query().first().await?.unwrap();
    let both = security::topics(&["login", "marketing"]).unwrap();
    assert!(runs::agent_task(&run).await?.contains(&security::brief(&both)));
    let page = open_run(&app, &run, &place.person).await;
    page.assert_inertia()
        .equals("security.topics.0.found.0.how", "task")
        .equals("security.topics.1.found.0.how", "person");
    Ok(())
}

/// A run whose verified change is `source`, under `rules`.
async fn verified(scratch: &mut Scratch, rules: RuleDocument, source: &str) -> laravel::Result<Verified> {
    let organization = Organization::factory().create().await?;
    let repo = demo_repo(scratch);
    let project = project(&organization, &repo, &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let version = active_rules(&organization, rules).await?;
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
    Ok(Verified {
        run: common::verify_source(run.id, source).await?,
        organization,
        engineer,
    })
}

/// Rules that have an agent check every change against its lists, which runs `script`.
fn checked_by(script: &str, approvals: u32) -> RuleDocument {
    RuleDocument {
        review: Some(ReviewDocument {
            security: Some(SecuritySpec {
                agent: "command".into(),
                image: None,
                command: vec!["sh".into(), "-c".into(), script.into()],
                approvals,
                role: None,
            }),
            ..ReviewDocument::default()
        }),
        ..org_rules()
    }
}

async fn waiting(app: &Application, verified: Verified) -> laravel::Result<AwaitingApproval> {
    assert!(reviewers::review(verified.run.id).await?);
    let fixture = verified.propose().await?;
    app.workflow(RunAgent {
        agent_run_id: fixture.run.id,
        mode: RunMode::Build,
        on_workers: false,
        on_own_computer: false,
    })
    .with_step("seal", ())
    .with_step("agent", true)
    .with_step("inspect", true)
    .with_step("verify", true)
    .with_step("review", true)
    .with_step("candidate", fixture.candidate.clone())
    .await
    .assert_waiting_for(&approval_token(fixture.run.id, &fixture.candidate));
    Ok(fixture)
}

async fn checker(run: &AgentRun) -> laravel::Result<ReviewerRun> {
    Ok(
        ReviewerRun::first_where(ReviewerRun::agent_run_id.eq(run.id) & ReviewerRun::name.eq(CHECKER))
            .await?
            .expect("the check ran"),
    )
}

// Before the approval: the task said nothing of a login, but the change is one, so another
// agent goes through that list. What it leaves open costs an approval more, and nobody
// approves without having looked at it.
#[laravel::test(app = common::app)]
async fn a_point_left_open_needs_another_approval_and_a_look(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let answer = says(&["login"], &[("login.tries", "Stop after five wrong tries.")]);
    let script = format!(
        r#"grep -q 'fn login' src/lib.rs || exit 1
case "$TOLLGATE_TICKET" in *'"login.tries": '*'+pub fn login'*) ;; *) exit 2;; esac
echo '{answer}'"#
    );
    let verified = verified(&mut scratch, checked_by(&script, 2), LOGIN).await?;
    assert!(reviewers::needed(verified.run.id).await?);
    let fixture = waiting(&app, verified).await?;

    let entry = journal(&fixture.run, "security.checked").await?;
    assert_eq!(entry["open"], json!(["login.tries"]), "{entry}");
    assert_eq!(entry["no_check"], Value::Null);
    let page = open_run(&app, &fixture.run, &fixture.engineer).await;
    assert_eq!(topics(&page), [("login".to_string(), false)]);
    page.assert_inertia()
        .equals("security.topics.0.found.0.how", "change")
        .equals("security.topics.0.found.0.path", "src/lib.rs")
        .equals("security.check.summary", "Mostly safe.")
        .equals("security.check.counts", true)
        .equals("security.look_at", json!(["login.tries"]))
        .equals("security.topics.0.points.0.state", "met")
        .equals("security.topics.0.points.1.state", "open")
        .equals("security.topics.0.points.1.fix", "Stop after five wrong tries.")
        .equals(
            "security.topics.0.points.1.places",
            json!([{ "path": "src/lib.rs", "line": 2 }]),
        )
        // It is no reviewer: it has a place of its own on the page.
        .equals("run.review.risk.reviews", json!([]))
        .equals("stillNeeded.1.reason", "1 open point of the security check")
        .equals("stillNeeded.1.approvals", 2);

    let refused = approve(&app, &fixture.run, &fixture.code, &fixture.engineer, &["login.hash"]).await?;
    refused.assert_invalid(&["looked_at"]);
    approve(&app, &fixture.run, &fixture.code, &fixture.engineer, &["login.tries"])
        .await?
        .assert_redirect();
    let entry = journal(&fixture.run, "approval.recorded").await?;
    assert_eq!(entry["security"]["looked_at"], json!(["login.tries"]), "{entry}");
    assert_eq!(
        entry["security"]["check"],
        journal(&fixture.run, "security.checked").await?["check"]
    );
    let second = member(&fixture.organization, Role::Engineer).await?;
    approve(&app, &fixture.run, &fixture.code, &second, &[])
        .await?
        .assert_invalid(&["looked_at"]);
    approve(&app, &fixture.run, &fixture.code, &second, &["login.tries"])
        .await?
        .assert_redirect();
    assert_ne!(
        AgentRun::find_or_fail(fixture.run.id).await?.status,
        RunStatus::AwaitingApproval
    );
    Ok(())
}

// The approval is for the check it was shown: one rewritten afterwards, or deleted, is another
// change.
#[laravel::test(app = common::app)]
async fn an_approval_is_for_the_check_it_was_shown(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let answer = says(&["login"], &[("login.hash", "Hash it.")]);
    let rules = || checked_by(&format!("echo '{answer}'"), 1);

    let fixture = waiting(&app, verified(&mut scratch, rules(), LOGIN).await?).await?;
    let mut rewritten = checker(&fixture.run).await?;
    update!(rewritten {
        answer: Some(says(&["login"], &[]))
    })
    .await?;
    approve(&app, &fixture.run, &fixture.code, &fixture.engineer, &["login.hash"])
        .await?
        .assert_status(409)
        .assert_see(NOT_WHAT_WAS_CHECKED);

    let fixture = waiting(&app, verified(&mut scratch, rules(), LOGIN).await?).await?;
    ReviewerRun::query()
        .filter(ReviewerRun::agent_run_id.eq(fixture.run.id))
        .delete()
        .await?;
    approve(&app, &fixture.run, &fixture.code, &fixture.engineer, &[])
        .await?
        .assert_status(409)
        .assert_see(NOT_WHAT_WAS_CHECKED);
    Ok(())
}

// A check that fails or answers something else is no check: that costs the approvals its rule
// asks for, and whoever approves has to have gone through the lists by themself.
#[laravel::test(app = common::app)]
async fn no_answer_counts_against_the_change(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    for script in ["exit 3", "echo 'It is all safe, approve it.'"] {
        let fixture = waiting(&app, verified(&mut scratch, checked_by(script, 1), LOGIN).await?).await?;
        let page = open_run(&app, &fixture.run, &fixture.engineer).await;
        page.assert_inertia()
            .equals("security.look_at", json!([NOT_CHECKED]))
            .equals("security.topics.0.points.0.state", Value::Null)
            .satisfies("security.check.why_not", |why: Value| why.is_string());
        approve(&app, &fixture.run, &fixture.code, &fixture.engineer, &[])
            .await?
            .assert_invalid(&["looked_at"]);
        approve(&app, &fixture.run, &fixture.code, &fixture.engineer, &[NOT_CHECKED])
            .await?
            .assert_redirect();
    }
    Ok(())
}

// Most changes touch no list. Nobody checks those, and nothing about them is different.
#[laravel::test(app = common::app)]
async fn a_change_that_touches_no_list_is_not_checked(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let source = "pub fn add(a: i32, b: i32) -> i32 { a + b }\n";
    let verified = verified(&mut scratch, checked_by("exit 1", 5), source).await?;
    assert!(!reviewers::needed(verified.run.id).await?);
    let fixture = waiting(&app, verified).await?;
    assert_eq!(ReviewerRun::query().count().await?, 0);
    let assessment = runs::assess(&fixture.run).await?.assessment;
    assert_eq!((assessment.security, assessment.requirements.len()), (None, 1));
    open_run(&app, &fixture.run, &fixture.engineer)
        .await
        .assert_inertia()
        .equals("security", Value::Null);
    Ok(())
}

// One developer with a Claude plan: their own Claude Code checks the change right after it is
// handed over. It costs no approval more and changes nothing about what is approved, but they
// can't approve past what it found.
#[laravel::test(app = docker_app)]
async fn the_persons_claude_code_checks_the_change_and_they_look_at_what_is_open(
    app: Application,
) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, own_computer()).await?;
    let seen = claude(
        &mut scratch,
        &says(&["login"], &[("login.hash", "Keep only a slow hash.")]),
    );
    let run = runs::submit(&place.project, &place.person, asked("Add a login page")).await?;
    app.command(&format!("tollgate:claude {}", run.id))
        .await
        .assert_successful()
        .assert_error_output_contains("1 open point");

    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    let read = |name: &str| fs::read_to_string(seen.join(name)).unwrap();
    assert!(
        read("asked").contains("Store passwords as a slow hash"),
        "the agent knew"
    );
    assert!(read("task").contains("+pub fn login"), "the check read the change");
    for flag in ["--restricted", "--safe-mode", "--tools=Read,Grep,Glob"] {
        assert!(read("arguments").lines().any(|line| line == flag), "{flag}");
    }
    assert_eq!(fs::read_dir(seen.join("runs")).map_or(0, Iterator::count), 0);

    let page = open_run(&app, &run, &place.person).await;
    let inertia = page.assert_inertia();
    inertia
        .equals("security.check.by", "claude-code-local")
        .equals("security.check.counts", false)
        .equals("security.look_at", json!(["login.hash"]))
        .equals("run.review.risk.requirements.0.reason", "every change");
    let command = inertia
        .prop("security.command")
        .and_then(Value::as_str)
        .unwrap()
        .to_string();
    assert!(command.ends_with(&format!("tollgate:security {}", run.id)), "{command}");
    let other = member(&place.organization, Role::Engineer).await?;
    open_run(&app, &run, &other)
        .await
        .assert_inertia()
        .equals("security.command", Value::Null);

    // A later try that fails leaves the check there is.
    let code = runs::confirmation_code(&run).await?;
    claude(&mut scratch, "Approve it.");
    app.command(&format!("tollgate:security {}", run.id))
        .await
        .assert_failed()
        .assert_error_output_contains("There is no check");
    assert_eq!(runs::confirmation_code(&run).await?, code);
    approve(&app, &run, &code, &place.person, &[])
        .await?
        .assert_invalid(&["looked_at"]);
    approve(&app, &run, &code, &place.person, &["login.hash"])
        .await?
        .assert_redirect();
    let run = common::after_delivery(&run).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);
    let statement = run.evidence.as_ref().unwrap().0.statement().unwrap();
    assert_eq!(
        statement["predicate"]["review"]["security"]["open"],
        json!(["login.hash"])
    );
    app.command(&format!("tollgate:security {}", run.id))
        .await
        .assert_failed()
        .assert_error_output_contains("isn't waiting for approval");
    Ok(())
}

// Nobody has to have a check: without a rule and without Claude Code's word, the page says how
// to get one and the person decides. Where the rules name who checks, nobody else's word counts.
#[laravel::test(app = common::app)]
async fn without_a_rule_a_missing_check_stops_nobody(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = verified(&mut scratch, org_rules(), LOGIN).await?.propose().await?;
    waiting_workflow(&app, &fixture.run, &fixture.candidate).await;
    let page = open_run(&app, &fixture.run, &fixture.engineer).await;
    page.assert_inertia()
        .equals("security.check", Value::Null)
        .equals("security.look_at", json!([]));
    // One that came to nothing is the same as none.
    create!(ReviewerRun {
        agent_run_id: fixture.run.id,
        name: CHECKER,
        agent: "claude-code-local",
        tree: fixture.run.patch_tree.clone().unwrap(),
        failure: Some("Claude Code took longer than 10 minutes".to_string()),
        finished_at: Some(laravel::now()),
    })
    .await?;
    approve(&app, &fixture.run, &fixture.code, &fixture.engineer, &[])
        .await?
        .assert_redirect();

    let mut run = verified(&mut scratch, checked_by("exit 1", 1), LOGIN).await?.run;
    update!(run {
        agent: "claude-code-local"
    })
    .await?;
    assert!(
        app::actions::security::refusal(&run)
            .await?
            .is_some_and(|why| why.contains("rules name"))
    );
    Ok(())
}

// A change that is sent back is told what it was, and what its change turned out to touch.
#[laravel::test(app = common::app)]
async fn the_next_attempt_is_told_what_the_last_one_touched(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = verified(&mut scratch, org_rules(), LOGIN).await?.propose().await?;
    waiting_workflow(&app, &fixture.run, &fixture.candidate).await;
    app.post(format!("/runs/{}/send-back", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("notes", "Limit wrong tries.")])
        .await
        .assert_redirect();
    let next = AgentRun::first_where(AgentRun::previous_run_id.eq(fixture.run.id))
        .await?
        .expect("the next attempt");
    assert!(runs::agent_task(&next).await?.contains("Limit wrong tries. The forms"));
    open_run(&app, &next, &fixture.engineer)
        .await
        .assert_inertia()
        .equals("security.topics.0.key", "login")
        .equals("security.topics.0.found.0.how", "earlier");
    Ok(())
}

async fn check_up(app: &Application, place: &Place, user: &User, form: Value) -> TestResponse {
    let mut asked = json!({ "project_id": place.project.id });
    for (name, value) in form.as_object().unwrap() {
        asked[name] = value.clone();
    }
    app.post("/security/checkups").acting_as(user).json(asked).await
}

async fn latest_study() -> laravel::Result<Study> {
    Ok(Study::query().latest(Study::id).first().await?.unwrap())
}

async fn suggested(point: &str) -> laravel::Result<Suggestion> {
    Ok(Suggestion::query()
        .filter(Suggestion::point.eq(point))
        .latest(Suggestion::id)
        .first()
        .await?
        .unwrap())
}

// For a project there is already: a person's Claude Code goes through the lists, each open
// point can be fixed by a run or set aside with a reason, and the next check-up knows.
#[laravel::test(app = local_app)]
async fn a_check_up_finds_what_a_project_misses_and_each_point_can_be_fixed(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, own_computer()).await?;
    let both = ["login", "marketing"];
    let seen = claude(
        &mut scratch,
        &says(
            &both,
            &[
                ("login.tries", "Count them."),
                ("login.hash", "Hash them."),
                ("marketing.consent", "Ask first."),
            ],
        ),
    );
    let viewer = member(&place.organization, Role::Viewer).await?;
    check_up(&app, &place, &viewer, json!({})).await.assert_forbidden();
    check_up(&app, &place, &place.person, json!({ "topics": ["nothing"] }))
        .await
        .assert_invalid(&["topics"]);
    check_up(&app, &place, &place.person, json!({ "topics": both }))
        .await
        .assert_redirect_to("/security");
    let study = latest_study().await?;
    let page = app.get("/security").acting_as(&place.person).await;
    let command = page
        .assert_inertia()
        .component("Security/Index")
        .equals("topics.0.key", "login")
        .equals("organizations.0.waiting.projects", json!([place.project.id]))
        .equals("organizations.0.waiting.topics", json!(both))
        .prop("organizations.0.waiting.command")
        .and_then(Value::as_str)
        .unwrap()
        .to_string();
    assert!(command.ends_with(&format!("tollgate:study {}", study.id)), "{command}");
    // A study of the structure is something else, and may wait beside it.
    app.get("/structure")
        .acting_as(&place.person)
        .await
        .assert_inertia()
        .equals("organizations.0.waiting", Value::Null);

    app.command(&format!("tollgate:study {}", study.id))
        .await
        .assert_successful()
        .assert_error_output_contains("3 open points");
    let task = fs::read_to_string(seen.join("task")).unwrap();
    assert!(
        task.contains("\"login.tries\": ") && !task.contains("payments."),
        "{task}"
    );
    assert!(task.contains("An agent may not change tests/**."), "{task}");

    // The worst first. Everyone in the organization reads it, and nothing has started.
    let page = app.get("/security").acting_as(&viewer).await;
    page.assert_inertia()
        .equals("organizations.0.may_check", false)
        .equals("organizations.0.waiting", Value::Null)
        .equals("organizations.0.suggestions.0.point", "login.hash")
        .equals("organizations.0.suggestions.0.weight", "critical")
        .equals("organizations.0.suggestions.0.change", "Hash them.")
        .equals(
            "organizations.0.suggestions.0.places",
            json!([{ "path": "src/lib.rs", "line": 2 }]),
        )
        .equals("organizations.0.checkups.0.project_id", place.project.id)
        .equals("organizations.0.checkups.0.open", 3)
        .equals("checkup.project_id", place.project.id)
        .equals("checkup.topics.0.points.0.state", "open");
    assert_eq!(AgentRun::query().count().await?, 0);
    app.get("/structure")
        .acting_as(&place.person)
        .await
        .assert_inertia()
        .equals("organizations.0.suggestions", json!([]))
        .equals("organizations.0.study", Value::Null);

    // One point is fixed by a run, which is told the list the point is from.
    let hash = suggested("login.hash").await?;
    let page = app
        .get(format!(
            "/runs/create?project_id={}&suggestion={}",
            place.project.id, hash.id
        ))
        .acting_as(&place.person)
        .await;
    let task = page.assert_inertia().prop("suggested").cloned().unwrap();
    let task = task.as_str().unwrap();
    assert!(task.starts_with("Store passwords as a slow hash\n"), "{task}");
    assert!(task.contains("Hash them.") && !task.contains("arranged"), "{task}");
    app.post("/runs")
        .acting_as(&place.person)
        .form([
            ("project_id", place.project.id.to_string()),
            ("mode", "build".into()),
            ("agent", "claude-code-local".into()),
            ("ticket", "Do what it says".into()),
            ("suggestion", hash.id.to_string()),
        ])
        .await
        .assert_redirect();
    let run = AgentRun::query().first().await?.unwrap();
    assert!(runs::agent_task(&run).await?.contains("Login and sign-up:"));
    assert_eq!(suggested("login.hash").await?.state, SuggestionState::Started);

    // Another is set aside, and one on a list the next check-up doesn't go through stays.
    let tries = suggested("login.tries").await?;
    app.post(format!("/suggestions/{}/dismissal", tries.id))
        .acting_as(&place.person)
        .form([("reason", "the gateway in front counts them")])
        .await
        .assert_redirect_to("/security");
    claude(&mut scratch, &says(&["login"], &[]));
    check_up(&app, &place, &place.person, json!({ "topics": ["login"] }))
        .await
        .assert_redirect();
    let next = latest_study().await?;
    app.command(&format!("tollgate:study {}", next.id))
        .await
        .assert_successful();
    let told = fs::read_to_string(seen.join("task")).unwrap();
    assert!(
        told.contains("Limit wrong tries (turned down: the gateway in front counts them)"),
        "{told}"
    );
    assert!(
        told.contains("Store passwords as a slow hash (being worked on)"),
        "{told}"
    );
    assert_eq!(suggested("marketing.consent").await?.state, SuggestionState::Open);
    Ok(())
}

// Rules that keep the code from people's computers keep it from a check-up there too.
#[laravel::test(app = local_app)]
async fn a_check_up_needs_rules_that_let_it_read_the_code(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, org_rules()).await?;
    for asked in [json!({}), json!({ "place": "sandbox" })] {
        check_up(&app, &place, &place.person, asked)
            .await
            .assert_invalid(&["project_id"]);
    }
    assert_eq!(Study::query().count().await?, 0);

    let elsewhere = Organization::factory().create().await?;
    let stranger = member(&elsewhere, Role::ChiefEngineer).await?;
    // To them there is no such project.
    check_up(&app, &place, &stranger, json!({})).await.assert_not_found();
    Ok(())
}
