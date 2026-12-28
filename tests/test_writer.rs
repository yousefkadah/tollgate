//! One agent writes the tests, another writes the code (V26, decision 0089). The two are held
//! apart by the rules of a run, the tests are tried without the code, and a person approves
//! one change with both in it.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use app::actions::own_computer::{self, Next};
use app::actions::runs::{self, Machine, NewRun};
use app::actions::teams::{self, Wanted};
use app::config::tollgate::Tollgate;
use app::models::{
    AgentRun, AutomaticDocument, ByItself, CheckSpec, ImprovementKind, ImprovementsDocument, JobKind, Organization,
    Project, ReviewDocument, Role, RuleDocument, RuleSet, RunEvent, RunMode, RunStatus, TestsDocument, User, WorkerJob,
    WorkerLocation,
};
use app::notifications::{Notice, Person};
use app::workers::{Assignment, Work, coordinator, runner};
use laravel::notification;
use laravel::task;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tollgate_core::rules::DataClass;
use tollgate_core::sandbox::Stop;

use common::{Scratch, active_rules, answered, demo_repo, docker_ready, member, project, unique_dir};

fn local_app() -> Application {
    app_with(&[("TOLLGATE_SANDBOX", "local")])
}

fn local_workers_app() -> Application {
    app_with(&[("TOLLGATE_SANDBOX", "local"), ("TOLLGATE_EXECUTION", "workers")])
}

fn app_with(settings: &[(&str, &str)]) -> Application {
    let app = app::testing::configure().with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string());
    settings
        .iter()
        .fold(app, |app, (name, value)| app.with_env(*name, value.to_string()))
        .create()
}

/// Every test in `tests` runs, so a new one counts without a new rule. Only a test writer may
/// change what is in there.
fn rules() -> RuleDocument {
    RuleDocument {
        writable: Some(vec!["**".into()]),
        checks: vec![CheckSpec {
            name: "tests".into(),
            command: vec![
                "sh".into(),
                "-c".into(),
                "for t in tests/*.sh; do [ ! -e \"$t\" ] || sh \"$t\" || exit 1; done".into(),
            ],
        }],
        requester_may_approve: Some(true),
        tests: Some(TestsDocument {
            paths: vec!["tests/**".into()],
            always: None,
        }),
        ..RuleDocument::default()
    }
}

fn retrying() -> RuleDocument {
    RuleDocument {
        automatic: Some(AutomaticDocument {
            retry_checks: Some(true),
            ..AutomaticDocument::default()
        }),
        review: Some(ReviewDocument {
            attempts: Some(2),
            ..ReviewDocument::default()
        }),
        ..rules()
    }
}

/// It fails until `add` adds, and says so in a way only the checks' output shows.
const TESTS: &str = "printf 'grep -q \"a + b\" src/lib.rs || { echo add-does-not-add; exit 1; }\\n' > tests/add.sh; \
    echo 'the test wants a sum'";
const CODE: &str = "echo 'pub fn add(a: i32, b: i32) -> i32 { a + b }' > src/lib.rs";

/// An agent that writes the tests when it is asked to, and the code when it is asked to. It
/// writes the code only if it finds the tests and hears what was said about them.
fn agent(tests: &str, code: &str) -> String {
    format!(
        "if [ \"$TOLLGATE_MODE\" = analyze ]; then cat <<'PLAN'\n{plan}\nPLAN\nexit; fi\n\
         case \"$TOLLGATE_TICKET\" in\n\
         *'You write the tests'*) {tests} ;;\n\
         *'the test wants a sum'*) [ -e tests/add.sh ] || exit 9; {code} ;;\n\
         *'nobody else'*) echo alone > src/alone.rs ;;\n\
         *) {code} ;;\n\
         esac",
        plan = plan(),
    )
}

fn plan() -> Value {
    json!({ "team": {
        "summary": "The sum, and beside it the readme.",
        "parts": [
            { "title": "The sum", "task": "Fix add.", "paths": ["src/**"], "step": 1 },
            { "title": "The readme", "task": "Say what add does.", "paths": ["README.md"], "step": 1 },
        ],
    }})
}

struct Place {
    organization: Organization,
    engineer: User,
    project: Project,
}

