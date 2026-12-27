//! Acceptance: whoever waits for the checks of a change sees which one runs and about how long
//! is left, may close the terminal the change was handed over in, and finds out when the checks
//! stopped because the computer slept. A Mac doesn't fall asleep by itself meanwhile.

mod common;

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use app::actions::checking::{self, Kept, KeptCheck, State};
use app::actions::helper::look::{self, Look};
use app::actions::runs::{self, NewRun};
use app::models::{
    AgentRun, CheckSpec, JobKind, JobStatus, Organization, Project, Role, RuleDocument, RunMode, RunStatus, User,
    WorkerJob, WorkerLocation,
};
use app::support::artifacts::{StoredCheck, StoredReport};
use app::support::awake;
use app::workers::coordinator;
use laravel::model::{create, update};
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use tollgate_core::rules::DataClass;

use common::place::{KEY, Place};
use common::{IMAGE, Scratch, active_rules, demo_repo, launched, member, org_rules, unique_dir};

const FIX: &str = "printf 'pub fn add(a: i32, b: i32) -> i32 { a + b }\\n' > src/lib.rs";

/// Checks run on the host, so they need no Docker and can be held up by a file.
fn local_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

/// Something that waits until it is let go, for twenty seconds at most.
struct Held(PathBuf);

impl Held {
    fn new(scratch: &mut Scratch) -> Held {
        let folder = scratch.keep(unique_dir("held"));
        fs::create_dir_all(&folder).unwrap();
        Held(folder)
    }

    fn command(&self, then: &str) -> Vec<String> {
        let (began, go) = (self.0.join("began"), self.0.join("go"));
        let script = format!(
            "touch '{}'; n=0; while [ ! -e '{}' ] && [ $n -lt 400 ]; do sleep 0.05; n=$((n+1)); done; {then}",
            began.display(),
            go.display()
        );
        vec!["sh".into(), "-c".into(), script]
    }

    fn began(&self) -> bool {
        self.0.join("began").exists()
    }

    fn let_go(&self) {
        fs::write(self.0.join("go"), "").unwrap();
    }
}

fn check(name: &str, command: Vec<String>) -> CheckSpec {
    CheckSpec {
        name: name.into(),
        command,
    }
}

fn passes() -> Vec<String> {
    vec!["true".into()]
}

/// Checks run in the order of their names: this one, the one that is held up, the last one.
fn three(first: Vec<String>, held: &Held, then: &str) -> RuleDocument {
    RuleDocument {
        checks: vec![
            check("build", first),
            check("lint", held.command(then)),
            check(
                "tests",
                vec!["sh".into(), "-c".into(), "grep -q 'a + b' src/lib.rs".into()],
            ),
        ],
        ..org_rules()
    }
}

struct Here {
    organization: Organization,
    engineer: User,
    project: Project,
}

async fn here(scratch: &mut Scratch, rules: RuleDocument) -> laravel::Result<Here> {
    let organization = Organization::factory().create().await?;
    active_rules(&organization, rules).await?;
    let repo = demo_repo(scratch);
    Ok(Here {
        engineer: member(&organization, Role::Engineer).await?,
        project: common::project(&organization, &repo, &["sh", "-c", FIX]).await?,
        organization,
    })
}

/// A run of `rules` that ended earlier, whose checks took so many seconds. One that took
/// nothing failed.
async fn earlier(here: &Here, rules: &RuleDocument, seconds: [u64; 3]) -> laravel::Result<()> {
    let checks = rules.checks.iter().zip(seconds);
    let nothing = "0".repeat(64);
    let report = StoredReport {
        seal: nothing.clone(),
        patch: nothing.clone(),
        tree: nothing.clone(),
        image: IMAGE.into(),
        sandbox: "docker".into(),
        isolated: true,
        checks: checks
            .map(|(check, seconds)| StoredCheck {
                name: check.name.clone(),
                command: check.command.clone(),
                exit: if seconds > 0 { "code:0" } else { "code:1" }.into(),
                duration_ms: seconds * 1000,
                stdout: nothing.clone(),
                stderr: nothing.clone(),
                truncated: false,
                passed: seconds > 0,
                printed: String::new(),
            })
            .collect(),
        services: Vec::new(),
    };
    create!(AgentRun {
        project_id: here.project.id,
        requested_by_id: here.engineer.id,
        ticket: "Earlier",
        mode: RunMode::Build,
        status: RunStatus::Delivered,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        report,
    })
    .await
    .map(drop)
}

