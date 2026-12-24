//! Delivery to Azure DevOps: a run seals the host's commit, the approved change is pushed
//! as one commit on a new branch, checked against the host's own view of it, and opened
//! as a draft pull request. A commit that fails the check is removed again.

mod common;

use app::actions::journal;
use app::actions::merges;
use app::actions::runs::approval_token;
use app::integrations::code_host::{self, Proposal};
use app::integrations::{Connection, DeliveryRecord, OutcomeState};
use app::models::{AgentRun, CodeHost, Integration, Organization, Project, Provider, Role, RunMode, RunStatus};
use app::support::artifacts::{StoredChange, StoredChangeKind, StoredEntry};
use app::workflows::RunAgent;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::db::Json;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::TestRun;
use laravel::testing::prelude::*;

use common::azure_devops::{self, AzureDevops, DELIVERED, PULL_REQUEST};
use common::{AwaitingApproval, Scratch, awaiting_approval_in, member, org_rules, unique_dir};

const FIXED: &[u8] = b"pub fn add(a: i32, b: i32) -> i32 { a + b }\n";
const ZEROS: &str = "0000000000000000000000000000000000000000";

// Acceptance (V2): an Azure DevOps run starts from the host's commit, reads the branch's
// policies for the reviewer, and delivers exactly the approved bytes as a draft pull
// request on a new branch.
#[laravel::test(app = common::app_with_local_remotes)]
async fn an_azure_devops_run_delivers_a_draft_pull_request_with_the_approved_bytes(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head, web) = azure_devops::project(&organization, &mut scratch).await?;
    let http = azure_devops::fake(AzureDevops {
        head: head.clone(),
        ..AzureDevops::default()
    });
    let fixture = awaiting_approval_in(organization, project, org_rules()).await?;
    assert_eq!(fixture.run.base_commit.as_deref(), Some(head.as_str()));
    let rules = fixture
        .run
        .review
        .clone()
        .expect("a review")
        .0
        .branch_rules
        .expect("branch rules");
    assert!(rules.readable, "{:?}", rules.note);
    assert_eq!(rules.required_approvals, Some(2));
    assert_eq!(
        rules.required_checks,
        ["ci", "Comment requirements"],
        "disabled and optional policies don't count"
    );
    assert!(rules.code_owner_review, "required reviewers are Azure's code owners");

    let workflow = start_waiting(&app, &fixture).await;
    approve(&app, &fixture).await;
    common::to_its_end(&workflow)
        .await
        .assert_step_ran("deliver")
        .assert_completed();

    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);
    let delivery = run.delivery.clone().expect("a delivery record").0;
    assert_eq!(delivery.provider, Provider::AzureDevops);
    assert_eq!(delivery.commit, DELIVERED);
    assert_eq!(delivery.number, Some(PULL_REQUEST));
    assert_eq!(delivery.url, format!("{web}/pullrequest/{PULL_REQUEST}"));
    let branch = format!("refs/heads/tollgate/run-{}", run.id);
    http.assert_sent(|request| {
        let push = request.data();
        let change = &push["commits"][0]["changes"][0];
        request.url().contains("/pushes?")
            && push["refUpdates"][0]["name"] == json!(branch)
            && push["refUpdates"][0]["oldObjectId"] == json!(head)
            && change["changeType"] == json!("edit")
            && change["item"]["path"] == json!("/src/lib.rs")
            && change["newContent"]["contentType"] == json!("base64encoded")
            && change["newContent"]["content"]
                .as_str()
                .and_then(|content| STANDARD.decode(content).ok())
                .is_some_and(|bytes| bytes == FIXED)
    });
    http.assert_sent(|request| {
        request.url().contains("/pullrequests?")
            && request.data()["isDraft"] == json!(true)
            && request.data()["sourceRefName"] == json!(branch)
            && request.data()["targetRefName"] == json!("refs/heads/main")
    });
    http.assert_sent(|request| {
        request.url().contains(&format!("/commits/{DELIVERED}/statuses?"))
            && request.data()["state"] == json!("succeeded")
            && request.data()["context"]["name"] == json!("tollgate")
    });
    http.assert_not_sent(|request| request.method().as_str() == "POST" && request.url().contains("/refs?"));
    Ok(())
}

