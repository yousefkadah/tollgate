//! Acceptance (V41, decision 0113): whoever approves a bug fix sees the bug on the code before it
//! and what became of it with the fix. Another Claude Code of theirs writes the steps, from the
//! task and the old code alone. What comes out counts for nothing in the approval.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use app::actions::helper::look::{self, Look};
use app::actions::runs::{self, NewRun, RunDirs};
use app::actions::{own_computer, proofs};
use app::config::tollgate::Tollgate;
use app::models::{
    AgentRun, ClaudeAccount, Organization, Proof, Role, RuleDocument, RunEvent, RunMode, RunStatus, User,
};
use laravel::model::{create, update};
use laravel::task;
use laravel::testing::prelude::*;
use laravel::testing::{TestCommandResult, TestResponse, TestRun};
use serde_json::{Value, json};

use common::place::{KEY, Place};
use common::terminal::{self, Held, Terminal, beside, until};
use common::{
    Scratch, active_rules, awaiting_approval_under, demo_repo, docker_ready, member, org_rules, project, unique_dir,
    waiting_workflow,
};

const FIX: &str = "printf 'pub fn add(a: i32, b: i32) -> i32 { a + b }\\n' > src/lib.rs";

/// Steps that look at what `add` does and say so.
const SHOWS: &str = r#"
if grep -q 'a + b }' src/lib.rs; then got=5 right=yes; else got=1 right=no; fi
echo 'DID: added 3 and 2'
echo "GOT: $got"
echo 'SHOULD: 5'
echo "RIGHT: $right"
[ $right = yes ] || exit 20
"#;

/// Steps that find everything right, whatever the code does.
const FINDS_NOTHING: &str = "echo 'DID: read the README'; echo 'RIGHT: yes'";

/// The steps run on this computer, so nothing here needs Docker but the test that says so.
fn local_app() -> Application {
    app_with("local")
}

fn docker_app() -> Application {
    app_with("docker")
}

fn app_with(sandbox: &str) -> Application {
    let own = unique_dir("proof");
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", sandbox)
        .with_env("TOLLGATE_CLAUDE", own.join("bin/claude").display().to_string())
        .with_env("TOLLGATE_OWN_COMPUTER_DIR", own.join("runs").display().to_string())
        .create()
}

/// The folder source is laid out in for a person's Claude Code.
fn own() -> PathBuf {
    let settings = laravel::config().section::<Tollgate>().clone();
    PathBuf::from(settings.own_computer_dir.unwrap())
}

/// What a writer answers whose steps are `script`.
fn steps(script: &str) -> String {
    format!(
        "<steps>\n{script}\n</steps>\n<shows>Adding two numbers takes away.</shows>\n<not-checked>Other sums.</not-checked>"
    )
}

fn cannot(why: &str) -> String {
    format!("<cannot>{why}</cannot>")
}

/// Puts a stand-in for Claude Code on this computer. Each time it is only asked to read, it notes
/// what it was asked and gives the next of `answers`. Asked to work, it fixes `add`.
fn claude(scratch: &mut Scratch, answers: &[String]) -> PathBuf {
    let seen = scratch.keep(own().parent().unwrap().to_path_buf());
    let _ = fs::remove_dir_all(&seen);
    fs::create_dir_all(seen.join("bin")).unwrap();
    for (number, answer) in (1..).zip(answers) {
        fs::write(seen.join(format!("answer-{number}")), answer).unwrap();
    }
    let script = format!(
        r#"#!/bin/sh
[ "$1" = --version ] && {{ echo '2.1.353 (Claude Code)'; exit 0; }}
if [ "$1" != --print ]; then {FIX}; exit; fi
seen='{}'
n=1
while [ -e "$seen/task-$n" ]; do n=$((n + 1)); done
cat > "$seen/task-$n"
printf '%s\n' "$@" > "$seen/arguments"
env > "$seen/environment"
cp src/lib.rs "$seen/read"
cat "$seen/answer-$n"
"#,
        seen.display()
    );
    let program = seen.join("bin/claude");
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    seen
}

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