async fn place(scratch: &mut Scratch, rules: RuleDocument, agent: &str) -> laravel::Result<Place> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(&organization, rules).await?;
    let repo = demo_repo(scratch);
    let project = project(&organization, &repo, &["sh", "-c", agent]).await?;
    Ok(Place {
        organization,
        engineer,
        project,
    })
}

fn new_run() -> NewRun {
    NewRun {
        ticket: "Fix add".into(),
        mode: RunMode::Build,
        agent: "command".into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: true,
        security: Vec::new(),
    }
}

async fn submitted(place: &Place, new: NewRun) -> laravel::Result<AgentRun> {
    let run = runs::submit(&place.project, &place.engineer, new).await?;
    settled(&run).await
}

async fn reloaded(run: &AgentRun) -> laravel::Result<AgentRun> {
    AgentRun::find_or_fail(run.id).await
}

/// `run` once it is no longer at work. Checks run without isolation, as the local sandbox
/// does, are the last thing that happens: nobody may approve those.
async fn settled(run: &AgentRun) -> laravel::Result<AgentRun> {
    let started = Instant::now();
    loop {
        let run = reloaded(run).await?;
        let checked = run.report.as_ref().is_some_and(|report| !report.isolated);
        if checked || !matches!(run.status, RunStatus::Queued | RunStatus::Running) {
            return Ok(run);
        }
        assert!(started.elapsed() < Duration::from_secs(120), "the run never got there");
        task::sleep(Duration::from_millis(50)).await;
    }
}

async fn next_attempt(run: &AgentRun) -> laravel::Result<AgentRun> {
    let started = Instant::now();
    loop {
        if let Some(next) = AgentRun::first_where(AgentRun::previous_run_id.eq(run.id)).await? {
            return Ok(next);
        }
        assert!(started.elapsed() < Duration::from_secs(60), "nothing went on");
        task::sleep(Duration::from_millis(50)).await;
    }
}

async fn journaled(run: &AgentRun, kind: &str) -> laravel::Result<Vec<Value>> {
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

fn changed(run: &AgentRun) -> Vec<String> {
    let changes = run.changes.as_ref().unwrap_or_else(|| panic!("{:?}", run.failure));
    changes.iter().map(|change| change.path.clone()).collect()
}

fn passed(run: &AgentRun) -> bool {
    let report = run.report.as_ref().unwrap_or_else(|| panic!("{:?}", run.failure));
    report.checks.iter().all(|check| check.passed)
}

// Acceptance (V26): one agent writes the tests, another the code. The coder finds the tests
// in its copy, the tests are seen to fail without the code, and one approval is asked for
// the change with both in it.
#[laravel::test(app = common::app)]
async fn one_agent_writes_the_tests_and_another_the_code(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, rules(), &agent(TESTS, CODE)).await?;

    let form = app.get("/runs/create").acting_as(&place.engineer).await;
    form.assert_inertia()
        .equals(&format!("testWriters.{}.places.0", place.project.id), "tests/**")
        .equals(&format!("testWriters.{}.refusal", place.project.id), Value::Null)
        .equals(&format!("testWriters.{}.always", place.project.id), false);
    app.post("/runs")
        .acting_as(&place.engineer)
        .json(json!({
            "project_id": place.project.id,
            "mode": "build",
            "agent": "command",
            "ticket": "Fix add",
            "tests_first": true,
        }))
        .await
        .assert_redirect();
    let first = AgentRun::query().order_by(AgentRun::id.asc()).first().await?;
    let run = settled(&first.unwrap()).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    assert_eq!(changed(&run), ["src/lib.rs", "tests/add.sh"]);
    assert!(run.tests_first && !run.team && passed(&run));

    let parts = teams::parts(run.id).await?;
    assert_eq!(parts.len(), 2);
    assert_eq!(
        (changed(&parts[0]), changed(&parts[1])),
        (vec!["tests/add.sh".into()], vec!["src/lib.rs".into()])
    );
    assert!(parts.iter().all(|part| part.candidate_hash.is_none()));
    assert!(parts[0].ticket.contains("tests/**") && parts[0].ticket.contains("Fix add"));

    // The checks ran on the tests alone, and that is told apart from the change's own report.
    let alone = parts[0].report.as_ref().unwrap();
    assert!(alone.isolated && !alone.checks[0].passed);
    let tried = &journaled(&run, "tests.tried").await?[0];
    assert_eq!(tried["failed"], json!(["tests"]));
    assert_eq!(tried["report"], json!(parts[0].report_hash));

    let page = app.get(format!("/runs/{}", run.id)).acting_as(&place.engineer).await;
    page.assert_inertia()
        .equals("team.plan.parts.0.tests", true)
        .equals("team.plan.parts.0.state", "done")
        .equals("team.plan.parts.1.title", "The code")
        .equals("team.tests.state", "asks")
        .equals("team.tests.checks.0", "tests")
        .equals("steps.1.key", "tests")
        .equals("steps.1.state", "done")
        .equals("steps.2.key", "agent")
        .equals("steps.2.state", "done")
        .equals("steps.5.state", "current");
    Ok(())
}

