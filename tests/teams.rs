//! Several agents share one task (V25, decision 0088): a lead plans, a person starts the
//! plan, and the parts become one change with one set of checks and one approval.

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use app::actions::own_computer::Decided;
use app::actions::project_uses;
use app::actions::runs::{self, AgentRan, Machine, NewRun, RunDirs};
use app::actions::teams::{self, Choice, Led, Wanted};
use app::config::tollgate::Tollgate;
use app::models::{
    AgentRun, Approval, AutomaticDocument, JobKind, JobStatus, Organization, Project, ProjectUse, ReviewDocument, Role,
    RuleDocument, RunEvent, RunMode, RunStatus, StoredPlan, User, Worker, WorkerJob, WorkerLocation,
};
use app::notifications::{Notice, Person};
use app::support::artifacts::{StoredCheck, StoredReport};
use app::workers::{Assignment, JobResult, Work, coordinator, runner};
use app::workflows::RunTeam;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::model::{create, update};
use laravel::notification;
use laravel::task;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tollgate_core::bundle::Bundle;
use tollgate_core::hash::{Digest, sha256};
use tollgate_core::own_computer;
use tollgate_core::patch::Patch;
use tollgate_core::rules::DataClass;
use tollgate_core::sandbox::Stop;
use tollgate_core::tree::Manifest;

use common::{Scratch, active_rules, answered, demo_repo, docker_ready, member, org_rules, project, unique_dir};

fn local_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

/// Two parts at once, and one after them that reads what they made.
fn plan() -> Value {
    json!({ "team": {
        "summary": "The sum and the readme first, then the guide.",
        "parts": [
            { "title": "The sum", "task": "Fix add.", "paths": ["src/**"], "step": 1 },
            { "title": "The readme", "task": "Say what add does.", "paths": ["README.md"], "step": 1 },
            { "title": "The guide", "task": "Write a guide.", "paths": ["docs/**"], "step": 2 },
        ],
    }})
}

const SUM: &str = "echo 'pub fn add(a: i32, b: i32) -> i32 { a + b }' > src/lib.rs; echo 'add is right now'";
const README: &str = "echo 'add adds' > README.md; echo 'the readme says so'";
/// It gets there only if its copy holds what the first two made, and their words reach it.
const GUIDE: &str = "mkdir -p docs && cat src/lib.rs README.md > docs/guide.md && \
    printf '%s' \"$TOLLGATE_TICKET\" | grep -q 'add is right now' && echo 'the guide quotes both'";