fn rules() -> RuleDocument {
    RuleDocument {
        own_computer: Some(true),
        ..org_rules()
    }
}

/// What a run waits with for the approval of its person, whose own Claude Code wrote `source`.
/// Its checks are made up, so it needs no Docker.
async fn waiting_with(app: &Application, scratch: &mut Scratch, source: &str) -> laravel::Result<Waiting> {
    let organization = Organization::factory().create().await?;
    let person = member(&organization, Role::Engineer).await?;
    let version = active_rules(&organization, rules()).await?;
    let repo = demo_repo(scratch);
    let run = create!(AgentRun {
        project_id: project(&organization, &repo, &["true"]).await?.id,
        requested_by_id: person.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Queued,
        rule_version_ids: vec![version.id],
        agent: "claude-code-local",
        base_ref: "main",
    })
    .await?;
    common::verify_source(run.id, source).await?;
    let candidate = runs::propose_candidate(run.id).await?;
    let run = AgentRun::find_or_fail(run.id).await?;
    Ok(Waiting {
        workflow: waiting_workflow(app, &run, &candidate).await,
        code: runs::confirmation_code(&run).await?,
        organization,
        person,
        run,
    })
}

struct Waiting {
    organization: Organization,
    person: User,
    run: AgentRun,
    code: String,
    workflow: TestRun,
}

/// The same with a fix that is right.
async fn waiting(app: &Application, scratch: &mut Scratch) -> laravel::Result<Waiting> {
    waiting_with(app, scratch, "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").await
}

async fn approve(app: &Application, waiting: &Waiting) -> laravel::Result<AgentRun> {
    app.post(format!("/runs/{}/approval", waiting.run.id))
        .acting_as(&waiting.person)
        .form([("code", waiting.code.as_str())])
        .await
        .assert_redirect();
    common::to_its_end(&waiting.workflow).await;
    let run = AgentRun::find_or_fail(waiting.run.id).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);
    Ok(run)
}

async fn prove(app: &Application, run: &AgentRun) -> TestCommandResult {
    app.command(&format!("tollgate:proof {}", run.id)).await
}

async fn open_run(app: &Application, run: &AgentRun, user: &User) -> TestResponse {
    app.get(format!("/runs/{}", run.id)).acting_as(user).await
}

/// What the run's page says of its proof to `user`.
async fn on_the_page(app: &Application, run: &AgentRun, user: &User) -> Value {
    let page = open_run(app, run, user).await;
    let page = page.assert_ok().assert_inertia();
    page.prop("proof").cloned().expect("the page says it")
}

async fn journal(run: &AgentRun, kind: &str) -> laravel::Result<Vec<Value>> {
    let events = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq(kind))
        .order_by(RunEvent::seq.asc())
        .get()
        .await?;
    Ok(events
        .iter()
        .map(|event| serde_json::from_str(&event.payload).unwrap())
        .collect())
}

/// What is left of a proof on this computer and in the run's own folder.
fn left(run: &AgentRun) -> Vec<String> {
    let folders = [own(), RunDirs::of(run.id).root];
    let listed = folders.iter().filter_map(|folder| fs::read_dir(folder).ok());
    listed
        .flatten()
        .map(|item| item.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains("proof"))
        .collect()
}

