//! AI reviewers on real runs: each reads the verified change in a sandbox, and what it
//! finds, or its failure to give a verdict, only ever adds to what the change needs.

mod common;

use std::path::Path;

use app::actions::runs::{self, RunDirs, approval_token};
use app::actions::{budgets, reviewers};
use app::models::{
    AgentRun, Approval, Budget, GatewayRequest, GuideSpec, ModelProvider, ModelRoute, Organization, ReviewDocument,
    ReviewerRun, ReviewerSpec, Role, RuleDocument, RunEvent, RunMode, RunStatus, User,
};
use app::workflows::RunAgent;
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tollgate_core::hash::sha256;

use common::{AwaitingApproval, Scratch, docker_ready, member, org_rules, project, verified_under};

/// A reviewer that runs `script` with `sh` in the test image.
fn reviewer(name: &str, script: &str) -> ReviewerSpec {
    ReviewerSpec {
        name: name.into(),
        agent: "command".into(),
        image: None,
        command: vec!["sh".into(), "-c".into(), script.into()],
        on: None,
        approvals: 1,
        role: None,
    }
}

fn rules(reviewers: Vec<ReviewerSpec>) -> RuleDocument {
    RuleDocument {
        review: Some(ReviewDocument {
            reviewers,
            ..ReviewDocument::default()
        }),
        ..org_rules()
    }
}

/// Reads the change it was given and finds one high problem, but only if the tree it
/// reads has the change applied and its task holds the patch and the answer format.
/// Then it tries to undo the change.
const READS_THE_CHANGE: &str = r#"
grep -q 'a + b' src/lib.rs || { echo 'the change is not applied'; exit 0; }
case "$TOLLGATE_TICKET" in *'+pub fn add(a: i32, b: i32) -> i32 { a + b }'*) ;; *) echo 'no patch'; exit 0;; esac
case "$TOLLGATE_TICKET" in *'Fix add'*'{"findings": []}'*) ;; *) echo 'no ticket or format'; exit 0;; esac
echo 'pub fn add() {}' > src/lib.rs
printf '%s\n' 'I read src/lib.rs.' '{"findings": [{"severity": "high", "path": "src/lib.rs", "line": 1, "message": "add overflows on large inputs."}]}'
"#;

/// The run's workflow, waiting for approval, as the runner would have left it.
macro_rules! waiting {
    ($app:expr, $fixture:expr) => {{
        let workflow = $app
            .workflow(RunAgent {
                agent_run_id: $fixture.run.id,
                mode: RunMode::Build,
                on_workers: false,
                on_own_computer: false,
            })
            .with_step("seal", ())
            .with_step("agent", true)
            .with_step("inspect", true)
            .with_step("verify", true)
            .with_step("review", true)
            .with_step("candidate", $fixture.candidate.clone())
            .await;
        workflow.assert_waiting_for(&approval_token($fixture.run.id, &$fixture.candidate));
        workflow
    }};
}

async fn approve(app: &Application, fixture: &AwaitingApproval, user: &User) -> TestResponse {
    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(user)
        .form([("code", fixture.code.as_str())])
        .await
}

async fn reviewer_run(run: &AgentRun, name: &str) -> laravel::Result<ReviewerRun> {
    Ok(
        ReviewerRun::first_where(ReviewerRun::agent_run_id.eq(run.id) & ReviewerRun::name.eq(name))
            .await?
            .expect("the reviewer ran"),
    )
}

/// What the run page says is still needed: (approvals, have, role) for each requirement.
fn still_needed(page: &Value) -> Vec<(u64, u64, Option<String>)> {
    page.as_array()
        .unwrap()
        .iter()
        .map(|s| {
            (
                s["approvals"].as_u64().unwrap(),
                s["have"].as_u64().unwrap(),
                s["role"].as_str().map(String::from),
            )
        })
        .collect()
}