// Acceptance (V2): Azure DevOps creates the branch with the commit, so a commit whose
// bytes, files or parent differ from the approved change is deleted again, and no pull
// request is opened.
#[laravel::test(app = common::app_with_local_remotes)]
async fn an_azure_devops_commit_that_fails_the_check_is_removed(app: Application) -> laravel::Result<()> {
    let cases = [
        (
            AzureDevops {
                corrupt_blobs: true,
                ..AzureDevops::default()
            },
            "other than the approved content for src/lib.rs",
        ),
        (
            AzureDevops {
                extra_file: true,
                ..AzureDevops::default()
            },
            "2 changed files, but 1 were approved",
        ),
        (
            AzureDevops {
                wrong_parent: true,
                ..AzureDevops::default()
            },
            "not on the approved base",
        ),
    ];
    for (host, expected) in cases {
        let mut scratch = Scratch::new();
        let organization = Organization::factory().create().await?;
        let (project, head, _) = azure_devops::project(&organization, &mut scratch).await?;
        let http = azure_devops::fake(AzureDevops { head, ..host });
        let fixture = awaiting_approval_in(organization, project, org_rules()).await?;
        let workflow = start_waiting(&app, &fixture).await;
        approve(&app, &fixture).await;
        common::to_its_end(&workflow).await.assert_step_ran("deliver");

        let run = AgentRun::find_or_fail(fixture.run.id).await?;
        assert_eq!(run.status, RunStatus::Failed);
        let failure = run.failure.clone().unwrap_or_default();
        assert!(failure.contains(expected), "{expected}: {failure}");
        assert!(run.delivery.is_none());
        let branch = format!("refs/heads/tollgate/run-{}", run.id);
        http.assert_sent(|request| {
            request.url().contains("/refs?")
                && request.data()[0]["name"] == json!(branch)
                && request.data()[0]["oldObjectId"] == json!(DELIVERED)
                && request.data()[0]["newObjectId"] == json!(ZEROS)
        });
        http.assert_not_sent(|request| request.url().contains("/pullrequests"));
    }
    Ok(())
}

// Acceptance (V2): Azure DevOps's API can neither set a file's mode nor show it, so a
// change that adds, edits or makes an executable file is refused before anything is pushed.
#[laravel::test(app = common::app)]
async fn a_file_mode_azure_devops_cannot_push_is_refused_before_anything_is_sent(
    _app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head, _) = azure_devops::project(&organization, &mut scratch).await?;
    let http = azure_devops::fake(AzureDevops {
        head: head.clone(),
        ..AzureDevops::default()
    });
    let patched = scratch.keep(unique_dir("patched"));
    std::fs::create_dir_all(&patched)?;
    std::fs::write(patched.join("run.sh"), "#!/bin/sh\n")?;
    let entry = |kind: &str| StoredEntry {
        kind: kind.into(),
        digest: "d".repeat(64),
        size: 10,
    };
    let connection = Connection::for_organization(organization.id, Provider::AzureDevops).await?;
    let proposal = Proposal {
        run_id: 1,
        ready: false,
        base_commit: &head,
        title: "Add a script",
        body: "",
        onto: None,
    };
    for (kind, before, after) in [
        (StoredChangeKind::Added, None, "exec"),
        (StoredChangeKind::Modified, Some(entry("file")), "exec"),
        (StoredChangeKind::Modified, Some(entry("exec")), "exec"),
        (StoredChangeKind::Modified, Some(entry("exec")), "file"),
    ] {
        let change = StoredChange {
            path: "run.sh".into(),
            kind,
            before,
            after: Some(entry(after)),
        };
        let refused = code_host::deliver(&connection, &project, &proposal, &[change], &patched)
            .await
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("executable") && refused.contains("run.sh"),
            "{refused}"
        );
    }
    assert!(http.sent().is_empty(), "nothing reached the host");
    Ok(())
}