#[laravel::test(app = local_app)]
async fn a_person_sees_the_bug_before_the_fix_and_gone_with_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = waiting(&app, &mut scratch).await?;
    let (run, person) = (&fixture.run, &fixture.person);
    let other = member(&fixture.organization, Role::ChiefEngineer).await?;
    claude(&mut scratch, &[steps(SHOWS)]);

    // Before anyone asks for one, only whoever can make it hears of it.
    let said = on_the_page(&app, run, person).await;
    let command = said["command"].as_str().unwrap();
    assert!(command.ends_with(&format!("tollgate:proof {}", run.id)), "{command}");
    assert_eq!((&said["stands"], &said["another"]), (&Value::Null, &Value::Null));
    assert_eq!(said["reads_like_a_bug"], true);
    assert_eq!(on_the_page(&app, run, &other).await, Value::Null);

    prove(&app, run)
        .await
        .assert_successful()
        .assert_error_output_contains("The bug is gone");

    let said = on_the_page(&app, run, person).await;
    assert_eq!(said["stands"]["verdict"], "gone");
    assert_eq!(said["stands"]["by"], "claude-code-local");
    assert_eq!(said["stands"]["shows"], "Adding two numbers takes away.");
    assert_eq!(said["stands"]["not_checked"], "Other sums.");
    assert_eq!(said["stands"]["before"]["came"], "bug");
    assert_eq!(
        said["stands"]["before"]["things"],
        json!([{ "did": "added 3 and 2", "got": "1", "should": "5", "right": false }])
    );
    assert_eq!(said["stands"]["after"]["came"], "right");
    assert_eq!(
        said["stands"]["after"]["things"],
        json!([{ "did": "added 3 and 2", "got": "5", "should": "5", "right": true }])
    );
    assert!(said["stands"]["script"].as_str().unwrap().contains("grep -q"));
    assert_eq!(said["making"], Value::Null);
    // Someone else reads the same, but the command is for whoever can use it.
    let theirs = on_the_page(&app, run, &other).await;
    assert_eq!(
        (&theirs["stands"]["verdict"], &theirs["command"]),
        (&json!("gone"), &Value::Null)
    );

    // Ask AI knows it, and whose words are whose.
    let told = look::at(Look::Run(run.id), &fixture.organization, person).await?;
    let told = told.expect("the rules let it read the run");
    assert!(
        told.contains("\"proof_that_the_bug_is_gone\": \"gone\"") && told.contains("DID: added 3 and 2"),
        "{told}"
    );

    // The approval needs what it needed before, for the same change.
    let now = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(runs::confirmation_code(&now).await?, fixture.code);
    let run = approve(&app, &fixture).await?;

    // The journal and the signed evidence name the same proof.
    let kept = journal(&run, "proof.tried").await?;
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (&kept[0]["verdict"], &kept[0]["before"]),
        (&json!("gone"), &json!("code:20"))
    );
    assert_eq!(kept[0]["after"], "code:0");
    assert_eq!(kept[0]["claude_code"], "2.1.353 (Claude Code)");
    let statement = run.evidence.as_ref().unwrap().0.statement().unwrap();
    let proof = &statement["predicate"]["proof"];
    assert_eq!(
        (&proof["proof"], &proof["verdict"]),
        (&kept[0]["proof"], &json!("gone"))
    );
    assert_eq!(proof["not_checked"], "Other sums.");
    assert_eq!(proof["another_said"], Value::Null);

    // It stays on the page. A run that was decided gets no other.
    assert_eq!(on_the_page(&app, &run, person).await["stands"]["verdict"], "gone");
    prove(&app, &run)
        .await
        .assert_failed()
        .assert_error_output_contains("has no change that waits");
    Ok(())
}