/// An agent that plans when it is the lead, and does its part when it has one.
fn agent(plan: &Value, sum: &str, readme: &str, guide: &str) -> String {
    format!(
        "if [ \"$TOLLGATE_MODE\" = analyze ]; then cat <<'PLAN'\n{plan}\nPLAN\nexit; fi\n\
         case \"$TOLLGATE_TICKET\" in\n\
         *'this is yours, \"The sum\"'*) {sum} ;;\n\
         *'this is yours, \"The readme\"'*) {readme} ;;\n\
         *'this is yours, \"The guide\"'*) {guide} ;;\n\
         *'holds the change so far'*) echo again >> docs/guide.md; {SUM} ;;\n\
         *) {SUM}; echo alone > alone.txt ;;\n\
         esac"
    )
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

fn new_run(see_first: bool) -> NewRun {
    NewRun {
        ticket: "Fix add and write about it".into(),
        mode: RunMode::Build,
        agent: "command".into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: Some(Wanted { see_first }),
        tests_first: false,
        security: Vec::new(),
    }
}

async fn submitted(place: &Place, see_first: bool) -> laravel::Result<AgentRun> {
    let run = runs::submit(&place.project, &place.engineer, new_run(see_first)).await?;
    reloaded(&run).await
}

async fn reloaded(run: &AgentRun) -> laravel::Result<AgentRun> {
    AgentRun::find_or_fail(run.id).await
}

/// `run` once it is no longer at work, wherever the team ends. Checks run without isolation,
/// as the local sandbox does, are the last thing that happens: nobody may approve those.
async fn settled(run: &AgentRun) -> laravel::Result<AgentRun> {
    let started = Instant::now();
    loop {
        let run = reloaded(run).await?;
        let checked = run.report.as_ref().is_some_and(|report| !report.isolated);
        if checked || !matches!(run.status, RunStatus::Queued | RunStatus::Running) {
            return Ok(run);
        }
        assert!(started.elapsed() < Duration::from_secs(120), "the team never got there");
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
    let changes = run.changes.as_ref().unwrap();
    changes.iter().map(|change| change.path.clone()).collect()
}

fn statuses(parts: &[AgentRun]) -> Vec<RunStatus> {
    parts.iter().map(|part| part.status).collect()
}

/// Whether the process whose ID is in `file` ends within a few seconds.
async fn gone(file: &PathBuf) -> bool {
    let id = fs::read_to_string(file).unwrap();
    for _ in 0..100 {
        let alive = std::process::Command::new("kill")
            .args(["-0", id.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success();
        if !alive {
            return true;
        }
        task::sleep(Duration::from_millis(100)).await;
    }
    false
}

// Acceptance (V25): a lead plans, a person reads the plan and starts it, the parts of a step
// work at once and the next step builds on them. One change comes out, checked as a whole,
// and one approval delivers it. No part asks for one, is delivered, or counts as a run.
#[laravel::test(app = common::app)]
async fn a_team_makes_one_change_with_one_approval(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, org_rules(), &agent(&plan(), SUM, README, GUIDE)).await?;
    let notifications = notification::fake();

    app.post("/runs")
        .acting_as(&place.engineer)
        .json(json!({
            "project_id": place.project.id,
            "mode": "build",
            "agent": "command",
            "ticket": "Fix add and write about it",
            "team": true,
        }))
        .await
        .assert_redirect();
    let run = settled(&AgentRun::query().first().await?.unwrap()).await?;
    assert_eq!(run.status, RunStatus::AwaitingPlan, "{:?}", run.failure);
    assert!(
        teams::parts(run.id).await?.is_empty(),
        "nobody starts before the plan is read"
    );
    // They are told a moment after the run waits, and the page that started it answered before.
    let started = Instant::now();
    while notifications.sent::<Notice>().is_empty() && started.elapsed() < Duration::from_secs(30) {
        task::sleep(Duration::from_millis(20)).await;
    }
    notifications.assert_sent_to::<Notice>(&Person::of(&place.engineer).await?);

    let page = app.get(format!("/runs/{}", run.id)).acting_as(&place.engineer).await;
    page.assert_inertia()
        .equals("team.can_start", true)
        .equals("team.most", 4)
        .equals("team.plan.parts.0.title", "The sum")
        .equals("team.plan.parts.0.state", "later")
        .equals("steps.1.key", "plan")
        .equals("steps.1.state", "current");
    let dashboard = app.get("/dashboard").acting_as(&place.engineer).await;
    dashboard
        .assert_inertia()
        .equals("waiting.for_you.0.kind", "plan")
        .equals("counts.awaiting_approval", 1);

    app.post(format!("/runs/{}/team", run.id))
        .from("/runs")
        .acting_as(&place.engineer)
        .json(json!({ "start": "as_planned" }))
        .await
        .assert_redirect_back()
        .assert_session_has("status", "The team started.");
    let run = settled(&run).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);

    // One change, checked as a whole in a sandbox of its own.
    assert_eq!(changed(&run), ["README.md", "docs/guide.md", "src/lib.rs"]);
    let patch = run.patch_text().unwrap();
    for line in ["+pub fn add(a: i32, b: i32) -> i32 { a + b }", "+add adds"] {
        assert!(patch.matches(line).count() == 2, "{line} in {patch}");
    }
    let report = run.report.as_ref().unwrap();
    assert!(report.isolated && report.checks.iter().all(|check| check.passed));

    let parts = teams::parts(run.id).await?;
    assert_eq!(statuses(&parts), [RunStatus::Completed; 3]);
    for part in &parts {
        assert!(part.candidate_hash.is_none() && part.report.is_none() && part.delivery.is_none());
        assert_eq!(part.rule_version_ids.0, run.rule_version_ids.0);
        assert_eq!(part.requested_by_id, run.requested_by_id);
    }
    assert_eq!(parts[0].seal_hash, run.seal_hash);
    assert_ne!(
        parts[2].seal_hash, run.seal_hash,
        "it started from what the others made"
    );
    assert_eq!(parts[0].findings.as_deref(), Some("add is right now\n"));

    // The journal says who planned, who started it, and what each part put in.
    let started = &journaled(&run, "team.started").await?[0];
    assert_eq!(started["by"], format!("user:{}", place.engineer.id));
    assert_eq!(started["changed"], false);
    let joined = journaled(&run, "team.joined").await?;
    assert_eq!(joined.len(), 2);
    assert_eq!(joined[0]["parts"][0]["run"], parts[0].id);
    assert_eq!(joined[0]["parts"][0]["patch"], json!(parts[0].patch_hash));
    assert_eq!(joined[1]["last"], true);

    // Approving a part is nothing anyone can do.
    let code = runs::confirmation_code(&run).await?;
    app.post(format!("/runs/{}/approval", parts[0].id))
        .acting_as(&place.engineer)
        .form([("code", code.as_str())])
        .await;
    assert_eq!(Approval::query().count().await?, 0);
    app.post(format!("/runs/{}/approval", run.id))
        .acting_as(&place.engineer)
        .form([("code", code.as_str())])
        .await
        .assert_redirect()
        .assert_valid(&["code"]);
    let run = common::after_delivery(&run).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);
    assert!(RunDirs::delivered_patch(run.id).exists());
    for id in parts.iter().map(|part| part.id).chain([run.id]) {
        app::actions::journal::verify(id).await?;
        assert!(!RunDirs::of(id).root.exists(), "run {id} left something behind");
    }

    // One run in every list and number.
    let runs = app.get("/runs").acting_as(&place.engineer).await;
    runs.assert_inertia()
        .has_count("runs", 1)
        .equals(&format!("agents.{}", run.id), 3);
    let dashboard = app.get("/dashboard").acting_as(&place.engineer).await;
    dashboard
        .assert_inertia()
        .equals("counts.done_this_week", 1)
        .equals("counts.stopped_this_week", 0)
        .has_count("delivered", 1);
    let metrics = app::actions::metrics::for_organization(&place.organization, 30, None).await?;
    assert_eq!((metrics.runs, metrics.delivered), (1, 1));

    // A part has a page, which leads back to its run.
    let page = app
        .get(format!("/runs/{}", parts[1].id))
        .acting_as(&place.engineer)
        .await;
    page.assert_inertia()
        .equals("part.run", run.id)
        .equals("part.title", "The readme")
        .equals("part.number", 2)
        .equals("part.of", 3)
        .equals("loopRules.writable", json!([["README.md"]]))
        .equals("canApprove", false);
    Ok(())
}

// Acceptance (V25): what parts may do alone, they may not do together: the whole change is
// held to the whole scope and to every required check.
#[laravel::test(app = local_app)]
async fn the_whole_change_is_held_to_every_limit_and_check(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let few = RuleDocument {
        max_changed_files: Some(2),
        ..org_rules()
    };
    let place = place(&mut scratch, few, &agent(&plan(), SUM, README, GUIDE)).await?;
    let run = submitted(&place, false).await?;
    assert_eq!(run.status, RunStatus::Rejected, "{:?}", run.failure);
    assert_eq!(statuses(&teams::parts(run.id).await?), [RunStatus::Completed; 3]);

    let mut scratch = Scratch::new();
    let nothing_fixed = agent(
        &plan(),
        "echo '// fixed' >> src/lib.rs; echo 'add is right now'",
        README,
        GUIDE,
    );
    let place = self::place(&mut scratch, org_rules(), &nothing_fixed).await?;
    let run = submitted(&place, false).await?;
    assert_eq!(run.status, RunStatus::Failed);
    assert_eq!(run.failure.as_deref(), Some("Required checks failed: tests."));
    Ok(())
}

// Acceptance (V25): a part that reaches outside its paths fails, though the rules would let
// one agent there. The team stops at once, and the other parts' agents with it.
#[laravel::test(app = local_app)]
async fn a_part_that_fails_stops_the_team(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let pid = scratch.keep(unique_dir("pid"));
    let slow = format!("sleep 300 & echo $! > '{}'; wait", pid.display());
    let outside = format!(
        "until [ -s '{}' ]; do sleep 0.05; done; echo more > notes.txt; {README}",
        pid.display()
    );
    let place = place(&mut scratch, org_rules(), &agent(&plan(), &slow, &outside, GUIDE)).await?;
    let notifications = notification::fake();
    let started = Instant::now();

    let run = submitted(&place, false).await?;
    assert!(
        started.elapsed() < Duration::from_secs(60),
        "it waited for the slow part"
    );
    assert_eq!(run.status, RunStatus::Failed);
    let failure = run.failure.as_deref().unwrap();
    assert!(
        failure.contains("“The readme”") && failure.contains("notes.txt"),
        "{failure}"
    );
    let parts = teams::parts(run.id).await?;
    assert_eq!(statuses(&parts), [RunStatus::Stopped, RunStatus::Rejected]);
    assert!(gone(&pid).await, "the other part's agent still runs");
    // Its person hears of one run that failed.
    notifications.assert_sent_times::<Notice>(1);
    for id in parts.iter().map(|part| part.id).chain([run.id]) {
        assert!(!RunDirs::of(id).root.exists(), "run {id} left something behind");
    }
    Ok(())
}

// Acceptance (V25): stopping the team, or any part of it, stops all of it. A plan that waits
// can be stopped as well.
#[laravel::test(app = local_app)]
async fn stopping_a_team_stops_every_part(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let pids = [scratch.keep(unique_dir("one")), scratch.keep(unique_dir("two"))];
    let slow = |pid: &PathBuf| format!("sleep 300 & echo $! > '{}'; wait", pid.display());
    let agent = agent(&plan(), &slow(&pids[0]), &slow(&pids[1]), GUIDE);
    let place = place(&mut scratch, org_rules(), &agent).await?;

    let submitting = submitted(&place, false);
    let stopping = async {
        let started = Instant::now();
        while !pids
            .iter()
            .all(|pid| fs::read_to_string(pid).is_ok_and(|id| id.ends_with('\n')))
        {
            assert!(started.elapsed() < Duration::from_secs(60), "the parts never started");
            task::sleep(Duration::from_millis(50)).await;
        }
        let run = AgentRun::whole().first().await?.unwrap();
        let parts = teams::parts(run.id).await?;
        assert_eq!(statuses(&parts), [RunStatus::Running; 2], "both work at once");
        app.post(format!("/runs/{}/stop", parts[1].id))
            .from("/runs")
            .acting_as(&place.engineer)
            .await
            .assert_redirect_back();
        laravel::Result::<AgentRun>::Ok(run)
    };
    let (submitted_run, run) = task::join!(submitting, stopping);
    submitted_run?;
    let run = reloaded(&run?).await?;
    assert_eq!(run.status, RunStatus::Stopped);
    assert_eq!(statuses(&teams::parts(run.id).await?), [RunStatus::Stopped; 2]);
    for pid in &pids {
        assert!(gone(pid).await, "an agent still runs");
    }

    let waiting = submitted(&place, true).await?;
    assert_eq!(waiting.status, RunStatus::AwaitingPlan);
    app.post(format!("/runs/{}/stop", waiting.id))
        .from("/runs")
        .acting_as(&place.engineer)
        .await
        .assert_redirect_back();
    assert_eq!(reloaded(&waiting).await?.status, RunStatus::Stopped);
    let late = teams::begin(&waiting, &place.engineer, Choice::AsPlanned).await;
    assert_eq!(late.unwrap_err().status().as_u16(), 409);
    Ok(())
}

// A person may change the plan, or have one agent do it all. The trust core reads what they
// make of it as strictly as the lead's, and the journal says that it was changed.
#[laravel::test(app = local_app)]
async fn a_person_changes_the_plan_or_has_one_agent_do_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, org_rules(), &agent(&plan(), SUM, README, GUIDE)).await?;
    let run = submitted(&place, true).await?;
    assert_eq!(run.status, RunStatus::AwaitingPlan, "{:?}", run.failure);

    let send = |plan: Value| {
        app.post(format!("/runs/{}/team", run.id))
            .from("/runs")
            .acting_as(&place.engineer)
            .json(json!({ "start": "changed", "plan": plan }))
    };
    let mut protected = plan()["team"].clone();
    protected["parts"][1]["paths"] = json!(["tests/add.rs"]);
    let mut meeting = plan()["team"].clone();
    meeting["parts"][1]["paths"] = json!(["SRC/lib.rs"]);
    let mut many = plan()["team"].clone();
    for number in 0..3 {
        let more = json!({ "title": format!("More {number}"), "task": "More.", "paths": [format!("more{number}/**")], "step": 2 });
        many["parts"].as_array_mut().unwrap().push(more);
    }
    for (refused, why) in [(protected, "tests/add.rs"), (meeting, "The sum"), (many, "4")] {
        let response = send(refused).await;
        let said = response.assert_unprocessable().json().to_string();
        assert!(said.contains(why), "{said}");
        assert_eq!(reloaded(&run).await?.status, RunStatus::AwaitingPlan);
    }

    // Someone who can only look can't start it.
    let auditor = member(&place.organization, Role::Auditor).await?;
    app.post(format!("/runs/{}/team", run.id))
        .acting_as(&auditor)
        .json(json!({ "start": "as_planned" }))
        .await
        .assert_forbidden();

    let mut two = plan()["team"].clone();
    two["parts"].as_array_mut().unwrap().pop();
    send(two).await.assert_redirect();
    let run = settled(&run).await?;
    assert_eq!(changed(&run), ["README.md", "src/lib.rs"]);
    assert_eq!(journaled(&run, "team.started").await?[0]["changed"], true);

    let run = submitted(&place, true).await?;
    teams::begin(&run, &place.engineer, Choice::Alone).await?;
    let run = settled(&run).await?;
    assert_eq!(changed(&run), ["alone.txt", "src/lib.rs"]);
    assert_eq!(teams::parts(run.id).await?.len(), 1);
    Ok(())
}

