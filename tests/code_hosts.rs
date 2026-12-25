mod common;

use app::actions::runs::{RunDirs, approval_token};
use app::integrations::code_host::{self, Proposal};
use app::integrations::{Connection, DeliveryRecord};
use app::models::{AgentRun, Organization, Project, Provider, RunEvent, RunMode, RunStatus};
use app::support::artifacts::{StoredChange, StoredChangeKind, StoredEntry};
use app::workflows::RunAgent;
use laravel::http::client::{self, Request};
use laravel::model::create;
use laravel::testing::TestRun;
use laravel::testing::prelude::*;
use serde_json::Value;
use tollgate_core::hash::{git_blob_id, sha256};

use common::github::{self, DELIVERED, Github, PULL_URL, TOKEN};
use common::{
    AwaitingApproval, Scratch, awaiting_approval_in, github_project, gitlab, gitlab_project, org_rules, unique_dir,
};

const FIXED: &[u8] = b"pub fn add(a: i32, b: i32) -> i32 { a + b }\n";

#[laravel::test(app = common::app_with_local_remotes)]
async fn a_github_run_seals_the_hosts_commit_and_delivers_a_draft_pull_request(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = github_project(&organization, &mut scratch).await?;
    let http = github::fake(Github {
        head: head.clone(),
        ..Github::default()
    });
    let fixture = awaiting_approval_in(organization, project, org_rules()).await?;

    assert_eq!(fixture.run.base_commit.as_deref(), Some(head.as_str()));
    assert!(
        !RunDirs::of(fixture.run.id).root.join("origin.git").exists(),
        "the fetched repository is removed"
    );
    let review = fixture.run.review.clone().expect("a review").0;
    assert_eq!(review.codeowners.as_deref(), Some(".github/CODEOWNERS"));
    assert_eq!(review.owners.len(), 1);
    assert_eq!(review.owners[0].path, "src/lib.rs");
    assert_eq!(review.owners[0].owners, vec!["@acme/core".to_string()]);
    let rules = review.branch_rules.expect("branch rules");
    assert!(rules.readable);
    assert_eq!(rules.required_approvals, Some(2));
    assert!(rules.code_owner_review);
    assert_eq!(rules.required_checks, vec!["ci".to_string()]);

    let workflow = start_waiting(&app, &fixture).await;
    approve(&app, &fixture).await;
    common::to_its_end(&workflow)
        .await
        .assert_step_ran("deliver")
        .assert_completed();

    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);
    let delivery = run.delivery.clone().expect("a delivery record").0;
    assert_eq!(delivery.url, PULL_URL);
    assert_eq!(delivery.commit, DELIVERED);
    assert_eq!(delivery.branch, format!("tollgate/run-{}", run.id));

    let blob = git_blob_id(FIXED);
    http.assert_sent(|request| {
        request.url().ends_with("/git/trees")
            && request.data()["tree"]
                == json!([{ "path": "src/lib.rs", "mode": "100644", "type": "blob", "sha": blob }])
    });
    http.assert_sent(|request| request.url().ends_with("/git/commits") && request.data()["parents"] == json!([head]));
    http.assert_sent(|request| {
        request.url().ends_with("/git/refs")
            && request.data() == json!({ "ref": format!("refs/heads/tollgate/run-{}", run.id), "sha": DELIVERED })
    });
    http.assert_sent(|request| {
        request.url().ends_with("/pulls")
            && request.data()["draft"] == json!(true)
            && request.data()["base"] == json!("main")
    });
    http.assert_sent(|request| request.url().ends_with(&format!("/statuses/{DELIVERED}")));
    http.assert_not_sent(|request| !request.has_header("authorization", &format!("Bearer {TOKEN}")));

    let kinds: Vec<String> = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id))
        .order_by(RunEvent::seq.asc())
        .pluck(RunEvent::kind)
        .await?;
    assert!(
        kinds.ends_with(&["delivered", "evidence.issued"].map(String::from)),
        "{kinds:?}"
    );
    Ok(())
}

#[laravel::test(app = common::app_with_local_remotes)]
async fn a_gitlab_run_delivers_a_draft_merge_request_with_the_approved_bytes(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = gitlab_project(&organization, &mut scratch).await?;
    let http = gitlab::fake(head.clone(), false);
    let fixture = awaiting_approval_in(organization, project, org_rules()).await?;
    assert_eq!(fixture.run.base_commit.as_deref(), Some(head.as_str()));
    let review = fixture.run.review.clone().expect("a review").0;
    assert!(
        review
            .branch_rules
            .is_some_and(|rules| rules.readable && rules.code_owner_review)
    );

    let workflow = start_waiting(&app, &fixture).await;
    approve(&app, &fixture).await;
    common::to_its_end(&workflow)
        .await
        .assert_step_ran("deliver")
        .assert_completed();

    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);
    let delivery = run.delivery.clone().expect("a delivery record").0;
    assert_eq!(delivery.url, gitlab::MERGE_REQUEST_URL);
    assert_eq!(delivery.commit, gitlab::DELIVERED);
    http.assert_sent(|request| {
        request.url().ends_with("/repository/commits")
            && request.data()["start_sha"] == json!(head)
            && request.data()["actions"][0]["action"] == json!("update")
            && request.data()["actions"][0]["file_path"] == json!("src/lib.rs")
    });
    http.assert_sent(|request| {
        request.url().ends_with("/merge_requests")
            && request.data()["title"]
                .as_str()
                .is_some_and(|title| title.starts_with("Draft: "))
    });
    Ok(())
}