// A reviewer reads the change it is given: the patched tree, the ticket and the patch.
// Its high finding raises the score and brings on its rule's requirement, so the change
// waits for a chief engineer. Nothing the reviewer changed is kept, and the page and the
// evidence show what it found.
#[laravel::test(app = common::app)]
async fn a_reviewer_reads_the_verified_change_and_its_findings_add_to_what_it_needs(
    app: Application,
) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let security = ReviewerSpec {
        role: Some(Role::ChiefEngineer),
        ..reviewer("security", READS_THE_CHANGE)
    };
    let verified = verified_under(&mut scratch, rules(vec![security])).await?;
    let patch_hash = verified.run.patch_hash.clone();
    assert!(reviewers::review(verified.run.id).await?);
    let fixture = verified.propose().await?;
    assert_eq!(fixture.run.patch_hash, patch_hash, "nothing the reviewer wrote is kept");

    let ran = reviewer_run(&fixture.run, "security").await?;
    assert_eq!(ran.failure, None, "{:?}", ran.answer);
    assert_eq!(ran.sandbox.as_deref(), Some("docker"));
    assert!(ran.settled_at.is_some() && ran.finished_at.is_some());
    let reviewed = RunEvent::first_where(RunEvent::agent_run_id.eq(fixture.run.id) & RunEvent::kind.eq("reviewed"))
        .await?
        .expect("the journal records the verdict");
    assert!(reviewed.payload.contains("\"findings\":1"), "{}", reviewed.payload);

    let workflow = waiting!(app, fixture);
    let chief = member(&fixture.organization, Role::ChiefEngineer).await?;
    app.get(format!("/runs/{}", fixture.run.id))
        .acting_as(&fixture.engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("run.review.risk.score", 17)
        .equals("run.review.risk.factors.1.name", "reviewer")
        .equals(
            "run.review.risk.factors.1.reason",
            "The security reviewer found 1 high problem.",
        )
        .equals("run.review.risk.reviews.0.reviewer", "security")
        .equals("run.review.risk.reviews.0.findings.0.severity", "high")
        .equals("run.review.risk.reviews.0.findings.0.path", "src/lib.rs")
        .equals("run.review.risk.reviews.0.findings.0.line", 1)
        .equals(
            "run.review.risk.reviews.0.findings.0.message",
            "add overflows on large inputs.",
        )
        .equals(
            "run.review.risk.requirements.1.reason",
            "a high finding from the security reviewer",
        )
        .satisfies("stillNeeded", |needed: Value| {
            still_needed(&needed) == [(1, 0, None), (1, 0, Some("chief_engineer".into()))]
        });

    approve(&app, &fixture, &fixture.engineer).await.assert_redirect();
    assert_eq!(
        AgentRun::find_or_fail(fixture.run.id).await?.status,
        RunStatus::AwaitingApproval
    );
    approve(&app, &fixture, &chief).await.assert_redirect();
    common::to_its_end(&workflow)
        .await
        .assert_step_ran("deliver")
        .assert_completed();
    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);
    let delivered = std::fs::read(RunDirs::delivered_patch(run.id)).unwrap();
    assert_eq!(delivered, run.patch.clone().unwrap());

    let statement = run
        .evidence
        .as_ref()
        .expect("evidence was issued")
        .0
        .statement()
        .unwrap();
    let review = &statement["predicate"]["review"];
    assert_eq!(review["reviewers"][0]["name"], json!("security"));
    assert_eq!(review["reviewers"][0]["findings"][0]["severity"], json!("high"));
    assert!(review["verdicts"].as_str().is_some_and(|digest| digest.len() == 64));
    Ok(())
}