// THREAT-MODEL.md, T51.
#[laravel::test(app = local_app)]
async fn neither_agent_gets_past_the_wall(_app: Application) -> laravel::Result<()> {
    for (tests, code, part, path) in [
        (TESTS, "echo 'exit 0' > tests/add.sh", "The code", "tests/add.sh"),
        (TESTS, "rm tests/add.sh", "The code", "tests/add.sh"),
        (
            TESTS,
            "mkdir -p other && echo x > other/one && mkdir -p tests && echo 'exit 0' > tests/aa.sh",
            "The code",
            "tests/aa.sh",
        ),
        ("echo x > src/helper.rs", CODE, "The tests", "src/helper.rs"),
    ] {
        let mut scratch = Scratch::new();
        let place = place(&mut scratch, rules(), &agent(tests, code)).await?;
        let run = submitted(&place, new_run()).await?;
        assert_eq!(run.status, RunStatus::Failed, "{path}");
        let failure = run.failure.clone().unwrap();
        assert!(failure.contains(part) && failure.contains(path), "{failure}");
        assert!(run.patch.is_none() && run.candidate_hash.is_none());
    }
    Ok(())
}

// Acceptance (V26): the places the rules name are closed to every agent in every run. Only a
// test writer gets in.
#[laravel::test(app = local_app)]
async fn an_agent_alone_cant_write_where_only_a_test_writer_may(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, rules(), TESTS).await?;
    let alone = NewRun {
        tests_first: false,
        security: Vec::new(),
        ..new_run()
    };
    let run = submitted(&place, alone).await?;
    assert_eq!(run.status, RunStatus::Rejected);
    assert!(run.failure.unwrap().contains("tests/add.sh is protected"));
    Ok(())
}

// Acceptance (V26): a protected path is kept from the test writer too, and nobody finds that
// out after the run started.
#[laravel::test(app = local_app)]
async fn a_run_that_could_write_no_tests_doesnt_start(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, common::org_rules(), "true").await?;
    let form = app.get("/runs/create").acting_as(&place.engineer).await;
    form.assert_inertia()
        .has(&format!("testWriters.{}.refusal", place.project.id))
        .equals(&format!("testWriters.{}.closed.0", place.project.id), "tests/**")
        .has_count(&format!("testWriters.{}.closed_by", place.project.id), 0);

    // Whoever may propose other rules is told which ones, and what in them to change.
    let chief = member(&place.organization, Role::ChiefEngineer).await?;
    let set = RuleSet::query().first_or_fail().await?;
    app.get("/runs/create")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals(&format!("testWriters.{}.closed_by.0.id", place.project.id), set.id);
    app.get(format!("/rule-sets/{}/versions/create", set.id))
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("closedTests", json!(["tests/**"]));

    let refused = app
        .post("/runs")
        .from("/runs/create")
        .acting_as(&place.engineer)
        .form([
            ("project_id", place.project.id.to_string()),
            ("mode", "build".into()),
            ("agent", "command".into()),
            ("ticket", "Fix add".into()),
            ("tests_first", "true".into()),
        ])
        .await;
    refused.assert_redirect().assert_invalid(&["agent"]);
    assert_eq!(AgentRun::query().count().await?, 0);
    Ok(())
}