// Whoever asked not to be asked gets a change even when the lead's answer holds no plan: one
// agent does the task. Whoever asked to see the plan reads why there is none.
#[laravel::test(app = local_app)]
async fn an_answer_without_a_plan_leaves_the_task_to_one_agent(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let no_plan = agent(&json!("I would rather not."), SUM, README, GUIDE);
    let place = place(&mut scratch, org_rules(), &no_plan).await?;

    let run = submitted(&place, false).await?;
    assert_eq!(changed(&run), ["alone.txt", "src/lib.rs"], "{:?}", run.failure);
    assert_eq!(journaled(&run, "team.unplanned").await?.len(), 1);

    let run = submitted(&place, true).await?;
    assert_eq!(run.status, RunStatus::AwaitingPlan);
    let page = app.get(format!("/runs/{}", run.id)).acting_as(&place.engineer).await;
    page.assert_inertia().equals("team.plan", Value::Null);
    let team = teams::of(run.id).await?.unwrap();
    assert!(team.failure.is_some());
    let refused = teams::begin(&run, &place.engineer, Choice::AsPlanned).await;
    assert_eq!(refused.unwrap_err().status().as_u16(), 422);
    Ok(())
}

// Acceptance (V25): the lowest level's number of agents wins, one means no teams, and rules
// that say nothing keep the fingerprint they had before teams.
#[laravel::test(app = local_app)]
async fn the_rules_cap_a_team(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let alone = RuleDocument {
        team_size: Some(1),
        ..org_rules()
    };
    let one = place(&mut scratch, alone, &agent(&plan(), SUM, README, GUIDE)).await?;
    let refused = runs::submit(&one.project, &one.engineer, new_run(true)).await;
    let error = refused.expect_err("no team is allowed");
    assert_eq!(error.status().as_u16(), 422);
    assert!(error.to_string().contains("only one agent"), "{error}");
    let page = app.get("/runs/create").acting_as(&one.engineer).await;
    page.assert_inertia()
        .equals(&format!("teamSizes.{}", one.project.id), 1);

    let mut scratch = Scratch::new();
    let pair = RuleDocument {
        team_size: Some(2),
        ..org_rules()
    };
    let two = place(&mut scratch, pair, &agent(&plan(), SUM, README, GUIDE)).await?;
    let run = submitted(&two, true).await?;
    let team = teams::of(run.id).await?.unwrap();
    assert!(team.plan.is_none() && team.failure.unwrap().contains('2'));

    assert!(!serde_json::to_string(&org_rules())?.contains("team_size"));
    let nine = RuleDocument {
        team_size: Some(9),
        ..org_rules()
    };
    assert_ne!(nine.fingerprint(), org_rules().fingerprint());

    // Analyzing makes nothing to share.
    let analyze = NewRun {
        mode: RunMode::Analyze,
        ..new_run(true)
    };
    let refused = runs::submit(&two.project, &two.engineer, analyze).await;
    assert_eq!(refused.err().unwrap().status().as_u16(), 422);
    Ok(())
}