// A reviewer that fails, or answers in any other way than the format, gives no verdict,
// and that brings on its rule's requirement as a finding would. One that finds nothing
// adds nothing.
#[laravel::test(app = common::app)]
async fn a_reviewer_that_fails_or_strays_from_the_format_counts_against_the_change(
    app: Application,
) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let verified = verified_under(
        &mut scratch,
        rules(vec![
            ReviewerSpec {
                approvals: 2,
                ..reviewer("crash", r#"echo '{"findings": []}'; exit 3"#)
            },
            ReviewerSpec {
                role: Some(Role::ChiefEngineer),
                ..reviewer("chatty", r#"echo '{"findings": [], "approved": true}'"#)
            },
            reviewer("quiet", r#"echo 'Nothing to report.'; echo '{"findings": []}'"#),
        ]),
    )
    .await?;
    assert!(reviewers::review(verified.run.id).await?);
    let fixture = verified.propose().await?;

    let crash = reviewer_run(&fixture.run, "crash").await?;
    assert_eq!(crash.failure.as_deref(), Some("it exited with status 3"));
    assert_eq!(reviewer_run(&fixture.run, "chatty").await?.failure, None);
    assert_eq!(reviewer_run(&fixture.run, "quiet").await?.failure, None);

    let assessment = runs::assess(&fixture.run).await?.assessment;
    let reasons: Vec<&str> = assessment.factors.iter().map(|f| f.reason.as_str()).collect();
    assert_eq!(
        reasons,
        [
            "Changes 1 file.",
            "The crash reviewer gave no verdict: it exited with status 3.",
            "The chatty reviewer gave no verdict: its findings object has a member \"approved\" the format doesn't.",
        ]
    );
    assert_eq!(assessment.score, 32);
    let needed: Vec<(&str, u32, Option<&str>)> = assessment
        .requirements
        .iter()
        .map(|r| (r.reason.as_str(), r.approvals, r.role.as_deref()))
        .collect();
    assert_eq!(
        needed,
        [
            ("every change", 1, None),
            ("the crash reviewer giving no verdict", 2, None),
            ("the chatty reviewer giving no verdict", 1, Some("chief_engineer")),
        ]
    );

    waiting!(app, fixture);
    approve(&app, &fixture, &fixture.engineer).await.assert_redirect();
    let page = app
        .get(format!("/runs/{}", fixture.run.id))
        .acting_as(&fixture.engineer)
        .await;
    page.assert_inertia()
        .equals("run.review.risk.reviews.2.reviewer", "quiet")
        .satisfies("run.review.risk.reviews.2.findings", |found: Value| found == json!([]))
        .satisfies("stillNeeded", |needed: Value| {
            still_needed(&needed) == [(2, 1, None), (1, 0, Some("chief_engineer".into()))]
        });
    Ok(())
}

// What a reviewer answered is read again whenever approvals are counted, and the
// candidate binds it: an answer rewritten or deleted after the reviewer ran, or one
// claiming another tree, can't get a change approved or delivered.
#[laravel::test(app = common::app)]
async fn a_reviewers_answer_cant_be_changed_after_it_ran(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let found = r#"echo '{"findings": [{"severity": "critical", "message": "It deletes the users table."}]}'"#;
    let reviewed = || {
        rules(vec![ReviewerSpec {
            role: Some(Role::ChiefEngineer),
            ..reviewer("security", found)
        }])
    };
    let mut scratch = Scratch::new();

    // Rewritten before anyone approves: the change on the page is no longer the one
    // proposed, so nobody can approve it.
    let verified = verified_under(&mut scratch, reviewed()).await?;
    assert!(reviewers::review(verified.run.id).await?);
    let rewritten = verified.propose().await?;
    waiting!(app, rewritten);
    let mut answer = reviewer_run(&rewritten.run, "security").await?;
    update!(answer {
        answer: Some(r#"{"findings": []}"#.to_string())
    })
    .await?;
    approve(&app, &rewritten, &rewritten.engineer).await.assert_status(409);

    // Deleted after the approvals: delivery counts the reviewer as giving no verdict, and
    // the candidate it rebuilds is not the one approved.
    let verified = verified_under(&mut scratch, reviewed()).await?;
    assert!(reviewers::review(verified.run.id).await?);
    let deleted = verified.propose().await?;
    let chief = member(&deleted.organization, Role::ChiefEngineer).await?;
    for user in [&deleted.engineer, &chief] {
        create!(Approval {
            agent_run_id: deleted.run.id,
            approver_id: user.id,
            candidate_hash: &deleted.candidate,
            created_at: laravel::now(),
        })
        .await?;
    }
    ReviewerRun::query()
        .filter(ReviewerRun::agent_run_id.eq(deleted.run.id))
        .delete()
        .await?;
    let last = Approval::query()
        .filter(Approval::agent_run_id.eq(deleted.run.id))
        .order_by(Approval::id.desc())
        .first()
        .await?
        .unwrap();
    assert!(!runs::deliver(deleted.run.id, last.id).await?);
    assert_eq!(AgentRun::find_or_fail(deleted.run.id).await?.status, RunStatus::Blocked);
    assert!(!RunDirs::delivered_patch(deleted.run.id).exists());

    // A verdict for another tree than the verified one is refused outright.
    let verified = verified_under(&mut scratch, reviewed()).await?;
    assert!(reviewers::review(verified.run.id).await?);
    let mut elsewhere = reviewer_run(&verified.run, "security").await?;
    update!(elsewhere {
        tree: sha256(b"another tree").to_hex()
    })
    .await?;
    assert!(runs::assess(&verified.run).await.is_err());
    Ok(())
}

// A reviewer calls its model through the gateway with its own token, which works only
// while its run runs and until the reviewer is settled, and spends from its own
// reservation, apart from the agent's.
#[laravel::test(app = common::app)]
async fn a_reviewer_reaches_its_model_only_while_it_runs_and_on_its_own_budget(
    app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let project = project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    create!(ModelRoute {
        organization_id: organization.id,
        name: "claude",
        provider: ModelProvider::Anthropic,
        model: "claude-sonnet",
        base_url: "https://models.test",
        input_price: 3_000_000,
        output_price: 15_000_000,
        max_data_class: "internal",
        credential: "env:HOME",
    })
    .await?;
    let month = budgets::current_month();
    budgets::reserve(organization.id, &month, 100).await?;
    budgets::reserve(organization.id, &month, 80).await?;
    let (agent_token, reviewer_token) = ("tgw_the_agents_token", "tgw_the_reviewers_token");
    let mut run = create!(AgentRun {
        project_id: project.id,
        requested_by_id: engineer.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Running,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        route: "claude",
        budget_reserved_cents: 100,
        budget_month: month.clone(),
        gateway_token_hash: sha256(agent_token.as_bytes()).to_hex(),
    })
    .await?;
    let review = create!(ReviewerRun {
        agent_run_id: run.id,
        name: "security",
        agent: "claude-code",
        tree: sha256(b"tree").to_hex(),
        route: "claude",
        budget_month: month,
        budget_reserved_cents: 80,
        gateway_token_hash: sha256(reviewer_token.as_bytes()).to_hex(),
    })
    .await?;
    // 200,000 tokens in and 10,000 out: 75¢ a call.
    let fake = client::fake()
        .with("models.test/v1/messages", |_: &Request| {
            client::response()
                .status(200)
                .json(json!({ "id": "msg_1", "usage": { "input_tokens": 200000, "output_tokens": 10000 } }))
        })
        .prevent_stray_requests();
    let message =
        json!({ "model": "claude-sonnet", "max_tokens": 64, "messages": [{ "role": "user", "content": "hi" }] });
    let send = |key: &str| {
        app.post("/api/gateway/v1/messages")
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .json(message.clone())
    };

    update!(run {
        status: RunStatus::AwaitingApproval
    })
    .await?;
    send(reviewer_token).await.assert_status(401);
    update!(run {
        status: RunStatus::Running
    })
    .await?;

    // Each spends from its own hold: 75¢ of the agent's 100¢ leaves the reviewer its 80¢.
    send(agent_token).await.assert_ok();
    send(reviewer_token).await.assert_ok();
    send(reviewer_token).await.assert_ok();
    send(reviewer_token).await.assert_status(402).assert_see("budget");
    fake.assert_sent_count(3);
    let by_reviewer = GatewayRequest::query()
        .filter(GatewayRequest::reviewer_run_id.eq(review.id) & GatewayRequest::refused.is_null())
        .count()
        .await?;
    assert_eq!(by_reviewer, 2);

    budgets::settle_reviewer(&run, &review).await?;
    send(reviewer_token).await.assert_status(401);
    send(agent_token).await.assert_ok();
    budgets::settle(&run).await?;
    send(agent_token).await.assert_status(401);

    let review = ReviewerRun::find_or_fail(review.id).await?;
    assert_eq!(review.budget_spent_cents, 150);
    assert_eq!(
        AgentRun::find_or_fail(run.id).await?.budget_spent_cents,
        150,
        "the agent's own"
    );
    let budget = Budget::first_where(Budget::organization_id.eq(organization.id))
        .await?
        .unwrap();
    assert_eq!((budget.reserved_cents, budget.spent_cents), (0, 300));
    Ok(())
}

// Reviewer rules Tollgate couldn't run as written are refused when they are proposed.
#[laravel::test(app = common::app)]
async fn reviewer_rules_tollgate_cannot_run_are_refused(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let set = create!(app::models::RuleSet {
        organization_id: organization.id,
        level: app::models::RuleLevel::Org,
        name: "Organization rules",
    })
    .await?;
    let image = common::IMAGE;
    let reviewer = |extra: Value| {
        let mut spec = json!({ "name": "security", "agent": "codex" });
        spec.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        spec
    };

    for bad in [
        json!({ "reviewers": [reviewer(json!({ "agent": "claude" }))] }),
        json!({ "reviewers": [reviewer(json!({ "agent": "command" }))] }),
        json!({ "reviewers": [reviewer(json!({ "image": "busybox:latest" }))] }),
        json!({ "reviewers": [reviewer(json!({ "on": "severe" }))] }),
        json!({ "reviewers": [reviewer(json!({ "role": "rule_approver" }))] }),
        json!({ "reviewers": [reviewer(json!({ "approvals": 0 }))] }),
        json!({ "reviewers": [reviewer(json!({ "name": "Security Team" }))] }),
        json!({ "reviewers": [reviewer(json!({ "says": "approve" }))] }),
        json!({ "reviewers": [reviewer(json!({})), reviewer(json!({ "agent": "gemini" }))] }),
        json!({ "guide": { "agent": "claude-code-local" } }),
        json!({ "guide": { "agent": "acp" } }),
        json!({ "guide": { "agent": "codex", "image": "busybox:latest" } }),
    ] {
        let document = json!({ "review": bad });
        let response = app
            .post(format!("/rule-sets/{}/versions", set.id))
            .acting_as(&chief)
            .form([("document", document.to_string().as_str())])
            .await;
        assert!(
            response.status().is_client_error() || response.status().is_redirection(),
            "{document}: {}",
            response.status()
        );
    }
    // A reviewer is an agent on the code, so the rules must allow its agent.
    let unlisted = json!({ "agents": ["claude-code"], "review": { "reviewers": [reviewer(json!({}))] } });
    let response = app
        .post(format!("/rule-sets/{}/versions", set.id))
        .acting_as(&chief)
        .form([("document", unlisted.to_string().as_str())])
        .await;
    assert!(
        response.status().is_client_error() || response.status().is_redirection(),
        "{}",
        response.status()
    );
    assert_eq!(
        app::models::RuleVersion::query()
            .filter(app::models::RuleVersion::rule_set_id.eq(set.id))
            .count()
            .await?,
        0
    );

    let good = json!({ "review": { "reviewers": [
        reviewer(json!({ "on": "medium", "approvals": 2, "role": "chief_engineer" })),
        { "name": "lint", "agent": "command", "image": image, "command": ["sh", "-c", "true"] },
    ] } });
    app.post(format!("/rule-sets/{}/versions", set.id))
        .acting_as(&chief)
        .form([("document", good.to_string().as_str())])
        .await
        .assert_redirect();
    assert_eq!(app::models::RuleVersion::query().count().await?, 1);
    Ok(())
}

fn guided(script: &str) -> RuleDocument {
    let mut rules = rules(Vec::new());
    rules.review.as_mut().unwrap().guide = Some(GuideSpec {
        agent: "command".into(),
        image: None,
        command: vec!["sh".into(), "-c".into(), script.into()],
    });
    rules
}

// The agent the rules name explains the change after it is verified. Neither its guide nor
// its failure changes the score, what is still needed, or what an approval is for.
#[laravel::test(app = common::app)]
async fn a_guide_explains_the_change_and_counts_for_nothing(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let writes = r#"
grep -q 'a + b' src/lib.rs || exit 1
echo '{"guide": {"summary": "Adding adds now.", "before": [], "after": [{"text": "Return the sum"}], "speed": {"effect": "same", "summary": "One addition.", "parts": []}}}'
"#;
    for (script, summary) in [
        (writes, json!("Adding adds now.")),
        ("echo '{\"findings\": []}'", Value::Null),
    ] {
        let verified = verified_under(&mut scratch, guided(script)).await?;
        let before = runs::assess(&verified.run).await?.assessment;
        assert!(reviewers::needed(verified.run.id).await?);
        assert!(reviewers::review(verified.run.id).await?);
        let fixture = verified.propose().await?;
        let after = runs::assess(&fixture.run).await?.assessment;
        assert_eq!((before.score, before.verdicts()), (after.score, after.verdicts()));

        let page = app
            .get(format!("/runs/{}", fixture.run.id))
            .acting_as(&fixture.engineer)
            .await;
        let page = page.assert_inertia();
        assert_eq!(
            page.prop("changeGuide.guide.summary").cloned().unwrap_or_default(),
            summary
        );
        assert_eq!(
            page.prop("changeGuide.why_not").is_some_and(Value::is_string),
            summary.is_null()
        );
        assert_eq!(
            page.prop("run.review.risk.verdicts").cloned().unwrap_or(json!([])),
            json!([])
        );
        assert_eq!(page.prop("changeGuide.command"), Some(&Value::Null));
    }
    Ok(())
}