async fn start(app: &Application, here: &Here) -> laravel::Result<AgentRun> {
    app.post("/runs")
        .acting_as(&here.engineer)
        .json(json!({ "project_id": here.project.id, "mode": "build", "agent": "command", "ticket": "Fix add" }))
        .await
        .assert_redirect();
    Ok(AgentRun::query().latest(AgentRun::id).first().await?.unwrap())
}

/// What the page of `run` says about its checks.
async fn on_the_page(app: &Application, here: &Here, run: &AgentRun) -> Value {
    let page = app.get(format!("/runs/{}", run.id)).acting_as(&here.engineer).await;
    let page = page.assert_ok().assert_inertia();
    page.prop("checking").cloned().expect("the page says it")
}

/// The same, once `is` holds for it.
async fn once(app: &Application, here: &Here, run: &AgentRun, is: impl Fn(&Value) -> bool) -> Value {
    let began = Instant::now();
    loop {
        let said = on_the_page(app, here, run).await;
        if is(&said) {
            return said;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "the page still says {said}");
        task::sleep(Duration::from_millis(50)).await;
    }
}

fn states(said: &Value) -> Vec<&str> {
    let checks = said["checks"].as_array().expect("the checks");
    checks.iter().map(|check| check["state"].as_str().unwrap()).collect()
}

#[laravel::test(app = local_app)]
async fn the_page_says_which_check_runs_and_how_long_is_left(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let held = Held::new(&mut scratch);
    let rules = three(passes(), &held, "true");
    let here = here(&mut scratch, rules.clone()).await?;
    // The middle one of what each took when it passed. One that failed may have stopped early.
    earlier(&here, &rules, [60, 100, 240]).await?;
    earlier(&here, &rules, [60, 120, 200]).await?;
    earlier(&here, &rules, [60, 900, 0]).await?;
    earlier(&here, &rules, [60, 0, 900]).await?;
    earlier(&here, &rules, [60, 0, 0]).await?;

    let run = start(&app, &here).await?;
    let said = once(&app, &here, &run, |said| said["checks"][1]["state"] == "running").await;
    assert_eq!(states(&said), ["passed", "running", "waiting"]);
    assert_eq!(said["done"], 1);
    assert_eq!(said["checks"][1]["name"], "lint");
    assert_eq!(said["checks"][1]["usually_seconds"], 120);
    assert_eq!(said["checks"][2]["usually_seconds"], 240);
    let left = said["left_seconds"].as_u64().expect("every check passed here before");
    assert!((330..=360).contains(&left), "{left} seconds are left of 120 and 240");
    assert_eq!(said["silent_seconds"], Value::Null);
    assert_eq!(said["asleep_seconds"], 0);
    // Nothing keeps this computer awake here, so nobody is told about its lid.
    let page = app.get(format!("/runs/{}", run.id)).acting_as(&here.engineer).await;
    page.assert_inertia()
        .equals("lidOpen", false)
        .equals("battery", Value::Null);

    // The dashboard says it on the run, and so does Tollgate to the person's own Claude Code.
    let page = app.get("/dashboard").acting_as(&here.engineer).await;
    let page = page.assert_ok().assert_inertia();
    let placed = page.prop("map.runs.0.checks").expect("on the dashboard");
    assert_eq!((&placed["done"], &placed["of"]), (&json!(1), &json!(3)));
    assert_eq!(placed["now"], "lint");
    assert!(placed["left_seconds"].as_u64().is_some_and(|left| left <= 360));
    let read = look::at(Look::Run(run.id), &here.organization, &here.engineer).await?;
    let read = read.expect_err("the rules keep the code from it");
    assert!(read.contains("don't let Claude Code"), "{read}");

    // What the checks said is in the report. How far they were is nobody's business any more.
    held.let_go();
    let run = launched().await?;
    assert_eq!(run.report.as_ref().unwrap().checks.len(), 3);
    assert_eq!(on_the_page(&app, &here, &run).await, Value::Null);
    Ok(())
}