/// The organization's rules with failed checks tried again, once.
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
        ..org_rules()
    }
}

/// A team that leaves the bug in, and an agent after it that fixes it.
fn unfixed() -> String {
    agent(
        &plan(),
        "echo '// soon' >> src/lib.rs; echo 'add is right now'",
        README,
        GUIDE,
    )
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

// Acceptance (V25): when the checks fail, one agent goes on from what the team made. What it
// hands back is compared with the original source, so the change is still whole.
#[laravel::test(app = local_app)]
async fn one_agent_goes_on_from_the_teams_change(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, retrying(), &unfixed()).await?;
    let first = submitted(&place, false).await?;
    assert_eq!(first.failure.as_deref(), Some("Required checks failed: tests."));

    let next = settled(&next_attempt(&first).await?).await?;
    assert!(next.carries_on && !next.team);
    assert_eq!(next.seal_hash, first.seal_hash);
    // What the team made is still there, with the fix.
    assert_eq!(changed(&next), ["README.md", "docs/guide.md", "src/lib.rs"]);
    let patch = next.patch_text().unwrap();
    assert!(patch.contains("+again") && patch.contains("a + b"), "{patch}");
    assert!(next.report.as_ref().unwrap().checks.iter().all(|check| check.passed));
    Ok(())
}

fn workers_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_EXECUTION", "workers")
        .create()
}

async fn claim(app: &Application, token: &str, sandbox: &str) -> Option<Assignment> {
    let response = app
        .post("/api/worker/claims")
        .token(token)
        .json(json!({ "sandbox": sandbox }))
        .await;
    match response.status().as_u16() {
        204 => None,
        200 => Some(serde_json::from_value(response.json()).expect("an assignment")),
        other => panic!("claiming answered {other}"),
    }
}

async fn seal(app: &Application, token: &str, job: u64) -> Vec<u8> {
    app.get(format!("/api/worker/jobs/{job}/seal"))
        .token(token)
        .await
        .assert_ok()
        .bytes()
        .to_vec()
}

/// Answers an agent's job the way a worker does: with what `change` leaves in its copy.
async fn work(app: &Application, token: &str, job: &Assignment, answer: &str, change: impl FnOnce(&PathBuf)) {
    let seal = seal(app, token, job.job).await;
    let tree = unique_dir("worker");
    let manifest = Bundle::from_bytes(&seal).unwrap().unpack(&tree).unwrap();
    change(&tree);
    let changes = STANDARD.encode(Bundle::changes(&manifest, &tree).unwrap().to_bytes());
    let _ = fs::remove_dir_all(&tree);
    let result = JobResult::Agent {
        ran: AgentRan {
            sandbox: "docker".into(),
            isolated: true,
            command: vec!["agent".into()],
            exit: "code:0".into(),
            duration_ms: 40,
            stdout: sha256(b"").to_hex(),
            stderr: sha256(b"").to_hex(),
            truncated: false,
            answer: Some(answer.into()),
            failure: None,
        },
        changes,
    };
    send(app, token, job.job, &result).await;
}