#[laravel::test(app = local_app)]
async fn whoever_writes_the_steps_never_hears_of_the_fix(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let mut run = waiting(&app, &mut scratch).await?.run;
    // A reviewer's notes may tell how it was fixed.
    update!(run {
        attempt: 2,
        notes: Some("Good that it calls the new helper.".to_string()),
    })
    .await?;
    let seen = claude(&mut scratch, &[steps(SHOWS)]);
    prove(&app, &run).await.assert_successful();

    let task = read(seen.join("task-1"));
    assert!(task.contains("Fix add"), "{task}");
    assert!(task.contains("\n  tests: "), "how the project is checked: {task}");
    for told in ["new helper", "attempt 2", "i32 { a + b }"] {
        assert!(!task.contains(told), "{told}: {task}");
    }
    assert!(read(seen.join("read")).contains("a - b"), "it reads the old code");

    let arguments = read(seen.join("arguments"));
    for flag in [
        "--restricted",
        "--safe-mode",
        "--strict-mcp-config",
        "--tools=Read,Grep,Glob",
    ] {
        assert!(arguments.lines().any(|line| line == flag), "{flag}: {arguments}");
    }
    let environment = read(seen.join("environment"));
    for secret in ["APP_KEY=", "DATABASE_URL=", "TOLLGATE_"] {
        assert!(!environment.lines().any(|line| line.starts_with(secret)), "{secret}");
    }
    assert_eq!(left(&run), [""; 0], "nothing of it stays");
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_fix_that_left_the_bug_in_is_seen_and_may_still_be_approved(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let wrong = "pub fn add(a: i32, b: i32) -> i32 { a - b } // a + b\n";
    let fixture = waiting_with(&app, &mut scratch, wrong).await?;
    claude(&mut scratch, &[steps(SHOWS)]);
    prove(&app, &fixture.run)
        .await
        .assert_successful()
        .assert_error_output_contains("The bug is still there");
    let said = on_the_page(&app, &fixture.run, &fixture.person).await;
    assert_eq!(said["stands"]["verdict"], "still_there");
    assert_eq!(
        (&said["stands"]["before"]["came"], &said["stands"]["after"]["came"]),
        (&json!("bug"), &json!("bug"))
    );
    // The steps may be wrong, and a person decides.
    approve(&app, &fixture).await?;
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_bug_that_doesnt_show_gets_one_more_try(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = waiting(&app, &mut scratch).await?;
    let (run, person) = (&fixture.run, &fixture.person);

    // The writer hears what came out on the old code, and only that.
    let seen = claude(&mut scratch, &[steps(FINDS_NOTHING), steps(SHOWS)]);
    prove(&app, run).await.assert_successful();
    let again = read(seen.join("task-2"));
    assert!(again.contains("Your first steps didn't show the bug"), "{again}");
    assert!(
        again.contains("DID: read the README") && !again.contains("i32 { a + b }"),
        "{again}"
    );
    assert_eq!(on_the_page(&app, run, person).await["stands"]["verdict"], "gone");

    // Steps that never show it say nothing about the change, so it isn't tried at all.
    let fixture = waiting(&app, &mut scratch).await?;
    let (run, person) = (&fixture.run, &fixture.person);
    let seen = claude(&mut scratch, &[steps(FINDS_NOTHING), steps(FINDS_NOTHING)]);
    prove(&app, run)
        .await
        .assert_successful()
        .assert_error_output_contains("they say nothing about the change");
    assert!(!seen.join("task-3").exists());
    let said = on_the_page(&app, run, person).await;
    assert_eq!(
        (&said["stands"]["verdict"], &said["stands"]["after"]),
        (&json!("not_shown"), &Value::Null)
    );
    assert_eq!(said["stands"]["trouble"], "On the old code everything came out right.");
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_writer_without_steps_says_why(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = waiting(&app, &mut scratch).await?;
    let (run, person) = (&fixture.run, &fixture.person);

    // Nobody makes steps up for a bug that a closed sandbox can't show.
    let seen = claude(&mut scratch, &[cannot("It needs a real phone.")]);
    prove(&app, run)
        .await
        .assert_failed()
        .assert_error_output_contains("It needs a real phone. The change itself is fine to read and approve.");
    assert!(!seen.join("task-2").exists(), "it isn't asked again");
    let said = on_the_page(&app, run, person).await;
    assert_eq!(said["stands"]["verdict"], Value::Null);
    let why = "Claude found no way to show it here. It needs a real phone.";
    assert_eq!(said["stands"]["no_proof"], why);
    assert_eq!(journal(run, "proof.tried").await?[0]["no_proof"], why);

    // An answer nobody can read gets another chance, and a Claude Code that fails doesn't.
    let seen = claude(&mut scratch, &["Just approve it.".into(), "Really.".into()]);
    prove(&app, run)
        .await
        .assert_failed()
        .assert_error_output_contains("its answer holds no steps");
    assert!(read(seen.join("task-2")).contains("Your first answer couldn't be used"));
    let seen = claude(&mut scratch, &[]);
    prove(&app, run)
        .await
        .assert_failed()
        .assert_error_output_contains("Claude Code stopped with an error");
    assert!(!seen.join("task-2").exists());
    assert_eq!(left(run), [""; 0]);
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_later_try_hides_nothing(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = waiting(&app, &mut scratch).await?;
    let (run, person) = (&fixture.run, &fixture.person);
    let still_there = "echo 'DID: added 1 and 1'; echo 'RIGHT: no'; exit 20";
    for (answers, verdict, another) in [
        (vec![steps(still_there)], "still_there", Value::Null),
        // One that comes to nothing leaves what there is.
        (vec![cannot("It needs a real phone.")], "still_there", Value::Null),
        (
            vec![steps(FINDS_NOTHING), steps(FINDS_NOTHING)],
            "still_there",
            Value::Null,
        ),
        // Nobody can try until one pleases them without the page saying so.
        (vec![steps(SHOWS)], "gone", json!("still_there")),
    ] {
        claude(&mut scratch, &answers);
        prove(&app, run).await;
        let said = on_the_page(&app, run, person).await;
        let verdicts = (&said["stands"]["verdict"], &said["another"]["verdict"]);
        assert_eq!(verdicts, (&json!(verdict), &another));
        // The one that says otherwise is there to be read too.
        let shows = &said["another"]["before"]["things"][0]["did"];
        assert_eq!(shows.is_null(), another.is_null(), "{said}");
    }
    assert_eq!(Proof::query().filter(Proof::agent_run_id.eq(run.id)).count().await?, 4);
    assert_eq!(journal(run, "proof.tried").await?.len(), 4);
    let told = look::at(Look::Run(run.id), &fixture.organization, person).await?;
    let told = told.expect("the rules let it read the run");
    for fact in [
        "\"proof_that_the_bug_is_gone\": \"gone\"",
        "\"another_proof_of_the_same_change\": \"still_there\"",
    ] {
        assert!(told.contains(fact), "{fact}: {told}");
    }

    // A proof is of the change it was made with, and of no other.
    let mut run = AgentRun::find_or_fail(run.id).await?;
    update!(run {
        patch_hash: Some("0".repeat(64))
    })
    .await?;
    let proof = proofs::shown(&run, person).await?.expect("the command is there");
    assert_eq!(
        (&proof["stands"]["verdict"], &proof["another"]),
        (&Value::Null, &Value::Null)
    );
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_run_that_is_decided_ends_its_proof(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = waiting(&app, &mut scratch).await?;
    let (run, person) = (&fixture.run, &fixture.person);
    let held = Held::new(&mut scratch);
    claude(&mut scratch, &[steps(&held.script(SHOWS))]);

    let decided = async {
        until("the steps never began", async || held.began()).await;
        // Whoever looks at the page sees how far it is, and nobody begins another.
        until("the page never said how far it is", async || {
            let making = on_the_page(&app, run, person).await["making"].clone();
            (&making["doing"], &making["again"]) == (&json!("old_code"), &json!(false))
        })
        .await;
        let again = proofs::refusal(run).await.unwrap().unwrap();
        assert!(again.contains("being made already"), "{again}");
        app.post(format!("/runs/{}/decline", run.id))
            .acting_as(person)
            .form([("reason", "Not now")])
            .await
            .assert_redirect();
    };
    let (ended, ()) = task::join!(prove(&app, run), decided);
    ended.assert_error_output_contains("The run is over, so its proof was ended.");

    assert_eq!(AgentRun::find_or_fail(run.id).await?.status, RunStatus::Declined);
    assert_eq!(Proof::query().count().await?, 0);
    assert_eq!(journal(run, "proof.tried").await?, [Value::Null; 0]);
    assert_eq!(left(run), [""; 0]);
    assert!(!RunDirs::of(run.id).root.exists(), "the run's files are gone");
    assert_eq!(on_the_page(&app, run, person).await, Value::Null);
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_proof_is_for_a_change_of_ones_own_claude_code(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let refused = async |run: &AgentRun| proofs::refusal(run).await.unwrap().unwrap_or_default();
    // An agent in the sandbox has no plan to pay with.
    let fixture = awaiting_approval_under(&mut scratch, rules()).await?;
    assert!(refused(&fixture.run).await.contains("Claude Code on your computer"));
    assert_eq!(on_the_page(&app, &fixture.run, &fixture.engineer).await, Value::Null);

    // The person's own stop holds for this as well.
    let fixture = waiting(&app, &mut scratch).await?;
    assert_eq!(proofs::refusal(&fixture.run).await?, None);
    create!(ClaudeAccount {
        user_id: fixture.person.id,
        week_limit_percent: Some(10),
        week_used_percent: Some(50),
        week_resets_at: Some(laravel::now().timestamp() + Duration::from_secs(3600)),
    })
    .await?;
    let stopped = own_computer::stopped(fixture.person.id).await?.expect("a stop");
    assert_eq!(refused(&fixture.run).await, stopped);

    // A part of a team's task is no whole change.
    let whole = waiting(&app, &mut scratch).await?.run;
    let mut part = waiting(&app, &mut scratch).await?.run;
    update!(part {
        team_run_id: Some(whole.id)
    })
    .await?;
    assert!(refused(&part).await.contains(&format!("a part of run {}", whole.id)));
    Ok(())
}

/// With real Docker, from the person's own Claude Code to the signed evidence: the terminal asks,
/// and with nobody there to answer it goes on as if they pressed Enter.
#[laravel::test(app = docker_app)]
async fn the_terminal_offers_it_and_the_steps_run_in_the_sandbox(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    active_rules(&organization, rules()).await?;
    let repo = demo_repo(&mut scratch);
    let person = member(&organization, Role::Engineer).await?;
    let on = project(&organization, &repo, &["true"]).await?;
    // Outside of its copy it can write nothing, and it reaches nobody.
    let closed = "touch /etc/changed 2>/dev/null && exit 3; wget -q -T 2 http://1.1.1.1 2>/dev/null && exit 4";
    claude(&mut scratch, &[steps(&format!("{closed}\n{SHOWS}"))]);

    let run = runs::submit(&on, &person, by_hand("Fix add")).await?;
    app.command(&format!("tollgate:claude {}", run.id))
        .await
        .assert_successful()
        .assert_error_output_contains("The bug is gone");
    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    let said = on_the_page(&app, &run, &person).await;
    assert_eq!(
        (&said["stands"]["verdict"], &said["stands"]["isolated"]),
        (&json!("gone"), &json!(true))
    );

    let code = runs::confirmation_code(&run).await?;
    app.post(format!("/runs/{}/approval", run.id))
        .acting_as(&person)
        .form([("code", code.as_str())])
        .await
        .assert_redirect();
    let run = common::after_delivery(&run).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);
    let statement = run.evidence.as_ref().unwrap().0.statement().unwrap();
    assert_eq!(statement["predicate"]["proof"]["verdict"], "gone");

    // Nobody is asked about a task that is no bug.
    claude(&mut scratch, &[]);
    let run = runs::submit(&on, &person, by_hand("Add a sum to the page")).await?;
    app.command(&format!("tollgate:claude {}", run.id))
        .await
        .assert_successful();
    assert_eq!(Proof::query().filter(Proof::agent_run_id.eq(run.id)).count().await?, 0);
    Ok(())
}

fn by_hand(ticket: &str) -> NewRun {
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

/// The checks take a while. In that time another program makes the proof, which outlives the
/// terminal like the checks do.
#[laravel::test]
async fn it_is_made_while_the_checks_run_with_or_without_the_terminal() -> laravel::Result<()> {
    let place = Place::new(KEY);
    let app = beside(&place);
    app.scope(async || {
        laravel::db::migrate().await?;
        let mut scratch = Scratch::new();
        // Nobody leaves, the terminal is closed, or whoever sits there presses Ctrl+C.
        for signal in [None, Some("HUP"), Some("INT")] {
            let (checks, bug) = (Held::new(&mut scratch), Held::new(&mut scratch));
            let organization = Organization::factory().create().await?;
            let rules = RuleDocument {
                checks: vec![checks.check("tests", "false")],
                ..rules()
            };
            active_rules(&organization, rules).await?;
            let repo = demo_repo(&mut scratch);
            let person = member(&organization, Role::Engineer).await?;
            let on = project(&organization, &repo, &["true"]).await?;
            let run = runs::submit(&on, &person, by_hand("Fix add")).await?;
            let answer = place.work.join("answer");
            fs::write(&answer, steps(&bug.script(SHOWS)))?;
            let work = format!(
                "if [ \"$1\" = --print ]; then cat '{}'; else {FIX}; fi",
                answer.display()
            );
            terminal::claude(&place, &work);

            let mut terminal = Terminal::types(&place, &["tollgate:claude", &run.id.to_string()]);
            until("the proof never began beside the checks", async || {
                checks.began() && bug.began() && terminal.said().contains("without this terminal too")
            })
            .await;
            if let Some(signal) = signal {
                terminal.send(signal);
                terminal.ends();
            }
            bug.let_go();
            until("the proof was never kept", async || {
                proofs::newest(&run).await.unwrap() > 0
            })
            .await;
            let now = AgentRun::find_or_fail(run.id).await?;
            assert!(now.report.is_none(), "the checks were held up");
            let said = on_the_page(&app, &now, &person).await;
            assert_eq!(said["stands"]["verdict"], "gone", "{signal:?}: {said}");

            checks.let_go();
            terminal.ends();
            let told = terminal.said();
            assert_eq!(told.contains("The bug is gone"), signal.is_none(), "{signal:?}: {told}");
            until("the checks never ended", async || {
                let run = AgentRun::find_or_fail(run.id).await.unwrap();
                run.status == RunStatus::Failed
            })
            .await;
        }
        Ok::<_, laravel::Error>(())
    })
    .await?;
    drop(app);
    place.gone();
    Ok(())
}

/// Checks that are done first end the wait for them, and one that fails ends the proof.
#[laravel::test]
async fn a_check_that_fails_ends_the_proof_too() -> laravel::Result<()> {
    let place = Place::new(KEY);
    let app = beside(&place);
    app.scope(async || {
        laravel::db::migrate().await?;
        let mut scratch = Scratch::new();
        let (checks, bug) = (Held::new(&mut scratch), Held::new(&mut scratch));
        let organization = Organization::factory().create().await?;
        let rules = RuleDocument {
            checks: vec![checks.check("tests", "false")],
            ..rules()
        };
        active_rules(&organization, rules).await?;
        let repo = demo_repo(&mut scratch);
        let person = member(&organization, Role::Engineer).await?;
        let on = project(&organization, &repo, &["true"]).await?;
        let run = runs::submit(&on, &person, by_hand("Fix add")).await?;
        let answer = place.work.join("answer");
        fs::write(&answer, steps(&bug.script(SHOWS)))?;
        let work = format!(
            "if [ \"$1\" = --print ]; then cat '{}'; else {FIX}; fi",
            answer.display()
        );
        terminal::claude(&place, &work);

        let mut terminal = Terminal::types(&place, &["tollgate:claude", &run.id.to_string()]);
        until("the proof never began", async || checks.began() && bug.began()).await;
        checks.let_go();
        terminal.ends();
        let told = terminal.said();
        assert!(told.contains("Required checks failed: tests."), "{told}");
        assert!(told.contains("The run is over, so its proof was ended."), "{told}");
        assert_eq!(proofs::newest(&run).await?, 0);
        Ok::<_, laravel::Error>(())
    })
    .await?;
    drop(app);
    place.gone();
    Ok(())
}