#[laravel::test(app = local_app)]
async fn a_check_that_failed_shows_before_the_others_are_done(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let held = Held::new(&mut scratch);
    let rules = RuleDocument {
        own_computer: Some(true),
        ..three(vec!["false".into()], &held, "true")
    };
    let here = here(&mut scratch, rules).await?;
    let run = start(&app, &here).await?;

    let said = once(&app, &here, &run, |said| said["checks"][1]["state"] == "running").await;
    assert_eq!(states(&said), ["failed", "running", "waiting"]);
    // No check passed here before, so there is no honest guess.
    assert_eq!(said["left_seconds"], Value::Null);
    assert_eq!(said["checks"][1]["usually_seconds"], Value::Null);

    // Their own Claude Code can tell them.
    let read = look::at(Look::Run(run.id), &here.organization, &here.engineer)
        .await?
        .unwrap();
    assert!(read.contains("\"checks_running\"") && read.contains("lint"), "{read}");
    held.let_go();
    launched().await?;
    Ok(())
}

fn kept(states: [State; 2], took: [Option<u64>; 2]) -> Kept {
    let checks = ["lint", "tests"].into_iter().zip(states).zip(took);
    Kept {
        heard_at: laravel::now().timestamp(),
        asleep_ms: 0,
        checks: checks
            .map(|((name, state), took)| KeptCheck {
                name: name.into(),
                state,
                took_ms: took.map(|seconds| seconds * 1000),
                usually_ms: Some(60_000),
            })
            .collect(),
    }
}

/// A run whose checks are under way, as far as Tollgate knows.
async fn checked(here: &Here) -> laravel::Result<AgentRun> {
    let version = active_rules(&here.organization, org_rules()).await?;
    create!(AgentRun {
        project_id: here.project.id,
        requested_by_id: here.engineer.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Running,
        rule_version_ids: vec![version.id],
        agent: "command",
        base_ref: "main",
    })
    .await
}

#[laravel::test(app = local_app)]
async fn checks_nobody_hears_from_dont_look_as_if_they_ran(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = here(&mut scratch, org_rules()).await?;
    let run = checked(&here).await?;

    checking::keep(run.id, &kept([State::Running, State::Waiting], [Some(20), None])).await?;
    let said = on_the_page(&app, &here, &run).await;
    assert_eq!(said["left_seconds"], 40 + 60);
    assert_eq!(said["silent_seconds"], Value::Null);
    // It counts on for as long as word may take to come.
    app.travel(8.seconds());
    let said = on_the_page(&app, &here, &run).await;
    assert_eq!(said["checks"][0]["seconds"], 28);
    assert_eq!(said["left_seconds"], 32 + 60);

    // After that it stands still, and says since when.
    app.travel(5.minutes());
    let said = on_the_page(&app, &here, &run).await;
    let silent = said["silent_seconds"].as_u64().expect("nothing was heard");
    assert!((300..320).contains(&silent), "{silent}");
    assert!(said["checks"][0]["seconds"].as_u64().unwrap() < 60);

    // One that takes much longer than usual is said to, and has nothing left that anyone knows.
    let mut late = kept([State::Passed, State::Running], [Some(50), Some(200)]);
    late.asleep_ms = 3 * 3600 * 1000;
    checking::keep(run.id, &late).await?;
    let said = on_the_page(&app, &here, &run).await;
    assert_eq!(said["checks"][1]["late"], true);
    assert_eq!(said["left_seconds"], Value::Null);
    assert_eq!(said["asleep_seconds"], 3 * 3600);

    // A run that is over says nothing, whatever was left behind.
    let mut run = run;
    update!(run {
        status: RunStatus::Stopped
    })
    .await?;
    assert_eq!(on_the_page(&app, &here, &run).await, Value::Null);
    Ok(())
}

