//! A run belongs to nobody's page: the page that asks for one answers at once, and closing it
//! stops nothing. All of this is with the `sync` queue, which has no worker of its own.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use app::actions::runs::{self, NewRun, RunDirs};
use app::actions::tokens;
use app::models::{
    AgentRun, GuideSpec, Improvement, ImprovementKind, ImprovementState, ImprovementsDocument, Organization, Project,
    Provider, Role, RuleDocument, RunMode, RunStatus, Scope, Study, User,
};
use laravel::model::{create, update};
use laravel::task;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;

use common::{
    IMAGE, Scratch, active_rules, after_delivery, awaiting_approval, demo_repo, docker_ready, launched, member,
    org_rules, unique_dir, waiting_workflow,
};

const FIX: &str = "echo 'pub fn add(a: i32, b: i32) -> i32 { a + b }' > src/lib.rs";
const STUDY: &str = r#"printf '%s\n' '{"structure": {"summary": "It adds.", "projects": [{"project": "demo", "about": "It adds.", "parts": []}], "suggestions": []}}'"#;

fn local_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .create()
}

/// Keeps every agent at work until it is let go, for ten seconds at most.
struct Held {
    go: PathBuf,
}

impl Held {
    fn new(scratch: &mut Scratch) -> Held {
        let folder = scratch.keep(unique_dir("held"));
        fs::create_dir_all(&folder).unwrap();
        Held { go: folder.join("go") }
    }

    fn then(&self, work: &str) -> String {
        format!(
            "n=0; while [ ! -e '{}' ] && [ $n -lt 200 ]; do sleep 0.05; n=$((n+1)); done; {work}",
            self.go.display()
        )
    }

    /// The page has answered: its run is still at work, and gets done once its agent is let go.
    async fn still_at_work(&self) -> laravel::Result<AgentRun> {
        let run = newest().await?;
        assert!(run.workflow_run_id.is_none(), "the page waited until its run was done");
        fs::write(&self.go, "").unwrap();
        launched().await
    }
}

/// Waits until `run` is approved, and no longer than that.
async fn approved(run: &AgentRun) {
    while AgentRun::find_or_fail(run.id).await.unwrap().status != RunStatus::Approved {
        task::sleep(Duration::from_millis(1)).await;
    }
}

fn fix_add() -> NewRun {
    NewRun {
        ticket: "Fix add".into(),
        mode: RunMode::Build,
        agent: "command".into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
        security: Vec::new(),
    }
}

struct Place {
    organization: Organization,
    engineer: User,
    project: Project,
}

async fn place(scratch: &mut Scratch, rules: RuleDocument, agent: &str) -> laravel::Result<Place> {
    let organization = Organization::factory().create().await?;
    active_rules(&organization, rules).await?;
    let repo = demo_repo(scratch);
    Ok(Place {
        engineer: member(&organization, Role::Engineer).await?,
        project: common::project(&organization, &repo, &["sh", "-c", agent]).await?,
        organization,
    })
}

async fn newest() -> laravel::Result<AgentRun> {
    Ok(AgentRun::query().latest(AgentRun::id).first().await?.unwrap())
}

fn passed(run: &AgentRun) -> bool {
    let report = run.report.as_ref().unwrap_or_else(|| panic!("{:?}", run.failure));
    report.checks.iter().all(|check| check.passed)
}

async fn start(app: &Application, place: &Place) -> TestResponse {
    app.post("/runs")
        .acting_as(&place.engineer)
        .json(json!({
            "project_id": place.project.id,
            "mode": "build",
            "agent": "command",
            "ticket": "Fix add",
        }))
        .await
}

#[laravel::test(app = local_app)]
async fn starting_a_run_answers_while_its_agent_works(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let held = Held::new(&mut scratch);
    let place = place(&mut scratch, org_rules(), &held.then(FIX)).await?;

    start(&app, &place).await.assert_redirect();
    let run = held.still_at_work().await?;
    assert!(passed(&run));
    Ok(())
}

#[laravel::test(app = local_app)]
async fn asking_for_a_run_over_the_api_answers_while_its_agent_works(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let held = Held::new(&mut scratch);
    let place = place(&mut scratch, org_rules(), &held.then(FIX)).await?;
    let (_, token) = tokens::issue(&place.engineer, "ci", vec![Scope::SubmitRuns], 30).await?;

    app.post("/api/runs")
        .token(&token)
        .json(json!({ "project_id": place.project.id, "agent": "command", "mode": "build", "ticket": "Fix add" }))
        .await
        .assert_created()
        .assert_json_path("status", "queued");
    let run = held.still_at_work().await?;
    assert!(passed(&run));
    Ok(())
}