async fn send(app: &Application, token: &str, job: u64, result: &JobResult) {
    app.post(format!("/api/worker/jobs/{job}/result"))
        .token(token)
        .json(serde_json::to_value(result).unwrap())
        .await
        .assert_no_content();
}

fn agent_work(job: &Assignment) -> &runs::AgentJob {
    match &job.work {
        Work::Agent(agent) => agent,
        _ => panic!("not an agent's job"),
    }
}

// Acceptance (V25): workers run the lead and the parts, and none that ran any of them ever
// gets the checks. One is kept free for those, so a team can't use up every worker.
#[laravel::test(app = workers_app)]
async fn no_worker_that_ran_an_agent_runs_the_checks(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, org_rules(), "true").await?;
    let mut tokens = Vec::new();
    for name in ["one", "two", "three"] {
        let (_, token) =
            coordinator::register(&place.organization, name, WorkerLocation::Private, DataClass::Internal).await?;
        tokens.push(token);
    }
    let run = submitted(&place, true).await?;

    let lead = claim(&app, &tokens[0], "docker").await.expect("the lead's job");
    assert_eq!(agent_work(&lead).mode, RunMode::Analyze);
    assert!(agent_work(&lead).ticket.contains("Fix add and write about it"));
    let mut pair = plan();
    pair["team"]["parts"].as_array_mut().unwrap().pop();
    work(&app, &tokens[0], &lead, &pair.to_string(), |_| {}).await;
    assert_eq!(reloaded(&run).await?.status, RunStatus::AwaitingPlan);
    app.post(format!("/runs/{}/team", run.id))
        .acting_as(&place.engineer)
        .json(json!({ "start": "as_planned" }))
        .await
        .assert_redirect();

    let started = Instant::now();
    while WorkerJob::query()
        .filter(WorkerJob::status.eq(JobStatus::Queued))
        .count()
        .await?
        < 2
    {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "the parts were never offered"
        );
        task::sleep(Duration::from_millis(20)).await;
    }
    let sum = claim(&app, &tokens[1], "docker").await.expect("a part");
    assert!(agent_work(&sum).read_only.contains(&"README.md".to_string()));
    assert!(
        claim(&app, &tokens[2], "docker").await.is_none(),
        "nobody would be left for the checks"
    );
    // Whoever ran an agent before may run another.
    let readme = claim(&app, &tokens[0], "docker").await.expect("the other part");
    work(&app, &tokens[0], &readme, "done", |tree| {
        fs::write(tree.join("README.md"), "add adds\n").unwrap();
    })
    .await;
    work(&app, &tokens[1], &sum, "done", |tree| {
        fs::write(tree.join("src/lib.rs"), "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").unwrap();
    })
    .await;

    let whole = reloaded(&run).await?;
    assert_eq!(changed(&whole), ["README.md", "src/lib.rs"], "{:?}", whole.failure);
    let checks = WorkerJob::first_where(WorkerJob::kind.eq(JobKind::Checks))
        .await?
        .unwrap();
    assert_eq!(checks.agent_run_id, run.id);
    assert!(claim(&app, &tokens[0], "docker").await.is_none());
    assert!(claim(&app, &tokens[1], "docker").await.is_none());
    let job = claim(&app, &tokens[2], "docker").await.expect("the checks");
    let Work::Checks(asked) = &job.work else {
        panic!("not the checks")
    };
    let patch = Patch::new(
        STANDARD.decode(&asked.patch).unwrap(),
        Digest::from_hex(&asked.patch_tree).unwrap(),
    );
    let report = JobResult::Checks {
        report: StoredReport {
            seal: job.seal.clone(),
            patch: patch.digest().to_hex(),
            tree: asked.patch_tree.clone(),
            image: asked.image.clone(),
            sandbox: "docker".into(),
            isolated: true,
            checks: vec![StoredCheck {
                name: "tests".into(),
                command: asked.checks[0].command.clone(),
                exit: "code:0".into(),
                duration_ms: 30,
                stdout: sha256(b"").to_hex(),
                stderr: sha256(b"").to_hex(),
                truncated: false,
                passed: true,
                printed: String::new(),
            }],
            services: Vec::new(),
        },
    };
    send(&app, &tokens[2], job.job, &report).await;
    assert_eq!(reloaded(&run).await?.status, RunStatus::AwaitingApproval);
    assert_eq!(Worker::query().count().await?, 3);
    Ok(())
}

fn local_workers_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_EXECUTION", "workers")
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

/// Has the worker with `token` do every job it is given, the way `tollgate:work` does.
/// Returns what it was given.
async fn work_through(app: &Application, scratch: &mut Scratch, token: &str) -> laravel::Result<Vec<Assignment>> {
    let machine = Arc::new(Machine::here(&Stop::new())?);
    let mut done = Vec::new();
    while let Some(job) = claim(app, token, "local").await {
        let seal = seal(app, token, job.job).await;
        let (asked, dir, machine) = (job.clone(), scratch.keep(unique_dir("job")), machine.clone());
        let result = task::spawn_blocking(move || runner::execute(&asked, &seal, &dir, &machine)).await?;
        send(app, token, job.job, &result).await;
        done.push(job);
    }
    Ok(done)
}