#[test]
fn only_a_computer_that_slept_counts_as_asleep() {
    let minutes = |n: u64| Duration::from_secs(n * 60);
    assert_eq!(checking::asleep(minutes(180), minutes(10)), minutes(170));
    // A clock that was set, or a busy computer, is no sleep.
    assert_eq!(
        checking::asleep(minutes(10) + Duration::from_secs(20), minutes(10)),
        Duration::ZERO
    );
    assert_eq!(checking::asleep(minutes(9), minutes(10)), Duration::ZERO);
}

#[laravel::test(app = local_app)]
async fn checks_on_a_worker_go_by_the_clock(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let rules = org_rules();
    let here = here(&mut scratch, rules.clone()).await?;
    earlier(&here, &rules, [300, 0, 0]).await?;
    let run = checked(&here).await?;
    let (worker, _) = coordinator::register(
        &here.organization,
        "build-1",
        WorkerLocation::Private,
        DataClass::Internal,
    )
    .await?;
    let mut job = create!(WorkerJob {
        agent_run_id: run.id,
        organization_id: here.organization.id,
        kind: JobKind::Checks,
        status: JobStatus::Queued,
    })
    .await?;

    let said = on_the_page(&app, &here, &run).await;
    assert_eq!(said["worker"], json!({ "name": null, "seconds": null }));
    assert_eq!(said["left_seconds"], Value::Null, "nobody took them yet");

    update!(job {
        status: JobStatus::Claimed,
        worker_id: Some(worker.id),
        claimed_at: Some(laravel::now().timestamp()),
    })
    .await?;
    app.travel(60.seconds());
    let said = on_the_page(&app, &here, &run).await;
    assert_eq!(said["worker"]["name"], "build-1");
    assert_eq!(said["left_seconds"], 240);
    assert_eq!(states(&said), ["waiting"], "a worker doesn't say which one runs");
    Ok(())
}

/// The check itself looks for the program that keeps the Mac awake for as long as this one runs.
#[cfg(target_os = "macos")]
#[laravel::test]
async fn a_mac_stays_awake_for_as_long_as_the_checks_take() -> laravel::Result<()> {
    let awake = format!(
        "ps -axo args= | grep -q '^/usr/bin/caffeinate -i -w {}$'",
        std::process::id()
    );
    for (setting, held) in [("true", true), ("false", false)] {
        let app = app::testing::configure()
            .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
            .with_env("TOLLGATE_SANDBOX", "local")
            .with_env("TOLLGATE_STAY_AWAKE", setting)
            .create();
        app.scope(async || {
            let mut scratch = Scratch::new();
            let rules = RuleDocument {
                checks: vec![check("awake", vec!["sh".into(), "-c".into(), awake.clone()])],
                ..org_rules()
            };
            let here = here(&mut scratch, rules).await?;
            start(&app, &here).await?;
            let run = launched().await?;
            assert_eq!(run.report.as_ref().unwrap().checks[0].passed, held, "{setting}");
            Ok::<_, laravel::Error>(())
        })
        .await?;
        // Nothing holds it once they are done.
        let still = Command::new("sh").args(["-c", &awake]).status()?;
        assert!(!still.success());
    }
    Ok(())
}

