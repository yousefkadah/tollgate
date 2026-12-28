//! The live map shows where every run is now, and the loop its rules set. The run's page
//! draws one run with the rules it started under; the dashboard draws every run of the
//! person's own organizations beside the systems they connected.

mod common;

use app::actions::agents::Agent;
use app::actions::runs::RunDirs;
use app::actions::{journal, own_computer, rules};
use app::integrations::{DeliveryRecord, Outcome, OutcomeState};
use app::models::{
    AgentRun, ClaudeAccount, CodeHost, GuideSpec, Improvement, ImprovementKind, ImprovementState, Integration, JobKind,
    JobStatus, Organization, Project, Provider, ReviewDocument, ReviewerSpec, Role, RuleDocument, RuleStatus,
    RuleVersion, RunMode, RunStatus, SecuritySpec, User, WorkerJob,
};
use app::support::artifacts::StoredAudit;
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

use common::{Scratch, awaiting_approval_under, demo_repo, member, org_rules, project};

/// A run in `status` whose journal holds `events`, all passed.
async fn run(
    project: &Project,
    person: &User,
    title: &str,
    status: RunStatus,
    events: &[&str],
) -> laravel::Result<AgentRun> {
    let run = create!(AgentRun {
        project_id: project.id,
        requested_by_id: person.id,
        ticket: title,
        mode: RunMode::Build,
        status,
        rule_version_ids: Vec::<u64>::new(),
        agent: "claude-code",
        base_ref: "main",
    })
    .await?;
    for kind in events {
        journal::record(&run, kind, json!({ "passed": true })).await?;
    }
    Ok(run)
}