// On workers, the attempt after a team starts from the team's change too, and the worker
// that checks it is one that ran neither the team's agents nor the next one's.
#[laravel::test(app = local_workers_app)]
async fn a_worker_goes_on_from_the_teams_change(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, retrying(), &unfixed()).await?;
    let mut tokens = Vec::new();
    for name in ["agents", "checks"] {
        let (_, token) =
            coordinator::register(&place.organization, name, WorkerLocation::Private, DataClass::Internal).await?;
        tokens.push(token);
    }
    let first = submitted(&place, false).await?;
    assert_eq!(work_through(&app, &mut scratch, &tokens[0]).await?.len(), 4);
    assert_eq!(work_through(&app, &mut scratch, &tokens[1]).await?.len(), 1);
    assert_eq!(
        reloaded(&first).await?.failure.as_deref(),
        Some("Required checks failed: tests.")
    );

    let next = next_attempt(&first).await?;
    let started = Instant::now();
    while WorkerJob::first_where(WorkerJob::agent_run_id.eq(next.id))
        .await?
        .is_none()
    {
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "its agent was never offered"
        );
        task::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        claim(&app, &tokens[1], "local").await.is_none(),
        "nobody would be left for the checks"
    );
    let given = work_through(&app, &mut scratch, &tokens[0]).await?;
    assert_eq!(given.len(), 1);
    assert!(agent_work(&given[0]).goes_on_from.is_some());
    assert_eq!(work_through(&app, &mut scratch, &tokens[1]).await?.len(), 1);
    let next = settled(&next).await?;
    assert_eq!(changed(&next), ["README.md", "docs/guide.md", "src/lib.rs"]);
    assert!(next.patch_text().unwrap().contains("+again"));
    assert!(next.report.as_ref().unwrap().checks.iter().all(|check| check.passed));
    Ok(())
}

fn settings() -> Tollgate {
    laravel::config().section::<Tollgate>().clone()
}

fn own_app() -> Application {
    let own = unique_dir("own");
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .with_env("TOLLGATE_CLAUDE", own.join("bin/claude").display().to_string())
        .with_env("TOLLGATE_OWN_COMPUTER_DIR", own.join("runs").display().to_string())
        .create()
}