#[laravel::test(app = local_app)]
async fn sending_a_change_back_answers_while_its_next_attempt_works(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let held = Held::new(&mut scratch);
    let fixture = awaiting_approval(&mut scratch).await?;
    let mut project = Project::find_or_fail(fixture.run.project_id).await?;
    update!(project {
        agent_command: vec!["sh".to_string(), "-c".to_string(), held.then(FIX)]
    })
    .await?;
    let _waits = waiting_workflow(&app, &fixture.run, &fixture.candidate).await;

    app.post(format!("/runs/{}/send-back", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("notes", "Say why it adds.")])
        .await
        .assert_redirect();
    let next = newest().await?;
    assert_eq!((next.previous_run_id, next.attempt), (Some(fixture.run.id), 2));
    let next = held.still_at_work().await?;
    assert!(passed(&next));
    Ok(())
}

#[laravel::test(app = local_app)]
async fn starting_a_proposal_answers_while_its_agent_works(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let held = Held::new(&mut scratch);
    let rules = RuleDocument {
        improvements: Some(ImprovementsDocument {
            docs: vec!["src/**".into()],
            ..ImprovementsDocument::default()
        }),
        ..org_rules()
    };
    let place = place(&mut scratch, rules, &held.then(FIX)).await?;
    let proposal = create!(Improvement {
        project_id: place.project.id,
        kind: ImprovementKind::Doc,
        provider: Provider::Pagerduty,
        external_id: "P1",
        reference: "P1",
        url: "",
        title: "It subtracts",
        task: "Fix add",
        hidden: Vec::<String>::new(),
        digest: "0".repeat(64),
        state: ImprovementState::Proposed,
    })
    .await?;

    app.post(format!("/improvements/{}/run", proposal.id))
        .acting_as(&place.engineer)
        .form([("agent", "command"), ("digest", proposal.digest.as_str())])
        .await
        .assert_redirect();
    let run = newest().await?;
    assert_eq!(Improvement::find_or_fail(proposal.id).await?.agent_run_id, Some(run.id));
    assert!(passed(&held.still_at_work().await?));
    Ok(())
}

#[laravel::test(app = local_app)]
async fn studying_projects_answers_while_the_agent_reads(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let held = Held::new(&mut scratch);
    let rules = RuleDocument {
        study: Some(GuideSpec {
            agent: "command".into(),
            image: Some(IMAGE.into()),
            command: vec!["sh".into(), "-c".into(), held.then(STUDY)],
        }),
        ..org_rules()
    };
    let place = place(&mut scratch, rules, "true").await?;

    app.post("/studies")
        .acting_as(&place.engineer)
        .json(json!({
            "organization_id": place.organization.id.to_string(),
            "projects": [place.project.id.to_string()],
            "place": "sandbox",
        }))
        .await
        .assert_redirect_to("/structure");
    let run = held.still_at_work().await?;
    assert_eq!(run.status, RunStatus::Completed, "{:?}", run.failure);
    let study = Study::query().first().await?.unwrap();
    assert_eq!((study.agent_run_id, study.failure), (Some(run.id), None));
    Ok(())
}

// A big repository takes longer to deliver than a page may wait. Writing the patch into a pipe
// that nobody reads yet stands in for that.
#[laravel::test(app = common::app)]
async fn approving_answers_while_the_change_is_delivered(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, org_rules(), FIX).await?;
    let run = runs::submit(&place.project, &place.engineer, fix_add()).await?;
    let run = AgentRun::find_or_fail(run.id).await?;
    let code = runs::confirmation_code(&run).await?;
    let pipe = RunDirs::delivered_patch(run.id);
    fs::create_dir_all(pipe.parent().unwrap())?;
    assert!(Command::new("mkfifo").arg(&pipe).status()?.success());

    let answer = app
        .post(format!("/runs/{}/approval", run.id))
        .acting_as(&place.engineer)
        .form([("code", code.as_str())]);
    let answer = task::timeout(Duration::from_secs(15), answer).await;
    let meanwhile = AgentRun::find_or_fail(run.id).await?.status;
    let delivered = task::spawn_blocking(move || fs::read(pipe)).await??;

    answer.expect("the page waited for the delivery").assert_redirect();
    assert_eq!(meanwhile, RunStatus::Approved);
    assert_eq!(Some(delivered), run.patch);
    assert_eq!(after_delivery(&run).await?.status, RunStatus::Delivered);
    Ok(())
}

// The approval counts, so what it lets through is delivered whether or not anyone still looks.
#[laravel::test(app = common::app)]
async fn an_approved_change_is_delivered_although_its_page_was_closed(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let place = place(&mut scratch, org_rules(), FIX).await?;
    let run = runs::submit(&place.project, &place.engineer, fix_add()).await?;
    let run = AgentRun::find_or_fail(run.id).await?;
    let code = runs::confirmation_code(&run).await?;

    let page = async {
        let form = [("code", code.as_str())];
        let path = format!("/runs/{}/approval", run.id);
        app.post(path).acting_as(&place.engineer).form(form).await;
        panic!("the page was to be closed before it answered");
    };
    // Whichever is first ends the other, so the page is closed while its change is delivered.
    task::select! {
        () = page => {}
        () = approved(&run) => {}
    }

    assert_eq!(after_delivery(&run).await?.status, RunStatus::Delivered);
    assert!(Path::new(&RunDirs::delivered_patch(run.id)).exists());
    Ok(())
}