// Acceptance (V2): the merge check reads a completed pull request as merged, at its
// closing time, with the source commit it merged.
#[laravel::test(app = common::app)]
async fn an_azure_devops_pull_request_is_timed_to_its_merge(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head, _) = azure_devops::project(&organization, &mut scratch).await?;
    let _http = azure_devops::fake(AzureDevops {
        head,
        pull_request: Some(json!({
            "pullRequestId": PULL_REQUEST,
            "status": "completed",
            "closedDate": "2026-12-19T09:30:00Z",
            "lastMergeSourceCommit": { "commitId": DELIVERED.to_uppercase() },
        })),
        ..AzureDevops::default()
    });
    let run = delivered(&project).await?;

    let checked = merges::check().await?;
    assert_eq!((checked.merged, checked.closed), (1, 0), "{:?}", checked.failed);
    let outcome = AgentRun::find_or_fail(run.id).await?.outcome.expect("an outcome").0;
    assert_eq!(outcome.state, OutcomeState::Merged);
    assert_eq!(outcome.at.to_string(), "2026-12-19T09:30:00Z");
    assert_eq!(outcome.head.as_deref(), Some(DELIVERED), "merged as delivered");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_abandoned_azure_devops_pull_request_is_closed(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head, _) = azure_devops::project(&organization, &mut scratch).await?;
    let _http = azure_devops::fake(AzureDevops {
        head,
        pull_request: Some(json!({
            "pullRequestId": PULL_REQUEST,
            "status": "abandoned",
            "closedDate": "2026-12-19T10:00:00Z",
            "lastMergeSourceCommit": { "commitId": DELIVERED },
        })),
        ..AzureDevops::default()
    });
    let run = delivered(&project).await?;

    let checked = merges::check().await?;
    assert_eq!((checked.merged, checked.closed), (0, 1), "{:?}", checked.failed);
    let outcome = AgentRun::find_or_fail(run.id).await?.outcome.expect("an outcome").0;
    assert_eq!(outcome.state, OutcomeState::Closed);
    Ok(())
}

// Acceptance (V2): an Azure DevOps integration names its organization's address, and its
// token is sent as Basic credentials with an empty user name, to the API and to Git.
#[laravel::test(app = common::app)]
async fn an_azure_devops_integration_needs_its_organizations_address(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let organization_id = organization.id.to_string();
    let _http = client::fake()
        .with("dev.azure.com/contoso/*", json!({ "value": [] }))
        .prevent_stray_requests();
    let save = |url: &'static str| {
        app.post("/integrations").acting_as(&chief).form([
            ("organization_id", organization_id.as_str()),
            ("provider", "azure_devops"),
            ("url", url),
            ("token", azure_devops::TOKEN),
        ])
    };
    save("").await;
    save("https://dev.azure.com/").await;
    assert_eq!(
        Integration::query()
            .filter(Integration::organization_id.eq(organization.id))
            .count()
            .await?,
        0,
        "no organization in the address"
    );
    save("https://dev.azure.com/contoso").await.assert_redirect();
    let connection = Connection::for_organization(organization.id, Provider::AzureDevops).await?;
    assert_eq!(connection.api_url, "https://dev.azure.com/contoso");
    assert_eq!(
        connection.git_authorization().as_deref(),
        Some(azure_devops::authorization().as_str())
    );
    let project = create!(Project {
        organization_id: organization.id,
        name: "demo",
        code_host: CodeHost::AzureDevops,
        repo: "acme/demo",
        default_branch: "main",
        data_class: "internal",
        image: common::IMAGE,
        agent_command: vec!["true".to_string()],
    })
    .await?;
    assert_eq!(
        code_host::remote_url(&connection, &project),
        "https://dev.azure.com/contoso/acme/_git/demo"
    );
    Ok(())
}

async fn delivered(project: &Project) -> laravel::Result<AgentRun> {
    let organization = Organization::find_or_fail(project.organization_id).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let run = create!(AgentRun {
        project_id: project.id,
        requested_by_id: engineer.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Delivered,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        delivery: Some(Json(DeliveryRecord {
            ready: false,
            provider: Provider::AzureDevops,
            branch: "tollgate/run-1".into(),
            commit: DELIVERED.into(),
            url: "https://dev.azure.test/contoso/acme/_git/demo/pullrequest/12".into(),
            number: Some(PULL_REQUEST),
        })),
    })
    .await?;
    journal::record(&run, "delivered", json!({ "commit": DELIVERED })).await?;
    Ok(run)
}

async fn start_waiting(app: &Application, fixture: &AwaitingApproval) -> TestRun {
    let workflow = app
        .workflow(RunAgent {
            agent_run_id: fixture.run.id,
            mode: RunMode::Build,
            on_workers: false,
            on_own_computer: false,
        })
        .with_step("seal", ())
        .with_step("agent", true)
        .with_step("inspect", true)
        .with_step("verify", true)
        .with_step("candidate", fixture.candidate.clone())
        .await;
    workflow.assert_waiting_for(approval_token(fixture.run.id, &fixture.candidate));
    workflow
}

async fn approve(app: &Application, fixture: &AwaitingApproval) {
    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("code", fixture.code.as_str())])
        .await
        .assert_redirect();
}