// Acceptance (V26): what the checks say of the tests alone is there to read. It neither stops
// a run nor passes one.
#[laravel::test(app = local_app)]
async fn tests_that_pass_without_the_code_are_shown_for_what_they_are(app: Application) -> laravel::Result<()> {
    for (tests, state) in [
        ("echo 'exit 0' > tests/add.sh; echo 'the test wants a sum'", "nothing"),
        ("echo 'no test helps here'", "none"),
    ] {
        let mut scratch = Scratch::new();
        let place = place(&mut scratch, rules(), &agent(tests, CODE)).await?;
        let run = submitted(&place, new_run()).await?;
        assert!(passed(&run));
        let page = app.get(format!("/runs/{}", run.id)).acting_as(&place.engineer).await;
        page.assert_inertia().equals("team.tests.state", state);
    }
    Ok(())
}

// Acceptance (V26): after failed checks the tests stay as they are, and only the code is
// worked on again, from where it was.
#[laravel::test(app = local_app)]
async fn failed_checks_leave_the_tests_alone(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let code = format!(
        "case \"$TOLLGATE_TICKET\" in *add-does-not-add*) [ -e src/more.rs ] || exit 8; {CODE} ;; *) echo '// soon' > src/more.rs ;; esac"
    );
    let place = place(&mut scratch, retrying(), &agent(TESTS, &code)).await?;
    let first = submitted(&place, new_run()).await?;
    assert_eq!(first.failure.as_deref(), Some("Required checks failed: tests."));
    let tests = teams::parts(first.id).await?.remove(0);

    let next = settled(&next_attempt(&first).await?).await?;
    assert!(next.tests_first && next.carries_on, "{:?}", next.failure);
    assert_eq!(changed(&next), ["src/lib.rs", "src/more.rs", "tests/add.sh"]);
    assert!(passed(&next));
    let parts = teams::parts(next.id).await?;
    assert_eq!(parts.len(), 1, "the tests were written again");
    assert_eq!(changed(&parts[0]), ["src/lib.rs", "src/more.rs"]);
    assert_eq!(teams::of(next.id).await?.unwrap().tests_run_id, Some(tests.id));

    let page = app.get(format!("/runs/{}", next.id)).acting_as(&place.engineer).await;
    page.assert_inertia()
        .equals("team.plan.parts.0.state", "kept")
        .equals("team.plan.parts.0.run", tests.id)
        .equals("team.tests.state", "asks");
    Ok(())
}

// Acceptance (V26): a person's notes reach the test writer first. It goes on from its own
// tests, never sees the code they are for, and never hears what a check printed.
#[laravel::test(app = common::app)]
async fn a_persons_notes_reach_the_test_writer_first(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let tests = format!(
        "case \"$TOLLGATE_TICKET\" in *'The tests should say why'*) grep -q 'a - b' src/lib.rs && [ -e tests/add.sh ] || exit 7; \
         echo '# why' >> tests/add.sh; echo 'the test wants a sum' ;; *) {TESTS} ;; esac"
    );
    let code = format!("[ -e src/one.rs ] && echo two > src/two.rs; echo one > src/one.rs; {CODE}");
    let place = place(&mut scratch, retrying(), &agent(&tests, &code)).await?;
    let first = submitted(&place, new_run()).await?;
    assert_eq!(first.status, RunStatus::AwaitingApproval, "{:?}", first.failure);

    let next = runs::send_back(&first, &place.engineer, "The tests should say why.").await?;
    let next = settled(&next).await?;
    assert_eq!(next.status, RunStatus::AwaitingApproval, "{:?}", next.failure);
    assert_eq!(
        changed(&next),
        ["src/lib.rs", "src/one.rs", "src/two.rs", "tests/add.sh"]
    );
    assert!(next.patch_text().unwrap().contains("+# why"));
    let parts = teams::parts(next.id).await?;
    assert_eq!(parts.len(), 2);
    for part in &parts {
        assert!(part.ticket.contains("The tests should say why."), "{}", part.ticket);
    }
    assert!(!parts[0].ticket.contains("add-does-not-add"));
    let page = app.get(format!("/runs/{}", next.id)).acting_as(&place.engineer).await;
    page.assert_inertia().equals("team.plan.parts.0.state", "done");
    Ok(())
}

