#![allow(dead_code)]

pub mod azure_devops;
pub mod bitbucket;
pub mod datadog;
pub mod gateway;
pub mod github;
pub mod gitlab;
pub mod pagerduty;
pub mod place;
pub mod sentry;
pub mod sign_in;
pub mod signals;
pub mod spans;
pub mod terminal;

use std::fs;
use std::future::poll_fn;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::task::Poll;
use std::time::{Duration, Instant};

use app::actions::runs::{self, RunDirs};
use app::config::tollgate::Tollgate;
use app::models::{
    AgentRun, CheckSpec, CodeHost, Integration, Membership, Organization, Project, Provider, Role, RuleDocument,
    RuleLevel, RuleSet, RuleStatus, RuleVersion, RunMode, RunStatus, User,
};
use app::workflows::RunAgent;
use laravel::Application;
use laravel::model::{create, update};
use laravel::task;
use laravel::testing::TestRun;
use laravel::testing::prelude::*;
use laravel::workflow::{self, RunInfo, Status};
use serde_json::json;
use tollgate_core::sandbox::Exit;
use tollgate_core::verify::{CheckResult, Report};

pub const IMAGE: &str = "busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028";

/// An application whose run files go to a directory of its own, removed by [`Scratch`].
pub fn app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .create()
}

/// The same, but Git may also fetch over `file://`, so a local directory can stand in
/// for a code host. Production allows HTTPS only.
pub fn app_with_local_remotes() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_GIT_PROTOCOLS", "https:file")
        .create()
}

/// Removes the application's work directory, and anything else given, when dropped.
pub struct Scratch(Vec<PathBuf>);

impl Scratch {
    pub fn new() -> Scratch {
        Scratch(vec![work_dir()])
    }

    pub fn keep(&mut self, path: PathBuf) -> PathBuf {
        self.0.push(path.clone());
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        for path in &self.0 {
            // Some tests keep a single file, such as the process ID of an agent they started.
            if std::fs::remove_file(path).is_err() {
                let _ = tollgate_core::tree::remove_tree(path);
            }
        }
    }
}

pub fn work_dir() -> PathBuf {
    laravel::config().section::<Tollgate>().work_dir()
}

pub fn unique_dir(label: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos();
    std::env::temp_dir().join(format!("tollgate-app-{label}-{}-{n}-{nanos}", std::process::id()))
}

pub fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    assert!(
        status.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&status.stderr)
    );
}

pub fn git_output(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

/// A repository whose `add` has a bug and whose tests catch it.
pub fn demo_repo(scratch: &mut Scratch) -> PathBuf {
    let repo = scratch.keep(unique_dir("repo"));
    fs::create_dir_all(repo.join("src")).unwrap();
    fs::create_dir_all(repo.join("tests")).unwrap();
    fs::write(repo.join("src/lib.rs"), "pub fn add(a: i32, b: i32) -> i32 { a - b }\n").unwrap();
    fs::write(repo.join("tests/add.rs"), "assert_eq!(add(2, 2), 4);\n").unwrap();
    fs::write(repo.join("README.md"), "demo\n").unwrap();
    fs::create_dir_all(repo.join(".github")).unwrap();
    fs::write(repo.join(".github/CODEOWNERS"), "* @acme/everyone\nsrc/ @acme/core\n").unwrap();
    git(&repo, &["init", "--quiet", "--initial-branch=main"]);
    git(&repo, &["add", "--all"]);
    git(&repo, &["commit", "--quiet", "-m", "start"]);
    repo
}

pub async fn member(organization: &Organization, role: Role) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    create!(Membership {
        organization_id: organization.id,
        user_id: user.id,
        role,
    })
    .await?;
    Ok(user)
}

/// For a stand-in for Claude Code that nobody sits beside: it does `work`, and what that prints it
/// says in the message Claude Code ends with.
pub fn answered(work: &str) -> String {
    format!(
        r#"work() {{
{work}
}}
said=$(work); code=$?
said=$(printf '%s' "$said" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' | awk 'NR > 1 {{ printf "\\n" }} {{ printf "%s", $0 }}')
printf '{{"type":"result","subtype":"success","is_error":false,"result":"%s"}}\n' "$said"
exit $code"#
    )
}