#[laravel::test(app = common::app_with_local_remotes)]
async fn a_gitlab_commit_that_fails_the_check_is_removed(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = gitlab_project(&organization, &mut scratch).await?;
    let http = gitlab::fake(head, true);
    let fixture = awaiting_approval_in(organization, project, org_rules()).await?;
    let workflow = start_waiting(&app, &fixture).await;
    approve(&app, &fixture).await;
    common::to_its_end(&workflow).await.assert_step_ran("deliver");

    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Failed);
    http.assert_sent(|request| {
        request.method().as_str() == "DELETE"
            && request
                .url()
                .ends_with(&format!("/repository/branches/tollgate%2Frun-{}", run.id))
    });
    http.assert_not_sent(|request| request.url().ends_with("/merge_requests"));
    Ok(())
}

#[laravel::test(app = common::app_with_local_remotes)]
async fn delivery_stops_before_any_branch_exists_when_the_host_stores_other_bytes(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = github_project(&organization, &mut scratch).await?;
    let http = github::fake(Github {
        head,
        corrupt_blobs: true,
        ..Github::default()
    });
    let fixture = awaiting_approval_in(organization, project, org_rules()).await?;
    let workflow = start_waiting(&app, &fixture).await;
    approve(&app, &fixture).await;
    common::to_its_end(&workflow).await.assert_step_ran("deliver");

    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Failed);
    assert!(
        run.failure
            .as_deref()
            .unwrap_or_default()
            .contains("other than the approved content"),
        "{:?}",
        run.failure
    );
    assert!(run.delivery.is_none());
    http.assert_not_sent(|request| request.url().ends_with("/git/refs") || request.url().ends_with("/pulls"));
    Ok(())
}