/// Puts a stand-in for Claude Code on this computer. It notes how it was started and does
/// what [`agent`] would, with its task from where Claude Code reads it.
fn claude(scratch: &mut Scratch, agent: &str) -> PathBuf {
    let own = PathBuf::from(settings().own_computer_dir.unwrap());
    let seen = scratch.keep(own.parent().unwrap().to_path_buf());
    fs::create_dir_all(seen.join("bin")).unwrap();
    let script = format!(
        "#!/bin/sh\n[ \"$1\" = --version ] && {{ echo '2.1.357 (Claude Code)'; exit 0; }}\n\
         printf '%s\\n' \"$@\" > '{seen}'/arguments.$$\n\
         TOLLGATE_TICKET=$(cat)\n\
         case \"$*\" in *Edit,Write*) TOLLGATE_MODE=build; sleep 1 ;; *) TOLLGATE_MODE=analyze ;; esac\n\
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

// Acceptance (V25): with their own Claude plan, one command does it all: Claude Code plans
// and may only read, its person says yes, and the parts work at once. Nobody sits beside
// those, so they can edit files in their folder and run nothing.
#[laravel::test(app = own_app)]
async fn one_command_runs_the_team_on_a_persons_own_plan(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let rules = RuleDocument {
        own_computer: Some(true),
        ..org_rules()
    };
    let place = place(&mut scratch, rules, "true").await?;
    let seen = claude(&mut scratch, &agent(&plan(), SUM, README, GUIDE));
    let new = NewRun {
        agent: "claude-code-local".into(),
        ..new_run(true)
    };
    let run = runs::submit(&place.project, &place.engineer, new).await?;
    let page = app.get(format!("/runs/{}", run.id)).acting_as(&place.engineer).await;
    let command = app::actions::own_computer::typed("tollgate:claude", &run)?;
    page.assert_inertia().equals("ownComputer.command", command);

    // With nobody there to ask, the plan waits.
    app.command(&format!("tollgate:claude {}", run.id))
        .await
        .assert_successful()
        .assert_error_output_contains("The plan: The sum and the readme first, then the guide.")
        .assert_output_contains("2 agents at the same time")
        .assert_error_output_contains("The plan waits for you");
    assert_eq!(reloaded(&run).await?.status, RunStatus::AwaitingPlan);
    assert!(teams::parts(run.id).await?.is_empty());

    app.command(&format!("tollgate:claude {}", run.id))
        .expects_choice("Start?", Decided::Start)
        .await
        .assert_error_output_contains("“The guide” is done, with 1 file changed");

    let run = reloaded(&run).await?;
    assert_eq!(
        changed(&run),
        ["README.md", "docs/guide.md", "src/lib.rs"],
        "{:?}",
        run.failure
    );
    assert!(run.report.as_ref().unwrap().checks.iter().all(|check| check.passed));
    assert_eq!(teams::parts(run.id).await?.len(), 3);

    let mut started: Vec<String> = fs::read_dir(&seen)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.file_name().unwrap().to_string_lossy().starts_with("arguments."))
        .map(|path| fs::read_to_string(path).unwrap())
        .collect();
    assert_eq!(started.len(), 4);
    let parts: Vec<String> = started.extract_if(.., |one| one.contains("Edit,Write")).collect();
    assert_eq!(parts.len(), 3);
    for one in &parts {
        assert!(
            one.contains("--restricted\n") && one.contains("--strict-mcp-config\n"),
            "{one}"
        );
        assert!(
            one.contains("--tools=Read,Grep,Glob,Edit,Write\n") && one.contains("--settings\n"),
            "{one}"
        );
        assert!(!one.contains("Bash") && !one.contains("bypass"), "{one}");
    }
    assert!(started[0].contains("--tools=Read,Grep,Glob\n") && started[0].contains("--safe-mode\n"));
    let left = fs::read_dir(settings().own_computer_dir.unwrap()).map_or(0, Iterator::count);
    assert_eq!(left, 0, "source was left on this computer");
    Ok(())
}

// What an agent made is worth nothing if it reached outside its part: it isn't handed over,
// and its person decides what happens next. What the others made is kept.
#[laravel::test(app = own_app)]
async fn a_part_that_went_wrong_on_a_persons_computer_waits_for_them(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let rules = RuleDocument {
        own_computer: Some(true),
        ..org_rules()
    };
    let place = place(&mut scratch, rules, "true").await?;
    claude(&mut scratch, &agent(&plan(), SUM, "echo x > notes.txt", GUIDE));
    let new = NewRun {
        agent: "claude-code-local".into(),
        ..new_run(false)
    };
    let run = runs::submit(&place.project, &place.engineer, new).await?;

    app.command(&format!("tollgate:claude {}", run.id))
        .await
        .assert_error_output_contains("“The readme” changed what it may not:");
    assert_eq!(reloaded(&run).await?.status, RunStatus::Running);
    let parts = teams::parts(run.id).await?;
    assert_eq!(statuses(&parts), [RunStatus::Completed, RunStatus::Running]);

    // It goes on where it stopped, without what that part may not change.
    claude(&mut scratch, &agent(&plan(), "exit 1", README, GUIDE));
    app.command("tollgate:claude")
        .await
        .assert_error_output_contains("“The readme” is done");
    let run = reloaded(&run).await?;
    assert_eq!(
        changed(&run),
        ["README.md", "docs/guide.md", "src/lib.rs"],
        "{:?}",
        run.failure
    );
    Ok(())
}

/// A team on a person's own computer, whose parts wait for them.
async fn waiting_for_its_person(scratch: &mut Scratch, see_first: bool) -> laravel::Result<(Place, AgentRun)> {
    let rules = RuleDocument {
        own_computer: Some(true),
        ..org_rules()
    };
    let place = place(scratch, rules, "true").await?;
    let new = NewRun {
        agent: "claude-code-local".into(),
        ..new_run(see_first)
    };
    let run = runs::submit(&place.project, &place.engineer, new).await?;
    Ok((place, run))
}

fn ran(answer: &str) -> AgentRan {
    AgentRan {
        sandbox: own_computer::NAME.into(),
        isolated: false,
        command: vec!["claude".into()],
        exit: "code:0".into(),
        duration_ms: 40,
        stdout: sha256(b"").to_hex(),
        stderr: sha256(b"").to_hex(),
        truncated: false,
        answer: Some(answer.into()),
        failure: None,
    }
}

/// Hands over what a person's Claude Code answered for `run`, without a terminal.
async fn answer(run: &AgentRun, said: &str, change: impl FnOnce(&PathBuf)) -> laravel::Result<u64> {
    let run = &reloaded(run).await?;
    let mut job = coordinator::persons_job(run).await?.unwrap();
    update!(job {
        status: JobStatus::Claimed,
        sandbox: Some(own_computer::NAME.to_string()),
    })
    .await?;
    let sealed = RunDirs::of(run.id).sealed;
    let made = unique_dir("made");
    let copied = std::process::Command::new("cp")
        .arg("-R")
        .args([&sealed, &made])
        .status()?;
    assert!(copied.success());
    change(&made);
    let changes = Bundle::changes(&Manifest::scan(&sealed)?, &made)?.to_bytes();
    fs::remove_dir_all(&made)?;
    coordinator::accept_from_person(run, &job, ran(said), changes).await?;
    coordinator::go_on(job.id).await?;
    Ok(job.id)
}

// A step of the workflow runs again if the server went away before it was recorded. Neither
// opening a step nor joining one may lose or double what was there.
#[laravel::test(app = own_app)]
async fn a_step_that_runs_again_goes_on_with_what_is_there(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (place, run) = waiting_for_its_person(&mut scratch, true).await?;
    let lead = answer(&run, &plan().to_string(), |_| {}).await?;
    assert_eq!(reloaded(&run).await?.status, RunStatus::AwaitingPlan);
    assert_eq!(teams::finish_lead(run.id, lead).await?, Led::Waits);

    teams::begin(&reloaded(&run).await?, &place.engineer, Choice::AsPlanned).await?;
    assert_eq!(teams::finish_lead(run.id, lead).await?, Led::Waits);
    let parts = teams::parts(run.id).await?;
    let jobs = teams::open_step(run.id, 1, Some(JobKind::Person)).await?;
    assert_eq!(teams::open_step(run.id, 1, Some(JobKind::Person)).await?, jobs);
    assert_eq!(teams::parts(run.id).await?.len(), 2);
    assert_eq!(jobs.len(), 2);

    answer(&parts[0], "add is right now", |made| {
        fs::write(made.join("src/lib.rs"), "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").unwrap();
    })
    .await?;
    answer(&parts[1], "the readme says so", |made| {
        fs::write(made.join("README.md"), "add adds\n").unwrap();
    })
    .await?;
    let parts = teams::parts(run.id).await?;
    assert_eq!(parts.len(), 3, "{:?}", reloaded(&run).await?.failure);
    assert!(teams::join(run.id, 1).await?);
    assert_eq!(journaled(&run, "team.joined").await?.len(), 1);
    // The next step's source is still there to start from.
    let guide = RunDirs::of(parts[2].id).sealed.join("README.md");
    assert_eq!(fs::read_to_string(guide)?, "add adds\n");
    assert_eq!(reloaded(&run).await?.status, RunStatus::Running);
    Ok(())
}

// Answers that are all in when the wait for them runs out are as good as any.
#[laravel::test(app = own_app)]
async fn answers_that_come_in_at_the_last_moment_count(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (_place, run) = waiting_for_its_person(&mut scratch, false).await?;
    answer(&run, &plan().to_string(), |_| {}).await?;
    let jobs = teams::open_step(run.id, 1, Some(JobKind::Person)).await?;
    for job in &jobs {
        let answered = WorkerJob::query().filter(WorkerJob::id.eq(*job));
        update!(answered {
            status: JobStatus::Done,
            sandbox: Some(own_computer::NAME.to_string()),
            result: Some(laravel::db::Json(json!({ "ran": ran("done") }))),
        })
        .await?;
    }
    for part in teams::parts(run.id).await? {
        let sealed = RunDirs::of(part.id).sealed;
        fs::write(
            RunDirs::of(part.id).root.join("changes.bundle"),
            Bundle::changes(&Manifest::scan(&sealed)?, &sealed)?.to_bytes(),
        )?;
    }
    assert!(teams::out_of_time(jobs.clone()).await?, "both answers were in");
    assert_eq!(statuses(&teams::parts(run.id).await?), [RunStatus::Completed; 2]);
    assert_eq!(reloaded(&run).await?.status, RunStatus::Running);

    // Without them, the team is over.
    let (_place, run) = waiting_for_its_person(&mut scratch, false).await?;
    answer(&run, &plan().to_string(), |_| {}).await?;
    let jobs = teams::open_step(run.id, 1, Some(JobKind::Person)).await?;
    assert!(!teams::out_of_time(jobs).await?);
    assert_eq!(reloaded(&run).await?.status, RunStatus::Failed);
    Ok(())
}

// Whenever a person stops the team, nothing of it is left at work.
#[laravel::test(app = own_app)]
async fn stopping_while_parts_are_made_leaves_none_at_work(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (place, _) = waiting_for_its_person(&mut scratch, true).await?;
    for round in 0..12 {
        let new = NewRun {
            agent: "claude-code-local".into(),
            ..new_run(true)
        };
        let run = runs::submit(&place.project, &place.engineer, new).await?;
        answer(&run, &plan().to_string(), |_| {}).await?;
        let waiting = reloaded(&run).await?;
        let started = teams::begin(&waiting, &place.engineer, Choice::AsPlanned);
        let stopped = async {
            task::sleep(Duration::from_millis(round * 4)).await;
            runs::stop(&waiting, &place.engineer).await
        };
        let (_, stopped) = task::join!(started, stopped);
        stopped?;
        assert_eq!(reloaded(&run).await?.status, RunStatus::Stopped);
        for part in teams::parts(run.id).await? {
            assert_eq!(part.status, RunStatus::Stopped, "round {round}");
            let open = WorkerJob::agent_run_id.eq(part.id) & WorkerJob::status.ne(JobStatus::Expired);
            assert!(WorkerJob::first_where(open).await?.is_none(), "round {round}");
            assert!(!RunDirs::of(part.id).root.exists(), "round {round}");
            assert_eq!(journaled(&part, "run.ended").await?.len(), 1, "round {round}");
        }
    }
    Ok(())
}

// Two parts that go wrong at the same moment end one team, once.
#[laravel::test(app = local_app)]
async fn parts_that_fail_together_end_the_team_once(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, org_rules(), &agent(&plan(), "exit 1", "exit 1", GUIDE)).await?;
    for _ in 0..6 {
        let notifications = notification::fake();
        let run = submitted(&place, false).await?;
        assert_eq!(run.status, RunStatus::Failed);
        assert_eq!(journaled(&run, "run.ended").await?.len(), 1);
        notifications.assert_sent_times::<Notice>(1);
    }
    Ok(())
}