/// The organization's rules: anything but the tests may change, and one check must pass.
pub fn org_rules() -> RuleDocument {
    RuleDocument {
        writable: Some(vec!["**".into()]),
        protected: vec!["tests/**".into()],
        checks: vec![CheckSpec {
            name: "tests".into(),
            command: vec!["sh".into(), "-c".into(), "grep -q 'a + b' src/lib.rs".into()],
        }],
        requester_may_approve: Some(true),
        ..RuleDocument::default()
    }
}

pub async fn active_rules(organization: &Organization, document: RuleDocument) -> laravel::Result<RuleVersion> {
    let proposer = member(organization, Role::ChiefEngineer).await?;
    let approver = member(organization, Role::RuleApprover).await?;
    let set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: "Organization rules",
    })
    .await?;
    let fingerprint = document.fingerprint();
    create!(RuleVersion {
        rule_set_id: set.id,
        number: 1,
        document,
        fingerprint,
        status: RuleStatus::Active,
        proposed_by_id: proposer.id,
        approved_by_id: approver.id,
        activated_at: laravel::now(),
    })
    .await
}

pub async fn project(organization: &Organization, repo: &Path, agent_command: &[&str]) -> laravel::Result<Project> {
    create!(Project {
        organization_id: organization.id,
        name: "demo",
        code_host: CodeHost::Local,
        repo: repo.display().to_string(),
        default_branch: "main",
        data_class: "internal",
        image: IMAGE,
        agent_command: agent_command.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
    })
    .await
}

/// A build run that went through every stage up to approval, without Docker: the agent's
/// fix is written straight into the work tree and the check results are recorded as an
/// isolated sandbox would report them.
pub struct AwaitingApproval {
    pub organization: Organization,
    pub engineer: User,
    pub run: AgentRun,
    pub candidate: String,
    pub code: String,
}

pub async fn awaiting_approval(scratch: &mut Scratch) -> laravel::Result<AwaitingApproval> {
    awaiting_approval_under(scratch, org_rules()).await
}

pub async fn awaiting_approval_under(scratch: &mut Scratch, rules: RuleDocument) -> laravel::Result<AwaitingApproval> {
    let organization = Organization::factory().create().await?;
    let repo = demo_repo(scratch);
    let project = project(&organization, &repo, &["true"]).await?;
    awaiting_approval_in(organization, project, rules).await
}

/// A GitHub project for `organization`, its repository hosted under `scratch`. Returns
/// it with the host's head commit. The API must be faked with [`github::fake`].
pub async fn github_project(organization: &Organization, scratch: &mut Scratch) -> laravel::Result<(Project, String)> {
    hosted_project(organization, scratch, CodeHost::Github).await
}

/// The same on GitLab; fake the API with [`gitlab::fake`].
pub async fn gitlab_project(organization: &Organization, scratch: &mut Scratch) -> laravel::Result<(Project, String)> {
    hosted_project(organization, scratch, CodeHost::Gitlab).await
}

async fn hosted_project(
    organization: &Organization,
    scratch: &mut Scratch,
    code_host: CodeHost,
) -> laravel::Result<(Project, String)> {
    let repo = demo_repo(scratch);
    let host = scratch.keep(unique_dir("host"));
    let head = github::host_repository(&repo, &host);
    let (provider, api) = match code_host {
        CodeHost::Gitlab => (Provider::Gitlab, gitlab::API),
        _ => (Provider::Github, github::API),
    };
    let account = create!(Integration {
        organization_id: organization.id,
        provider,
        settings: json!({ "url": format!("file://{}", host.display()), "api_url": api }),
        token: github::TOKEN,
    })
    .await?;
    let project = create!(Project {
        organization_id: organization.id,
        name: "demo",
        code_host,
        integration_id: Some(account.id),
        repo: "acme/demo",
        default_branch: "main",
        data_class: "internal",
        image: IMAGE,
        agent_command: vec!["true".to_string()],
    })
    .await?;
    Ok((project, head))
}