/// A computer that slept for long finds that another program went on with its run.
#[laravel::test(app = local_app)]
async fn checks_nobody_waits_for_any_more_end(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let held = Held::new(&mut scratch);
    let here = here(&mut scratch, three(passes(), &held, "touch ran-on")).await?;
    let run = checked(&here).await?;
    runs::seal(run.id).await?;
    let work = runs::prepare_work_tree(&AgentRun::find_or_fail(run.id).await?).await?;
    fs::write(work.join("src/lib.rs"), "pub fn add(a: i32, b: i32) -> i32 { a + b }\n")?;
    assert!(runs::inspect(run.id).await?);
    let mut run = AgentRun::find_or_fail(run.id).await?;
    let rules = active_rules(&here.organization, three(passes(), &held, "true")).await?;
    update!(run {
        rule_version_ids: laravel::db::Json(vec![rules.id])
    })
    .await?;

    let until_it_runs = async {
        while !held.began() {
            task::sleep(Duration::from_millis(10)).await;
        }
    };
    task::select! {
        _ = runs::verify(run.id) => panic!("they were held up"),
        () = until_it_runs => {}
    }
    let waits = held.0.join("go").display().to_string();
    let began = Instant::now();
    loop {
        let listed = Command::new("ps").args(["-axo", "args="]).output()?;
        if !String::from_utf8_lossy(&listed.stdout).contains(&waits) {
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(5), "the check goes on for nobody");
        task::sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

/// Tollgate's own program in a terminal: a group of processes that a closed terminal hangs up on.
struct Terminal {
    program: Child,
    says: PathBuf,
}

impl Terminal {
    fn send(&self, signal: &str) {
        let group = format!("-{}", self.program.id());
        common::place::did(Command::new("kill").args(["-s", signal, "--", &group]));
    }

    fn ends(&mut self) {
        let began = Instant::now();
        while self.program.try_wait().unwrap().is_none() {
            assert!(began.elapsed() < Duration::from_secs(20), "the terminal is still busy");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn said(&self) -> String {
        fs::read_to_string(&self.says).unwrap()
    }
}

/// A run whose agent is the person's own Claude Code.
fn by_hand() -> NewRun {
    NewRun {
        ticket: "Fix add".into(),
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

/// Everything the program and this test agree on: one database, and the folders runs use.
fn shared(place: &Place) -> Vec<(&'static str, String)> {
    let folder = |name: &str| place.work.join(name).display().to_string();
    vec![
        ("DATABASE_URL", place.url.clone()),
        ("APP_KEY", KEY.into()),
        ("WORKFLOW_STORE", "database".into()),
        ("CACHE_STORE", "database".into()),
        ("QUEUE_CONNECTION", "sync".into()),
        ("TOLLGATE_SANDBOX", "local".into()),
        ("TOLLGATE_STAY_AWAKE", "false".into()),
        ("TOLLGATE_WORK_DIR", folder("work")),
        ("TOLLGATE_CLAUDE", folder("claude")),
        ("TOLLGATE_OWN_COMPUTER_DIR", folder("runs")),
    ]
}

/// This test's own Tollgate on the same.
fn beside(place: &Place) -> Application {
    let start = app::testing::on_its_own_database();
    let settings = shared(place).into_iter();
    settings
        .fold(start, |app, (name, value)| app.with_env(name, value))
        .create()
}

fn hand_over_in_a_terminal(place: &Place, run: u64) -> Terminal {
    let claude = place.work.join("claude");
    fs::write(
        &claude,
        format!("#!/bin/sh\n[ \"$1\" = --version ] && {{ echo '2.1.353 (Claude Code)'; exit 0; }}\n{FIX}\n"),
    )
    .unwrap();
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
    let says = place.work.join(format!("said-{run}"));
    let out = fs::File::create(&says).unwrap();
    let program = Command::new(env!("CARGO_BIN_EXE_tollgate"))
        .args(["tollgate:claude", &run.to_string()])
        .current_dir(&place.work)
        .env_clear()
        .envs(
            ["PATH", "HOME", "TMPDIR"]
                .into_iter()
                .filter_map(|name| Some((name, std::env::var(name).ok()?))),
        )
        .envs([("APP_ENV", "local"), ("LOG_CHANNEL", "stderr")])
        .envs(shared(place))
        .stdin(Stdio::null())
        .stdout(out.try_clone().unwrap())
        .stderr(out)
        .process_group(0)
        .spawn()
        .unwrap();
    Terminal { program, says }
}

/// With the `sync` queue nothing else goes on with a run, so closing the terminal used to end
/// its checks, and they began again minutes later.
#[laravel::test]
async fn the_checks_go_on_without_the_terminal() -> laravel::Result<()> {
    let place = Place::new(KEY);
    let app = beside(&place);
    app.scope(async || {
        laravel::db::migrate().await?;
        let mut scratch = Scratch::new();
        // The terminal is closed, or whoever sits there presses Ctrl+C.
        for signal in ["HUP", "INT"] {
            let held = Held::new(&mut scratch);
            let rules = RuleDocument {
                own_computer: Some(true),
                ..three(passes(), &held, "true")
            };
            let here = here(&mut scratch, rules).await?;
            let run = runs::submit(&here.project, &here.engineer, by_hand()).await?;
            let mut terminal = hand_over_in_a_terminal(&place, run.id);
            let began = Instant::now();
            while !held.began() || !terminal.said().contains("close this terminal") {
                assert!(began.elapsed() < Duration::from_secs(30), "{}", terminal.said());
                task::sleep(Duration::from_millis(20)).await;
            }
            // The page knows how far they are, although another program runs them.
            assert!(checking::of(&AgentRun::find_or_fail(run.id).await?).await?.is_some());

            terminal.send(signal);
            terminal.ends();
            assert!(
                AgentRun::find_or_fail(run.id).await?.report.is_none(),
                "they were held up"
            );
            held.let_go();
            let began = Instant::now();
            let run = loop {
                let run = AgentRun::find_or_fail(run.id).await?;
                if run.report.is_some() {
                    break run;
                }
                assert!(began.elapsed() < Duration::from_secs(30), "{signal} ended the checks");
                task::sleep(Duration::from_millis(50)).await;
            };
            let names: BTreeSet<_> = run
                .report
                .as_ref()
                .unwrap()
                .checks
                .iter()
                .map(|check| check.name.as_str())
                .collect();
            assert_eq!(names, BTreeSet::from(["build", "lint", "tests"]));
        }
        Ok::<_, laravel::Error>(())
    })
    .await?;
    drop(app);
    place.gone();
    Ok(())
}

/// Nobody closes it: the terminal waits, and says how the checks went like it always did.
#[laravel::test]
async fn a_terminal_left_open_says_how_the_checks_went() -> laravel::Result<()> {
    let place = Place::new(KEY);
    let app = beside(&place);
    app.scope(async || {
        laravel::db::migrate().await?;
        let mut scratch = Scratch::new();
        let rules = RuleDocument {
            own_computer: Some(true),
            checks: vec![check("tests", vec!["false".into()])],
            ..org_rules()
        };
        let here = here(&mut scratch, rules).await?;
        let run = runs::submit(&here.project, &here.engineer, by_hand()).await?;
        let mut terminal = hand_over_in_a_terminal(&place, run.id);
        terminal.ends();
        let said = terminal.said();
        assert!(said.contains("Required checks failed: tests."), "{said}");
        assert_eq!(AgentRun::find_or_fail(run.id).await?.status, RunStatus::Failed);
        Ok::<_, laravel::Error>(())
    })
    .await?;
    drop(app);
    place.gone();
    Ok(())
}

// Run 8 took its Mac from 49% to 15%, and nothing said a word.
#[test]
fn a_mac_on_battery_is_told_apart() {
    let on_battery = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=38338659)\t24%; discharging; 1:02 remaining present: true\n";
    assert_eq!(awake::left_in(on_battery), Some(24));
    // Plugged in, it is fine however little is left.
    let charging =
        "Now drawing from 'AC Power'\n -InternalBattery-0 (id=38338659)\t9%; charging; 0:34 remaining present: true\n";
    assert_eq!(awake::left_in(charging), None);
    // A Mac without a battery, and one whose answer is something else.
    assert_eq!(awake::left_in("Now drawing from 'AC Power'\n"), None);
    assert_eq!(awake::left_in("Now drawing from 'Battery Power'\n"), None);
    assert_eq!(awake::left_in(""), None);
}

#[test]
fn staying_awake_is_a_setting_people_find() {
    let example = include_str!("../.env.example");
    assert!(example.lines().any(|line| line == "TOLLGATE_STAY_AWAKE=true"));
}