// Acceptance (V26): a level can ask for a test writer in every run that makes a change.
#[laravel::test(app = local_app)]
async fn the_rules_can_ask_for_a_test_writer_every_time(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let always = RuleDocument {
        tests: Some(TestsDocument {
            paths: vec!["tests/**".into()],
            always: Some(true),
        }),
        ..rules()
    };
    let place = place(&mut scratch, always, &agent(TESTS, CODE)).await?;
    let form = app.get("/runs/create").acting_as(&place.engineer).await;
    form.assert_inertia()
        .equals(&format!("testWriters.{}.always", place.project.id), true);
    let unasked = NewRun {
        tests_first: false,
        security: Vec::new(),
        ..new_run()
    };
    let run = submitted(&place, unasked).await?;
    assert!(run.tests_first && passed(&run));

    let analyze = NewRun {
        mode: RunMode::Analyze,
        tests_first: false,
        security: Vec::new(),
        ..new_run()
    };
    assert!(!submitted(&place, analyze).await?.tests_first);
    let asked = NewRun {
        mode: RunMode::Analyze,
        ..new_run()
    };
    let refused = runs::submit(&place.project, &place.engineer, asked).await;
    assert_eq!(refused.err().unwrap().status().as_u16(), 422);

    // Rules written before this existed keep their fingerprint.
    let kept = serde_json::to_value(common::org_rules()).unwrap();
    assert!(kept.get("tests").is_none(), "{kept}");
    Ok(())
}

// A proposal that only adds tests is a test writer's work already, and one that only documents
// is nobody's way into the tests.
#[laravel::test(app = common::app)]
async fn a_proposal_for_tests_may_write_where_tests_are(_app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let everywhere = || vec!["**".to_string()];
    let proposing = RuleDocument {
        improvements: Some(ImprovementsDocument {
            tests: everywhere(),
            docs: everywhere(),
            ..ImprovementsDocument::default()
        }),
        ..rules()
    };
    active_rules(&organization, proposing).await?;
    let project = project(&organization, &PathBuf::from("/nowhere"), &["true"]).await?;
    let levels = app::actions::rules::in_force(&project).await?;
    for (kind, path, may) in [
        (Some(ImprovementKind::Test), "tests/new.sh", true),
        (Some(ImprovementKind::Test), "src/lib.rs", false),
        (Some(ImprovementKind::Doc), "tests/new.sh", false),
        (None, "tests/new.sh", false),
    ] {
        let rules = app::actions::rules::combine_for(&levels, kind)?;
        assert_eq!(rules.scope.denial(path).is_none(), may, "{kind:?} {path}");
    }
    Ok(())
}

// Acceptance (V26): in a team the test writer goes before the lead's parts, and no plan, not
// even one a person wrote, gives a part a place for tests or does without the test writer.
#[laravel::test(app = local_app)]
async fn in_a_team_the_test_writer_goes_first(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let agent = format!(
        "case \"$TOLLGATE_TICKET\" in *'this is yours, \"The readme\"'*) echo 'add adds' > README.md; exit ;; esac\n{}",
        agent(TESTS, CODE)
    );
    let place = place(&mut scratch, rules(), &agent).await?;
    let team = NewRun {
        team: Some(Wanted { see_first: true }),
        ..new_run()
    };
    let run = submitted(&place, team).await?;
    assert_eq!(run.status, RunStatus::AwaitingPlan, "{:?}", run.failure);
    let page = app.get(format!("/runs/{}", run.id)).acting_as(&place.engineer).await;
    page.assert_inertia()
        .has_count("team.plan.parts", 3)
        .equals("team.plan.parts.0.tests", true)
        .equals("team.plan.parts.1.step", 2);

    let mut changed_plan = plan()["team"].clone();
    changed_plan["parts"][1]["paths"] = json!(["tests/**"]);
    app.post(format!("/runs/{}/team", run.id))
        .from("/runs")
        .acting_as(&place.engineer)
        .json(json!({ "start": "changed", "plan": changed_plan }))
        .await
        .assert_unprocessable();
    assert_eq!(reloaded(&run).await?.status, RunStatus::AwaitingPlan);

    changed_plan["parts"][1]["paths"] = json!(["README.md"]);
    app.post(format!("/runs/{}/team", run.id))
        .from("/runs")
        .acting_as(&place.engineer)
        .json(json!({ "start": "changed", "plan": changed_plan }))
        .await
        .assert_redirect_back();
    let run = settled(&run).await?;
    assert_eq!(changed(&run), ["README.md", "src/lib.rs", "tests/add.sh"]);
    assert!(passed(&run));
    let parts = teams::parts(run.id).await?;
    assert_eq!(parts.len(), 3);
    assert!(parts[1].ticket.contains("split into 2 parts") && parts[1].ticket.contains("| the test wants a sum"));

    // Each one's page says where it may write.
    for (part, writable) in parts.iter().zip(["tests/**", "src/**", "README.md"]) {
        let page = app.get(format!("/runs/{}", part.id)).acting_as(&place.engineer).await;
        page.assert_inertia()
            .equals("part.tests", part.id == parts[0].id)
            .equals("part.tested", true)
            .equals("loopRules.writable", json!([[writable]]))
            .equals("loopRules.test_writer", true);
    }
    Ok(())
}

