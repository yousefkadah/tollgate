//! Delivery to Bitbucket Cloud: a run seals the host's commit, the approved change is
//! uploaded as one commit on a new branch, checked against the host's own view of it,
//! and opened as a draft pull request. A commit that fails the check is removed again.

mod common;

use app::actions::journal;
use app::actions::merges;
use app::actions::runs::approval_token;
use app::integrations::code_host::{self, Proposal};
use app::integrations::{Connection, DeliveryRecord, OutcomeState};
use app::models::{AgentRun, CodeHost, Integration, Organization, Project, Provider, Role, RunMode, RunStatus};
use app::support::artifacts::{StoredChange, StoredChangeKind, StoredEntry};
use app::workflows::RunAgent;
use laravel::db::Json;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::TestRun;
use laravel::testing::prelude::*;

use common::bitbucket::{self, Bitbucket, DELIVERED, PULL_REQUEST, PULL_URL};
use common::{AwaitingApproval, Scratch, awaiting_approval_in, member, org_rules, unique_dir};

const FIXED: &[u8] = b"pub fn add(a: i32, b: i32) -> i32 { a + b }\n";

// Acceptance (V2): a Bitbucket run starts from the host's commit, reads the branch's
// restrictions for the reviewer, and delivers exactly the approved bytes as a draft pull
// request on a new branch.
#[laravel::test(app = common::app_with_local_remotes)]
async fn a_bitbucket_run_delivers_a_draft_pull_request_with_the_approved_bytes(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = bitbucket::project(&organization, &mut scratch).await?;
    let http = bitbucket::fake(Bitbucket {
        head: head.clone(),
        ..Bitbucket::default()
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
    assert_eq!(rules.required_approvals, Some(2), "release/* doesn't cover main");
    assert_eq!(
        rules.required_checks,
        ["1 passing build", "tasks to be completed"],
        "push rules aren't merge checks"
    );
    assert!(
        rules.note.as_deref().unwrap_or_default().contains("branch type"),
        "{:?}",
        rules.note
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
    assert_eq!(delivery.provider, Provider::Bitbucket);
    assert_eq!(delivery.branch, format!("tollgate-run-{}", run.id));
    assert_eq!(delivery.commit, DELIVERED);
    assert_eq!(delivery.number, Some(PULL_REQUEST));
    assert_eq!(delivery.url, PULL_URL);
    http.assert_sent(|request| {
        let body = request.body();
        request.url().ends_with("/src")
            && contains(body, b"name=\"/src/lib.rs\"; filename=\"lib.rs\"")
            && contains(body, FIXED)
            && !contains(body, b"x-attributes")
    });
    http.assert_sent(|request| {
        request.url().ends_with("/pullrequests")
            && request.data()["draft"] == json!(true)
            && request.data()["source"]["branch"]["name"] == json!(delivery.branch)
            && request.data()["destination"]["branch"]["name"] == json!("main")
    });
    http.assert_sent(|request| {
        request.url().ends_with(&format!("/commit/{DELIVERED}/statuses/build"))
            && request.data()["state"] == json!("SUCCESSFUL")
            && request.data()["key"] == json!("tollgate")
    });
    http.assert_not_sent(|request| request.method().as_str() == "DELETE");
    Ok(())
}

// Acceptance (V2): Bitbucket creates the branch with the commit, so a commit whose bytes,
// files, parent or modes differ from the approved change is deleted again, and no pull
// request is opened.
#[laravel::test(app = common::app_with_local_remotes)]
async fn a_bitbucket_commit_that_fails_the_check_is_removed(app: Application) -> laravel::Result<()> {
    let cases = [
        (
            Bitbucket {
                corrupt_blobs: true,
                ..Bitbucket::default()
            },
            "other than the approved content for src/lib.rs",
        ),
        (
            Bitbucket {
                extra_file: true,
                ..Bitbucket::default()
            },
            "2 changed files, but 1 were approved",
        ),
        (
            Bitbucket {
                wrong_parent: true,
                ..Bitbucket::default()
            },
            "not on the approved base",
        ),
    ];
    for (host, expected) in cases {
        let mut scratch = Scratch::new();
        let organization = Organization::factory().create().await?;
        let (project, head) = bitbucket::project(&organization, &mut scratch).await?;
        let http = bitbucket::fake(Bitbucket { head, ..host });
        let fixture = awaiting_approval_in(organization, project, org_rules()).await?;
        let workflow = start_waiting(&app, &fixture).await;
        approve(&app, &fixture).await;
        common::to_its_end(&workflow).await.assert_step_ran("deliver");

        let run = AgentRun::find_or_fail(fixture.run.id).await?;
        assert_eq!(run.status, RunStatus::Failed);
        let failure = run.failure.clone().unwrap_or_default();
        assert!(failure.contains(expected), "{expected}: {failure}");
        assert!(run.delivery.is_none());
        let branch = format!("/refs/branches/tollgate-run-{}", run.id);
        http.assert_sent(|request| request.method().as_str() == "DELETE" && request.url().ends_with(&branch));
        http.assert_not_sent(|request| request.url().contains("/pullrequests"));
    }
    Ok(())
}

// Acceptance (V2): an executable file is uploaded as one, and a host that stores it as a
// regular file fails the check, whichever form its diffstat gives attributes in.
#[laravel::test(app = common::app)]
async fn an_executable_file_keeps_its_mode_or_is_removed(_app: Application) -> laravel::Result<()> {
    for (drop_attributes, attributes_as_list) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut scratch = Scratch::new();
        let organization = Organization::factory().create().await?;
        let (project, head) = bitbucket::project(&organization, &mut scratch).await?;
        let http = bitbucket::fake(Bitbucket {
            head: head.clone(),
            drop_attributes,
            attributes_as_list,
            ..Bitbucket::default()
        });
        let patched = scratch.keep(unique_dir("patched"));
        std::fs::create_dir_all(patched.join("bin"))?;
        std::fs::write(patched.join("bin/run.sh"), "#!/bin/sh\n")?;
        let change = StoredChange {
            path: "bin/run.sh".into(),
            kind: StoredChangeKind::Modified,
            before: Some(entry("file")),
            after: Some(entry("exec")),
        };
        let connection = Connection::for_organization(organization.id, Provider::Bitbucket).await?;
        let proposal = Proposal {
            run_id: 3,
            ready: false,
            base_commit: &head,
            title: "Make the script executable",
            body: "",
            onto: None,
        };
        let delivered = code_host::deliver(&connection, &project, &proposal, &[change], &patched).await;
        http.assert_sent(|request| {
            request.url().ends_with("/src")
                && contains(
                    request.body(),
                    b"name=\"/bin/run.sh\"; filename=\"run.sh\"; x-attributes=\"executable\"",
                )
        });
        if drop_attributes {
            let failure = delivered.unwrap_err().to_string();
            assert!(failure.contains("bin/run.sh") && failure.contains("mode"), "{failure}");
            http.assert_sent(|request| request.method().as_str() == "DELETE");
        } else {
            assert_eq!(delivered?.commit, DELIVERED);
        }
    }
    Ok(())
}

// Acceptance (V2): a path Bitbucket's upload can't name exactly is refused before
// anything is sent.
#[laravel::test(app = common::app)]
async fn a_path_the_upload_cannot_name_is_refused_before_anything_is_sent(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = bitbucket::project(&organization, &mut scratch).await?;
    let http = bitbucket::fake(Bitbucket {
        head: head.clone(),
        ..Bitbucket::default()
    });
    let patched = scratch.keep(unique_dir("patched"));
    std::fs::create_dir_all(&patched)?;
    let connection = Connection::for_organization(organization.id, Provider::Bitbucket).await?;
    let proposal = Proposal {
        run_id: 4,
        ready: false,
        base_commit: &head,
        title: "Odd names",
        body: "",
        onto: None,
    };
    for path in ["say \"hi\".txt", "back\\slash.txt", "line\nbreak.txt", "tab\there.txt"] {
        std::fs::write(patched.join(path), "x")?;
        let change = StoredChange {
            path: path.into(),
            kind: StoredChangeKind::Added,
            before: None,
            after: Some(entry("file")),
        };
        let refused = code_host::deliver(&connection, &project, &proposal, &[change], &patched)
            .await
            .map(|_| ())
            .unwrap_err()
            .to_string();
        assert!(refused.contains("Bitbucket"), "{path:?}: {refused}");
    }
    assert!(http.sent().is_empty(), "nothing reached the host");
    Ok(())
}

// Acceptance (V2): the merge check reads a merged pull request at its closing time, and
// resolves the short commit hash Bitbucket may report to the full one.
#[laravel::test(app = common::app)]
async fn a_bitbucket_pull_request_is_timed_to_its_merge(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let (project, head) = bitbucket::project(&organization, &mut scratch).await?;
    let _http = bitbucket::fake(Bitbucket {
        head,
        pull_request: Some(json!({
            "id": PULL_REQUEST,
            "state": "MERGED",
            "closed_on": "2026-12-19T09:30:00.123456+00:00",
            "updated_on": "2026-12-19T11:00:00+00:00",
            "source": { "commit": { "hash": &DELIVERED[..12] } },
        })),
        ..Bitbucket::default()
    });
    let run = delivered(&project).await?;

    let checked = merges::check().await?;
    assert_eq!((checked.merged, checked.closed), (1, 0), "{:?}", checked.failed);
    let outcome = AgentRun::find_or_fail(run.id).await?.outcome.expect("an outcome").0;
    assert_eq!(outcome.state, OutcomeState::Merged);
    assert_eq!(outcome.at.to_string(), "2026-12-19T09:30:00.123456Z");
    assert_eq!(outcome.head.as_deref(), Some(DELIVERED), "merged as delivered");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_declined_bitbucket_pull_request_is_closed(_app: Application) -> laravel::Result<()> {
    for state in ["DECLINED", "SUPERSEDED"] {
        let mut scratch = Scratch::new();
        let organization = Organization::factory().create().await?;
        let (project, head) = bitbucket::project(&organization, &mut scratch).await?;
        let _http = bitbucket::fake(Bitbucket {
            head,
            pull_request: Some(json!({
                "id": PULL_REQUEST,
                "state": state,
                "closed_on": "2026-12-19T10:00:00+00:00",
                "source": { "commit": { "hash": DELIVERED } },
            })),
            ..Bitbucket::default()
        });
        let run = delivered(&project).await?;

        let checked = merges::check().await?;
        assert_eq!(
            (checked.merged, checked.closed),
            (0, 1),
            "{state}: {:?}",
            checked.failed
        );
        let outcome = AgentRun::find_or_fail(run.id).await?.outcome.expect("an outcome").0;
        assert_eq!(outcome.state, OutcomeState::Closed);
    }
    Ok(())
}

// Acceptance (V2): a Bitbucket integration is Bitbucket Cloud's, and its token is sent as
// a bearer token to the API and with Bitbucket's token user name to Git.
#[laravel::test(app = common::app)]
async fn a_bitbucket_integration_is_bitbucket_clouds(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let organization_id = organization.id.to_string();
    let _http = client::fake()
        .with("api.bitbucket.org/2.0/*", json!({ "values": [] }))
        .prevent_stray_requests();
    let save = |url: &'static str| {
        app.post("/integrations").acting_as(&chief).form([
            ("organization_id", organization_id.as_str()),
            ("provider", "bitbucket"),
            ("organization", "acme"),
            ("url", url),
            ("token", bitbucket::TOKEN),
        ])
    };
    save("https://bitbucket.example.com").await;
    assert_eq!(
        Integration::query()
            .filter(Integration::organization_id.eq(organization.id))
            .count()
            .await?,
        0,
        "Bitbucket Data Center has another API"
    );
    save("").await.assert_redirect();
    let connection = Connection::for_organization(organization.id, Provider::Bitbucket).await?;
    assert_eq!(connection.api_url, "https://api.bitbucket.org/2.0");
    let expected = format!(
        "Basic {}",
        base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            format!("x-token-auth:{}", bitbucket::TOKEN)
        )
    );
    assert_eq!(connection.git_authorization(), Some(expected));
    let project = create!(Project {
        organization_id: organization.id,
        name: "demo",
        code_host: CodeHost::Bitbucket,
        repo: "acme/demo",
        default_branch: "main",
        data_class: "internal",
        image: common::IMAGE,
        agent_command: vec!["true".to_string()],
    })
    .await?;
    assert_eq!(
        code_host::remote_url(&connection, &project),
        "https://bitbucket.org/acme/demo.git"
    );
    Ok(())
}

fn entry(kind: &str) -> StoredEntry {
    StoredEntry {
        kind: kind.into(),
        digest: "d".repeat(64),
        size: 10,
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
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
            provider: Provider::Bitbucket,
            branch: "tollgate-run-1".into(),
            commit: DELIVERED.into(),
            url: PULL_URL.into(),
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