/// The run's workflow, stubbed up to the point where it waits for approval of `candidate`.
pub async fn waiting_workflow(app: &Application, run: &AgentRun, candidate: &str) -> TestRun {
    app.workflow(RunAgent {
        agent_run_id: run.id,
        mode: RunMode::Build,
        on_workers: false,
        on_own_computer: false,
    })
    .with_step("seal", ())
    .with_step("agent", true)
    .with_step("inspect", true)
    .with_step("verify", true)
    .with_step("candidate", candidate.to_string())
    .await
}

/// Goes on with the `workflow` of an approved run to its end. Approving answers while the change is
/// delivered beside it, and nothing goes on with a workflow twice at once, so that is waited for.
pub async fn to_its_end(workflow: &TestRun) -> &TestRun {
    let started = Instant::now();
    while !workflow.advance().await.info().is_some_and(|info| is_over(&info)) {
        assert!(started.elapsed() < Duration::from_secs(60), "the workflow never ended");
        task::sleep(Duration::from_millis(20)).await;
    }
    workflow
}

/// The approved `run`, once its own workflow has delivered it.
pub async fn after_delivery(run: &AgentRun) -> laravel::Result<AgentRun> {
    let started = Instant::now();
    loop {
        let run = AgentRun::find_or_fail(run.id).await?;
        let workflow = workflow::find(run.workflow_run_id.expect("a workflow")).await?;
        if workflow.is_some_and(|info| is_over(&info)) {
            return Ok(run);
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "run {} was never delivered",
            run.id
        );
        task::sleep(Duration::from_millis(20)).await;
    }
}

fn is_over(info: &RunInfo) -> bool {
    matches!(info.status(), Status::Completed | Status::Failed | Status::Cancelled)
}

/// The newest run, once its workflow was started. A page answers before that, and the `sync` queue
/// has by then gone through it as far as it goes without anyone.
pub async fn launched() -> laravel::Result<AgentRun> {
    let started = Instant::now();
    loop {
        let run = AgentRun::query().latest(AgentRun::id).first().await?.expect("a run");
        if run.workflow_run_id.is_some() {
            return Ok(run);
        }
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "run {} was never started",
            run.id
        );
        task::sleep(Duration::from_millis(20)).await;
    }
}

/// Like [`awaiting_approval_under`], for a run on `project`.
pub async fn awaiting_approval_in(
    organization: Organization,
    project: Project,
    rules: RuleDocument,
) -> laravel::Result<AwaitingApproval> {
    let verified = verified_in(organization, project, rules).await?;
    let candidate = runs::propose_candidate(verified.run.id).await?;
    awaiting(verified, candidate).await
}

/// A build run whose change passed its checks, without Docker, before its reviewers and
/// its candidate.
pub struct Verified {
    pub organization: Organization,
    pub engineer: User,
    pub run: AgentRun,
}

impl Verified {
    /// Proposes the candidate, as the run's next step does.
    pub async fn propose(self) -> laravel::Result<AwaitingApproval> {
        let candidate = runs::propose_candidate(self.run.id).await?;
        awaiting(self, candidate).await
    }
}

async fn awaiting(verified: Verified, candidate: String) -> laravel::Result<AwaitingApproval> {
    let run = AgentRun::find_or_fail(verified.run.id).await?;
    let code = runs::confirmation_code(&run).await?;
    Ok(AwaitingApproval {
        organization: verified.organization,
        engineer: verified.engineer,
        run,
        candidate,
        code,
    })
}

pub async fn verified_under(scratch: &mut Scratch, rules: RuleDocument) -> laravel::Result<Verified> {
    let organization = Organization::factory().create().await?;
    let repo = demo_repo(scratch);
    let project = project(&organization, &repo, &["true"]).await?;
    verified_in(organization, project, rules).await
}

pub async fn verified_in(
    organization: Organization,
    project: Project,
    rules: RuleDocument,
) -> laravel::Result<Verified> {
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
    let run = verify_fix(run.id).await?;
    Ok(Verified {
        organization,
        engineer,
        run,
    })
}

/// Seals a queued run, has its "agent" fix `add`, and records a passing report for the
/// fix, without Docker: the run is ready for its candidate.
pub async fn verify_fix(run_id: u64) -> laravel::Result<AgentRun> {
    verify_source(run_id, "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").await
}