async fn claim(app: &Application, token: &str) -> Option<Assignment> {
    let response = app
        .post("/api/worker/claims")
        .token(token)
        .json(json!({ "sandbox": "local" }))
        .await;
    match response.status().as_u16() {
        204 => None,
        200 => Some(serde_json::from_value(response.json()).expect("an assignment")),
        other => panic!("claiming answered {other}"),
    }
}

/// Does `job` the way `tollgate:work` does.
async fn work(app: &Application, scratch: &mut Scratch, token: &str, job: Assignment) -> laravel::Result<()> {
    let seal = app
        .get(format!("/api/worker/jobs/{}/seal", job.job))
        .token(token)
        .await
        .assert_ok()
        .bytes()
        .to_vec();
    let machine = Machine::here(&Stop::new())?;
    let (dir, id) = (scratch.keep(unique_dir("job")), job.job);
    let machine = Arc::new(machine);
    let result = task::spawn_blocking(move || runner::execute(&job, &seal, &dir, &machine)).await?;
    app.post(format!("/api/worker/jobs/{id}/result"))
        .token(token)
        .json(serde_json::to_value(&result).unwrap())
        .await
        .assert_no_content();
    Ok(())
}

// Acceptance (V26): on workers, trying the tests is a job for a machine that ran none of the
// agents, and its answer is told apart from the checks of the change.
#[laravel::test(app = local_workers_app)]
async fn no_worker_that_ran_an_agent_tries_the_tests(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, rules(), &agent(TESTS, CODE)).await?;
    let mut tokens = Vec::new();
    for name in ["agents", "checks"] {
        let (_, token) =
            coordinator::register(&place.organization, name, WorkerLocation::Private, DataClass::Internal).await?;
        tokens.push(token);
    }
    let run = runs::submit(&place.project, &place.engineer, new_run()).await?;

    let tests = claim(&app, &tokens[0]).await.expect("the test writer's job");
    work(&app, &mut scratch, &tokens[0], tests).await?;
    let code = claim(&app, &tokens[0]).await.expect("the coder's job");
    assert!(matches!(&code.work, Work::Agent(agent) if agent.read_only == ["tests"]));
    assert!(claim(&app, &tokens[0]).await.is_none(), "it wrote the tests");
    let tried = claim(&app, &tokens[1]).await.expect("the tests alone");
    assert!(matches!(tried.work, Work::Checks(_)));
    let parts = teams::parts(run.id).await?;
    assert_eq!(tried.run, parts[0].id);
    work(&app, &mut scratch, &tokens[1], tried).await?;
    work(&app, &mut scratch, &tokens[0], code).await?;

    let whole = claim(&app, &tokens[1]).await.expect("the change's own checks");
    assert_eq!(whole.run, run.id);
    work(&app, &mut scratch, &tokens[1], whole).await?;
    let run = settled(&run).await?;
    assert!(passed(&run));
    assert_eq!(journaled(&run, "tests.tried").await?[0]["failed"], json!(["tests"]));
    Ok(())
}