fn texts(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .expect("a list")
        .iter()
        .map(|item| item.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The title and place of every run on `person`'s map.
async fn placed(app: &Application, person: &User) -> Vec<(String, String)> {
    let page = app.get("/dashboard").acting_as(person).await;
    let page = page.assert_ok().assert_inertia();
    let said = |item: &Value, key: &str| item[key].as_str().unwrap_or_default().to_string();
    page.prop("map.runs")
        .and_then(Value::as_array)
        .expect("a list")
        .iter()
        .map(|item| (said(item, "title"), said(item, "at")))
        .collect()
}

#[laravel::test(app = common::app)]
async fn a_run_shows_the_loop_its_own_rules_set(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let change = awaiting_approval_under(
        &mut scratch,
        RuleDocument {
            protected: vec!["tests/**".into(), ".github/**".into(), "tests/**".into()],
            max_changed_files: Some(20),
            team_size: Some(2),
            review: Some(ReviewDocument {
                attempts: Some(2),
                reviewers: vec![ReviewerSpec {
                    name: "security".into(),
                    agent: "command".into(),
                    image: None,
                    command: vec!["true".into()],
                    on: None,
                    approvals: 1,
                    role: None,
                }],
                security: Some(SecuritySpec {
                    agent: "command".into(),
                    image: None,
                    command: vec!["true".into()],
                    approvals: 1,
                    role: None,
                }),
                guide: Some(GuideSpec {
                    agent: "command".into(),
                    image: None,
                    command: vec!["true".into()],
                }),
                ..ReviewDocument::default()
            }),
            ..org_rules()
        },
    )
    .await?;
    let path = format!("/runs/{}", change.run.id);

    let page = app.get(&path).acting_as(&change.engineer).await;
    let page = page.assert_ok().assert_inertia();
    assert_eq!(
        texts(page.prop("loopRules.protected")),
        ["tests/**", ".github/**", ".git/**", ".tollgate/**"],
        "the rules' own first, then what Tollgate always protects"
    );
    assert_eq!(texts(page.prop("loopRules.checks")), ["tests"]);
    assert_eq!(texts(page.prop("loopRules.reviewers")), ["security"]);
    assert_eq!(
        page.prop("loopRules.readers"),
        Some(&json!([
            { "does": "review", "name": "security", "agent": "command" },
            { "does": "security", "name": null, "agent": "command" },
            { "does": "guide", "name": null, "agent": "command" },
        ])),
        "everyone the rules have read a change, in the order they do"
    );
    page.equals("loopRules.max_changed_files", 20)
        .equals("loopRules.requester_may_approve", true)
        .equals("loopRules.attempts", 2)
        .equals("loopRules.team_size", 2)
        .equals("loopRules.test_writer", false)
        .equals("week", Value::Null);

    // New rules are for new runs. This one keeps the loop it started with.
    let mut version = RuleVersion::find_or_fail(change.run.rule_version_ids[0]).await?;
    let document = org_rules();
    update!(version {
        status: RuleStatus::Retired
    })
    .await?;
    create!(RuleVersion {
        rule_set_id: version.rule_set_id,
        number: 2,
        fingerprint: document.fingerprint(),
        document,
        status: RuleStatus::Active,
        proposed_by_id: version.proposed_by_id,
        approved_by_id: version.approved_by_id.unwrap(),
        activated_at: laravel::now(),
    })
    .await?;
    let page = app.get(&path).acting_as(&change.engineer).await;
    page.assert_inertia()
        .equals("loopRules.attempts", 2)
        .has_count("loopRules.protected", 4);
    Ok(())
}

// Acceptance (V42): the card of an agent says which files it may change, so the page is told
// every list of the rules that limits that, and whether there is one at all.
#[laravel::test(app = common::app)]
async fn a_run_shows_where_its_agents_may_write(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let repo = demo_repo(&mut scratch);
    let cases = [
        (None, Value::Null),
        // The whole project is no limit.
        (Some(vec!["**"]), json!([])),
        (Some(vec!["src/**", "docs/**"]), json!([["src/**", "docs/**"]])),
    ];
    for (writable, shown) in cases {
        let organization = Organization::factory().create().await?;
        let project = project(&organization, &repo, &["true"]).await?;
        let engineer = member(&organization, Role::Engineer).await?;
        let version = common::active_rules(
            &organization,
            RuleDocument {
                writable: writable.map(|paths| paths.into_iter().map(String::from).collect()),
                ..org_rules()
            },
        )
        .await?;
        let mut working = run(&project, &engineer, "At work", RunStatus::Running, &["sealed"]).await?;
        update!(working {
            rule_version_ids: Json(vec![version.id])
        })
        .await?;
        let page = app.get(format!("/runs/{}", working.id)).acting_as(&engineer).await;
        page.assert_ok()
            .assert_inertia()
            .equals("loopRules.writable", shown)
            .equals("loopRules.team_size", 4);
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_run_whose_rules_no_longer_read_still_opens(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let project = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let mut version = common::active_rules(&organization, org_rules()).await?;
    let mut stopped = run(&project, &engineer, "Stopped", RunStatus::Failed, &["sealed"]).await?;
    update!(stopped {
        rule_version_ids: Json(vec![version.id])
    })
    .await?;
    update!(version {
        fingerprint: "0".repeat(64)
    })
    .await?;
    assert!(rules::for_run(&stopped).await.is_err());

    let page = app.get(format!("/runs/{}", stopped.id)).acting_as(&engineer).await;
    page.assert_ok()
        .assert_inertia()
        .equals("loopRules", Value::Null)
        .equals("mayDecide", false);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_the_person_sees_how_much_of_their_week_their_run_may_use(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let project = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let colleague = member(&organization, Role::Engineer).await?;
    let mut own = run(&project, &engineer, "On my computer", RunStatus::Running, &["sealed"]).await?;
    update!(own {
        agent: "claude-code-local"
    })
    .await?;
    create!(ClaudeAccount {
        user_id: engineer.id,
        week_limit_percent: Some(80),
        week_used_percent: Some(35),
        week_resets_at: (laravel::now() + 3.days()).timestamp(),
    })
    .await?;

    let path = format!("/runs/{}", own.id);
    app.get(&path)
        .acting_as(&engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("week.used_percent", 35)
        .equals("week.limit_percent", 80);
    app.get(&path)
        .acting_as(&colleague)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("week", Value::Null);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_dashboard_places_every_run_where_it_is_now(app: Application) -> laravel::Result<()> {
    use RunStatus::*;

    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let mut hosted = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    update!(hosted {
        name: "api",
        code_host: CodeHost::Github,
        repo: "acme/api",
    })
    .await?;
    let in_folder = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let through = ["sealed", "agent.finished", "scope.checked", "verified"];
    let approved = [through.as_slice(), &["approved"]].concat();
    let delivered = [approved.as_slice(), &["delivered"]].concat();

    run(&hosted, &engineer, "Queued", Queued, &[]).await?;
    run(&hosted, &engineer, "At work", Running, &through[..1]).await?;
    run(&hosted, &engineer, "At the gate", Running, &through[..2]).await?;
    run(&hosted, &engineer, "In its checks", Running, &through[..3]).await?;
    run(&hosted, &engineer, "With its reviewers", Running, &through).await?;
    run(&hosted, &engineer, "Waits for a yes", AwaitingApproval, &through).await?;
    run(&hosted, &engineer, "On its way out", Approved, &approved).await?;
    // Ended: nobody waits for these, so they are on nobody's map.
    run(&hosted, &engineer, "Failed", Failed, &through[..1]).await?;
    run(&hosted, &engineer, "Sent back", SentBack, &through).await?;
    run(&in_folder, &engineer, "In a folder", Delivered, &delivered).await?;

    let request = |title: &'static str, state: Option<OutcomeState>, days: i64, audited: bool| {
        let (hosted, engineer, delivered) = (hosted.clone(), engineer.clone(), delivered.clone());
        async move {
            let mut run = run(&hosted, &engineer, title, Delivered, &delivered).await?;
            update!(run {
                delivery: Some(Json(DeliveryRecord {
                    ready: false,
                    provider: Provider::Github,
                    branch: "tollgate/run".into(),
                    commit: "a".repeat(40),
                    url: "https://github.test/acme/api/pull/3".into(),
                    number: Some(3),
                })),
                outcome: state.map(|state| {
                    Json(Outcome {
                        state,
                        at: (laravel::now() - days.days()).timestamp(),
                        head: None,
                    })
                }),
                audit: audited.then(|| {
                    Json(StoredAudit {
                        fate: "kept".into(),
                        files: Vec::new(),
                        branch: "main".into(),
                        tip: "b".repeat(40),
                        days_after_merge: 14,
                    })
                }),
            })
            .await
        }
    };
    request("Open for review", None, 0, false).await?;
    request("Merged", Some(OutcomeState::Merged), 3, false).await?;
    request("Closed", Some(OutcomeState::Closed), 3, false).await?;
    request("Merged and audited", Some(OutcomeState::Merged), 20, true).await?;
    request("Merged too long ago", Some(OutcomeState::Merged), 120, false).await?;

    let expected = [
        ("On its way out", "delivered"),
        ("Waits for a yes", "approved"),
        ("With its reviewers", "reviewers"),
        ("In its checks", "verified"),
        ("At the gate", "scope"),
        ("At work", "agent"),
        ("Queued", "sealed"),
        ("Open for review", "merged"),
        ("Merged", "audit"),
    ];
    assert_eq!(
        placed(&app, &engineer).await,
        expected.map(|(title, at)| (title.to_string(), at.to_string()))
    );

    let outsider = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    assert_eq!(placed(&app, &outsider).await, []);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_agent_that_nobody_has_open_is_not_at_work(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let project = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    run(&project, &engineer, "In a sandbox", RunStatus::Running, &["sealed"]).await?;
    let mut held = Vec::new();
    for title in ["Open", "Closed again", "Not opened"] {
        let mut own = run(&project, &engineer, title, RunStatus::Running, &["sealed"]).await?;
        update!(own {
            agent: Agent::OWN_COMPUTER
        })
        .await?;
        let opened = title != "Not opened";
        create!(WorkerJob {
            agent_run_id: own.id,
            organization_id: organization.id,
            kind: JobKind::Person,
            status: if opened { JobStatus::Claimed } else { JobStatus::Queued },
            claimed_at: opened.then(laravel::now),
        })
        .await?;
        if title == "Open" {
            std::fs::create_dir_all(scratch.keep(RunDirs::of(own.id).root))?;
            held.push(own_computer::hold(&own).await?.expect("nobody else has it"));
        }
    }

    let page = app.get("/dashboard").acting_as(&engineer).await;
    let page = page.assert_ok().assert_inertia();
    let expected = [
        ("Not opened", true),
        ("Closed again", true),
        ("Open", false),
        ("In a sandbox", false),
    ];
    for (place, (title, waits)) in expected.into_iter().enumerate() {
        page.equals(&format!("map.runs.{place}.title"), title)
            .equals(&format!("map.runs.{place}.unopened"), waits);
    }
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_dashboard_names_the_connected_systems_and_nothing_more(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let viewer = member(&organization, Role::Viewer).await?;
    let mut hosted = project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    update!(hosted {
        name: "api",
        code_host: CodeHost::Gitlab,
        repo: "acme/api",
    })
    .await?;
    project(&organization, &demo_repo(&mut scratch), &["true"]).await?;
    for provider in [Provider::Sentry, Provider::Gitlab, Provider::Bitbucket] {
        create!(Integration {
            organization_id: organization.id,
            provider,
            settings: json!({ "url": "https://tools.acme.test" }),
            token: "never_shown_to_anyone",
        })
        .await?;
    }
    for (title, state) in [
        ("Checkout fails", ImprovementState::Proposed),
        ("Dismissed", ImprovementState::Dismissed),
    ] {
        create!(Improvement {
            project_id: hosted.id,
            kind: ImprovementKind::Test,
            provider: Provider::Sentry,
            external_id: title,
            reference: title,
            url: "",
            title,
            task: "The task.",
            hidden: Vec::<String>::new(),
            digest: "0".repeat(64),
            state,
        })
        .await?;
    }
    run(&hosted, &viewer, "First", RunStatus::Failed, &[]).await?;
    let mut last = run(&hosted, &viewer, "Last", RunStatus::Failed, &[]).await?;
    update!(last { agent: "codex" }).await?;

    let page = app.get("/dashboard").acting_as(&viewer).await;
    let page = page.assert_ok();
    page.assert_dont_see("never_shown_to_anyone")
        .assert_dont_see("tools.acme.test");
    let page = page.assert_inertia();
    assert_eq!(
        texts(page.prop("map.sources")),
        ["gitlab", "sentry"],
        "Bitbucket hosts code and brings no work"
    );
    assert_eq!(texts(page.prop("map.hosts")), ["gitlab", "local"]);
    assert_eq!(texts(page.prop("map.agents")), ["codex", "claude-code"], "latest first");
    page.equals("map.proposals", 1);

    let outsider = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    app.get("/dashboard")
        .acting_as(&outsider)
        .await
        .assert_inertia()
        .has_count("map.sources", 0)
        .has_count("map.hosts", 0)
        .has_count("map.agents", 0)
        .equals("map.proposals", 0);
    Ok(())
}