#[laravel::test(app = common::app_with_local_remotes)]
async fn delivery_stops_when_the_host_reports_a_file_no_one_approved(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = github_project(&organization, &mut scratch).await?;
    let http = github::fake(Github {
        head,
        extra_file: true,
        ..Github::default()
    });
    let fixture = awaiting_approval_in(organization, project, org_rules()).await?;
    let workflow = start_waiting(&app, &fixture).await;
    approve(&app, &fixture).await;
    common::to_its_end(&workflow).await.assert_step_ran("deliver");

    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Failed);
    assert!(
        run.failure
            .as_deref()
            .unwrap_or_default()
            .contains("2 changed files, but 1 were approved"),
        "{:?}",
        run.failure
    );
    http.assert_not_sent(|request| request.url().ends_with("/git/refs") || request.url().ends_with("/pulls"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_github_app_signs_in_with_a_short_lived_installation_token(_app: Application) -> laravel::Result<()> {
    use app::integrations::{Connection, code_host};
    use app::models::{Integration, Project, Provider};
    use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der};
    use aws_lc_rs::rsa::KeySize;
    use aws_lc_rs::signature::RsaKeyPair;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use laravel::http::client;

    let organization = Organization::factory().create().await?;
    let key = RsaKeyPair::generate(KeySize::Rsa2048).unwrap();
    let der: Pkcs8V1Der = key.as_der().unwrap();
    let pem = format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        STANDARD.encode(der.as_ref())
    );
    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({ "api_url": github::API, "app_id": "12345", "installation_id": "99" }),
        token: pem.clone(),
    })
    .await?;
    let http = client::fake()
        .with(
            "api.github.test/app/installations/99/access_tokens",
            json!({ "token": "ghs_installation" }),
        )
        .with(
            "api.github.test/repos/acme/demo/commits/main",
            json!({ "sha": "a".repeat(40) }),
        )
        .prevent_stray_requests();

    let connection = Connection::for_organization(organization.id, Provider::Github).await?;
    let project = Project::factory().create().await?;
    let project = Project {
        repo: "acme/demo".into(),
        ..project
    };
    assert_eq!(code_host::resolve(&connection, &project, "main").await?, "a".repeat(40));

    http.assert_sent(|request| {
        request.url().ends_with("/app/installations/99/access_tokens")
            && request
                .header("authorization")
                .is_some_and(|value| value.starts_with("Bearer ey"))
    });
    http.assert_sent(|request| {
        request.url().ends_with("/commits/main") && request.has_header("authorization", "Bearer ghs_installation")
    });
    http.assert_not_sent(|request| String::from_utf8_lossy(request.body()).contains("PRIVATE KEY"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn by_default_git_fetches_over_https_only(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = github_project(&organization, &mut scratch).await?;
    let _http = github::fake(Github {
        head,
        ..Github::default()
    });
    let error = match awaiting_approval_in(organization, project, org_rules()).await {
        Ok(_) => panic!("a file:// remote was fetched"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("Git could not fetch from the code host"), "{error}");
    Ok(())
}

/// Delivers a change that moves `src/lib.rs` to `src`, a file in place of its folder.
async fn deliver_a_move(
    scratch: &mut Scratch,
    connection: &Connection,
    project: &Project,
    head: &str,
) -> laravel::Result<DeliveryRecord> {
    let patched = scratch.keep(unique_dir("patched"));
    std::fs::create_dir_all(&patched)?;
    std::fs::write(patched.join("src"), FIXED)?;
    let entry = Some(StoredEntry {
        kind: "file".into(),
        digest: sha256(FIXED).to_hex(),
        size: FIXED.len() as u64,
    });
    let changes = [
        StoredChange {
            path: "src".into(),
            kind: StoredChangeKind::Added,
            before: None,
            after: entry.clone(),
        },
        StoredChange {
            path: "src/lib.rs".into(),
            kind: StoredChangeKind::Deleted,
            before: entry,
            after: None,
        },
    ];
    let proposal = Proposal {
        run_id: 1,
        base_commit: head,
        title: "Move it",
        body: "",
        ready: true,
        onto: None,
    };
    code_host::deliver(connection, project, &proposal, &changes, &patched).await
}

// Hosts list a file that moved once, under its new name, with the old one beside it. Both paths
// were approved, so both have to be there.
#[laravel::test(app = common::app_with_local_remotes)]
async fn a_file_that_moved_is_delivered_to_github(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = github_project(&organization, &mut scratch).await?;
    let connection = Connection::for_organization(organization.id, Provider::Github).await?;
    let http = github::fake(Github {
        head: head.clone(),
        moved: Some(("src/lib.rs", "src")),
        ..Github::default()
    });
    let delivery = deliver_a_move(&mut scratch, &connection, &project, &head).await?;
    assert_eq!(delivery.commit, DELIVERED);
    drop(http);

    // A move of a file no one approved is still not the approved change.
    let _http = github::fake(Github {
        head: head.clone(),
        moved: Some(("README.md", "src")),
        ..Github::default()
    });
    let refused = deliver_a_move(&mut scratch, &connection, &project, &head).await;
    assert!(refused.unwrap_err().to_string().contains("src/lib.rs"));
    Ok(())
}

// GitLab also carries out a commit's actions one by one, and refuses to delete a file whose
// folder a file replaced before.
#[laravel::test(app = common::app_with_local_remotes)]
async fn a_file_that_took_its_folders_place_is_delivered_to_gitlab(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = gitlab_project(&organization, &mut scratch).await?;
    let connection = Connection::for_organization(organization.id, Provider::Gitlab).await?;
    let _http = client::fake()
        .with("gitlab.test/api/v4/*", |request: &Request| {
            let path = request.url().split('?').next().unwrap();
            let ok = |value: Value| client::response().json(value);
            match (request.method().as_str(), path.rsplit('/').next().unwrap()) {
                ("POST", "commits") if request.data()["actions"][0]["action"] == "delete" => {
                    ok(json!({ "id": gitlab::DELIVERED }))
                }
                ("POST", "commits") => client::response()
                    .status(400)
                    .json(json!({ "message": "A file with this name doesn't exist" })),
                ("GET", "compare") => ok(json!({ "diffs": [
                    { "old_path": "src/lib.rs", "new_path": "src", "renamed_file": true, "deleted_file": false },
                ] })),
                ("GET", "src") => ok(json!({ "blob_id": git_blob_id(FIXED) })),
                ("POST", "merge_requests") => ok(json!({ "web_url": gitlab::MERGE_REQUEST_URL, "iid": 9 })),
                _ => client::response().status(404),
            }
        })
        .prevent_stray_requests();
    let delivery = deliver_a_move(&mut scratch, &connection, &project, &head).await?;
    assert_eq!(delivery.url, gitlab::MERGE_REQUEST_URL);
    Ok(())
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

#[laravel::test(app = common::app_with_local_remotes)]
async fn a_private_repository_on_githubs_free_plan_has_no_branch_rules_to_read() -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, _) = github_project(&organization, &mut scratch).await?;
    let connection = Connection::for_organization(organization.id, Provider::Github).await?;
    for (refusal, readable, note) in [
        (
            "Upgrade to GitHub Pro or make this repository public to enable this feature.",
            true,
            "GitHub has branch rules for private repositories only on a paid plan",
        ),
        (
            "Resource not accessible by integration",
            false,
            "GitHub returned HTTP 403",
        ),
    ] {
        let _http = github::fake(Github {
            rules_refusal: Some(refusal),
            ..Github::default()
        });
        let rules = code_host::branch_rules(&connection, &project).await?;
        assert_eq!(
            (rules.readable, rules.note.as_deref()),
            (readable, Some(note)),
            "{refusal}"
        );
        assert_eq!(rules.required_approvals, None);
    }
    Ok(())
}