/// [`verify_fix`], for an "agent" that writes `source` instead.
pub async fn verify_source(run_id: u64, source: &str) -> laravel::Result<AgentRun> {
    verify_work(run_id, |tree| fs::write(tree.join("src/lib.rs"), source).unwrap()).await
}

/// The same for an "agent" that does `work` in its copy of the source.
pub async fn verify_work(run_id: u64, work: impl FnOnce(&Path)) -> laravel::Result<AgentRun> {
    let (run, passed) = checked(run_id, work, Exit::Code(0), "").await?;
    assert!(passed);
    Ok(run)
}

/// The same with an "agent" that writes `source`, whose check then fails and prints `said`.
pub async fn fail_checks(run_id: u64, source: &str, said: &str) -> laravel::Result<AgentRun> {
    let write = |tree: &Path| fs::write(tree.join("src/lib.rs"), source).unwrap();
    let (run, passed) = checked(run_id, write, Exit::Code(1), said).await?;
    assert!(!passed);
    Ok(run)
}

async fn checked(run_id: u64, work: impl FnOnce(&Path), exit: Exit, said: &str) -> laravel::Result<(AgentRun, bool)> {
    runs::seal(run_id).await?;
    let mut run = AgentRun::find_or_fail(run_id).await?;
    work(&runs::prepare_work_tree(&run).await?);
    if !runs::inspect(run.id).await? {
        panic!("inspection failed: {:?}", AgentRun::find_or_fail(run.id).await?.failure);
    }

    run = AgentRun::find_or_fail(run.id).await?;
    let patch = runs::stored_patch(&run)?;
    let report = Report {
        seal: tollgate_core::hash::Digest::from_hex(run.seal_hash.as_deref().unwrap()).unwrap(),
        patch: patch.digest(),
        tree: patch.tree(),
        image: IMAGE.into(),
        sandbox: "docker".into(),
        isolated: true,
        checks: vec![CheckResult {
            name: "tests".into(),
            command: org_rules().checks[0].command.clone(),
            exit,
            duration: Duration::from_millis(40),
            stdout: tollgate_core::hash::sha256(said.as_bytes()),
            stderr: tollgate_core::hash::sha256(b""),
            truncated: false,
            printed: tollgate_core::verify::printed(said.as_bytes(), b""),
        }],
        services: Vec::new(),
    };
    let passed = runs::record_report(run.id, &report).await?;
    Ok((AgentRun::find_or_fail(run.id).await?, passed))
}

/// Rewrites one byte of a stored patch, as someone with database access might.
pub async fn tamper_with_patch(run: &AgentRun) -> laravel::Result<()> {
    let mut run = AgentRun::find_or_fail(run.id).await?;
    let mut patch = run.patch.clone().unwrap();
    let at = patch.len() - 2;
    patch[at] ^= 1;
    update!(run { patch: patch }).await?;
    Ok(())
}

pub fn sealed_dir(run: &AgentRun) -> PathBuf {
    RunDirs::of(run.id).sealed
}

/// Stops waiting for `work` as soon as `reached`, as a browser does whose page is closed.
pub async fn left_once<T>(reached: impl Fn() -> bool, work: impl IntoFuture<Output = T>) {
    let reached = poll_fn(|context| {
        if reached() {
            return Poll::Ready(());
        }
        context.waker().wake_by_ref();
        Poll::Pending
    });
    task::select! {
        biased;
        () = reached => {}
        _ = work.into_future() => panic!("it was to be left before it ended"),
    }
}

/// Whether Docker can run the test image. CI sets `TOLLGATE_REQUIRE_DOCKER=1` so a
/// missing Docker fails instead of skipping.
pub fn docker_ready() -> bool {
    let required = std::env::var("TOLLGATE_REQUIRE_DOCKER").is_ok_and(|v| v == "1");
    let ready = Command::new("docker")
        .args(["image", "inspect", IMAGE])
        .output()
        .is_ok_and(|o| o.status.success())
        || Command::new("docker")
            .args(["pull", "--quiet", IMAGE])
            .output()
            .is_ok_and(|o| o.status.success());
    if !ready && required {
        panic!("TOLLGATE_REQUIRE_DOCKER=1 but Docker cannot run {IMAGE}");
    }
    if !ready {
        eprintln!("skipping: Docker is not available");
    }
    ready
}