// With a queue worker, a job has an hour, so every step of the team gets one of its own.
#[laravel::test(app = local_app)]
async fn every_step_gets_a_queue_job_of_its_own(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, org_rules(), &agent(&plan(), SUM, README, GUIDE)).await?;
    let waiting = submitted(&place, true).await?;
    let workflow = RunTeam {
        agent_run_id: waiting.id,
        mode: RunMode::Build,
        on_workers: false,
        on_own_computer: false,
        rests: true,
        without_lead: false,
        tests_first: false,
    };
    let run = app
        .workflow(workflow)
        .with_step("seal", ())
        .with_step("lead", Led::Starts)
        .with_step("team", 2_u32)
        .with_step("open 1", Vec::<u64>::new())
        .with_step("work 1", ())
        .with_step("join 1", true)
        .await;
    run.assert_sleeping();
    run.assert_step_not_ran("open 1");
    app.travel(2.seconds());
    run.advance().await;
    run.assert_sleeping();
    run.assert_step_not_ran("open 2");
    Ok(())
}

// A second terminal never takes the folders from under the agents that work in them.
#[laravel::test(app = own_app)]
async fn one_terminal_at_a_time_works_on_a_team(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (_place, run) = waiting_for_its_person(&mut scratch, false).await?;
    claude(&mut scratch, &agent(&plan(), SUM, README, GUIDE));
    answer(&run, &plan().to_string(), |_| {}).await?;

    let held = app::actions::own_computer::hold(&run)
        .await?
        .expect("nobody else is at work");
    app.command(&format!("tollgate:claude {}", run.id))
        .await
        .assert_error_output_contains("Another terminal is at work on this run");
    drop(held);
    app.command(&format!("tollgate:claude {}", run.id))
        .await
        .assert_error_output_contains("“The guide” is done");
    assert_eq!(changed(&reloaded(&run).await?).len(), 3);

    Ok(())
}

// A change in another project can wait for the team's, and never for one part of it, which is
// not delivered by itself.
#[laravel::test(app = local_app)]
async fn no_change_follows_a_part(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, org_rules(), &agent(&plan(), SUM, README, GUIDE)).await?;
    let mut api = place.project.clone();
    update!(api { name: "api" }).await?;
    let repo = demo_repo(&mut scratch);
    let web = project(&place.organization, &repo, &["true"]).await?;
    create!(ProjectUse {
        project_id: web.id,
        used_project_id: place.project.id,
    })
    .await?;
    let run = submitted(&place, false).await?;
    let part = &teams::parts(run.id).await?[0];
    assert!(project_uses::follow_on(&run, &web).await?.is_some());
    assert!(project_uses::follow_on(part, &web).await?.is_none());
    for (id, listed) in [(run.id, 1), (part.id, 0)] {
        let page = app.get(format!("/runs/{id}")).acting_as(&place.engineer).await;
        page.assert_inertia().has_count("usedBy", listed);
    }
    Ok(())
}

// A plan is kept as the trust core read it, and read again wherever it is used.
#[test]
fn a_kept_plan_reads_the_same_again() {
    let plan: StoredPlan = serde_json::from_value(plan()["team"].clone()).unwrap();
    assert_eq!(plan.parts.len(), 3);
    assert_eq!(plan.parts[2].step, 2);
}