// If no machine is free to try the tests, the change goes on without that.
#[laravel::test(app = local_workers_app)]
async fn nobody_waits_forever_for_the_tests_to_be_tried(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, rules(), &agent(TESTS, CODE)).await?;
    let mut tokens = Vec::new();
    for name in ["agents", "checks"] {
        let (_, token) =
            coordinator::register(&place.organization, name, WorkerLocation::Private, DataClass::Internal).await?;
        tokens.push(token);
    }
    let run = runs::submit(&place.project, &place.engineer, new_run()).await?;
    for _ in 0..2 {
        let job = claim(&app, &tokens[0]).await.expect("an agent's job");
        work(&app, &mut scratch, &tokens[0], job).await?;
    }
    let tried = WorkerJob::first_where(WorkerJob::kind.eq(JobKind::Checks))
        .await?
        .unwrap();
    assert!(teams::out_of_time(vec![tried.id]).await?, "the run stopped");
    assert_eq!(reloaded(&run).await?.status, RunStatus::Running);
    assert!(journaled(&run, "tests.untried").await?.len() == 1);
    assert!(teams::parts(run.id).await?[0].report.is_none());
    Ok(())
}

fn settings() -> Tollgate {
    laravel::config().section::<Tollgate>().clone()
}

fn own_app() -> Application {
    let own = unique_dir("own");
    app_with(&[
        ("TOLLGATE_SANDBOX", "local"),
        ("TOLLGATE_CLAUDE", &own.join("bin/claude").display().to_string()),
        ("TOLLGATE_OWN_COMPUTER_DIR", &own.join("runs").display().to_string()),
    ])
}

/// Puts a stand-in for Claude Code on this computer, which reads its task where Claude Code
/// does: from its input when nobody sits beside it, or as its last argument.
fn claude(scratch: &mut Scratch, agent: &str) -> PathBuf {
    let own = PathBuf::from(settings().own_computer_dir.unwrap());
    let seen = scratch.keep(own.parent().unwrap().to_path_buf());
    fs::create_dir_all(seen.join("bin")).unwrap();
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = --version ] && {{ echo '2.1.357 (Claude Code)'; exit 0; }}\n\
         TOLLGATE_MODE=build\n\
         case \"$*\" in\n\
         *Edit,Write*) TOLLGATE_TICKET=$(cat); echo alone >> '{seen}'/started ;;\n\
         *) for last in \"$@\"; do TOLLGATE_TICKET=$last; done; echo beside >> '{seen}'/started ;;\n\
         esac\n\
         printf '%s\\n' \"$TOLLGATE_TICKET\" >> '{seen}'/told\n\
         {answered}\n",
        seen = seen.display(),
        answered = answered(agent)
    );
    let program = seen.join("bin/claude");
    fs::write(&program, script).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    seen
}

// Acceptance (V26): with their own Claude plan one command has the tests written first, by a
// Claude Code nobody sits beside, and then opens another one for the code, as in any run.
#[laravel::test(app = own_app)]
async fn one_command_has_the_tests_written_and_opens_the_coder(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let rules = RuleDocument {
        own_computer: Some(true),
        ..rules()
    };
    let place = place(&mut scratch, rules, "true").await?;
    let seen = claude(&mut scratch, &agent(TESTS, CODE));
    // Nobody pressed start, so its person hears that it waits: once, though two agents do.
    let new = NewRun {
        agent: "claude-code-local".into(),
        by_itself: Some(ByItself::MarkedTicket),
        ..new_run()
    };
    let notifications = notification::fake();
    let run = runs::submit(&place.project, &place.engineer, new).await?;
    assert_eq!(own_computer::waiting_for(&place.engineer).await?[0].id, run.id);

    app.command(&format!("tollgate:claude {}", run.id))
        .expects_choice("What next?", Next::HandOver)
        .await
        .assert_error_output_contains("“The tests” is done, with 1 file changed");
    notifications.assert_sent_to::<Notice>(&Person::of(&place.engineer).await?);
    notifications.assert_sent_times::<Notice>(1);
    let run = settled(&run).await?;
    assert_eq!(changed(&run), ["src/lib.rs", "tests/add.sh"]);
    assert!(passed(&run));
    assert_eq!(fs::read_to_string(seen.join("started")).unwrap(), "alone\nbeside\n");
    // The source is closed to the test writer only, so neither hears that the rules protect it.
    let told = fs::read_to_string(seen.join("told")).unwrap();
    assert_eq!(told.matches("though another agent's may").count(), 2);
    assert!(!told.contains("The rules protect"));
    assert_eq!(journaled(&run, "tests.tried").await?[0]["failed"], json!(["tests"]));
    let left = fs::read_dir(settings().own_computer_dir.unwrap()).map_or(0, Iterator::count);
    assert_eq!(left, 0, "source was left on this computer");
    Ok(())
}
