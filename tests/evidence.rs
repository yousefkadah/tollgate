mod common;

use app::actions::evidence::{self, Envelope, SigningKey};
use app::actions::tokens;
use app::models::{AgentRun, RunEvent, RunMode, RunStatus, Scope};
use app::workflows::RunAgent;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::model::update;
use laravel::testing::prelude::*;
use tollgate_core::evidence::{PAYLOAD_TYPE, PREDICATE_TYPE, STATEMENT_TYPE};

use common::{Scratch, awaiting_approval};

static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn key() -> &'static str {
    KEY.get_or_init(|| SigningKey::generate().unwrap())
}

fn signing_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", common::unique_dir("work").display().to_string())
        .with_env("TOLLGATE_EVIDENCE_KEY", key())
        .create()
}

/// Approves the fixture's change, which delivers it, and returns the delivered run.
async fn delivered(app: &Application, scratch: &mut Scratch) -> laravel::Result<(AgentRun, common::AwaitingApproval)> {
    deliver(app, awaiting_approval(scratch).await?).await
}

async fn deliver(
    app: &Application,
    fixture: common::AwaitingApproval,
) -> laravel::Result<(AgentRun, common::AwaitingApproval)> {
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
    app.post(format!("/runs/{}/approval", fixture.run.id))
        .acting_as(&fixture.engineer)
        .form([("code", fixture.code.as_str())])
        .await
        .assert_redirect();
    common::to_its_end(&workflow)
        .await
        .assert_step_ran("deliver")
        .assert_completed();
    let run = AgentRun::find_or_fail(fixture.run.id).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);
    Ok((run, fixture))
}

#[laravel::test(app = signing_app)]
async fn a_delivered_change_gets_a_signed_statement_that_says_what_happened(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (run, fixture) = delivered(&app, &mut scratch).await?;
    let key = SigningKey::parse(key())?;

    let envelope = run.evidence.as_ref().expect("evidence was issued").0.clone();
    assert_eq!(envelope.payload_type, PAYLOAD_TYPE);
    assert_eq!(envelope.signatures.len(), 1);
    let statement = evidence::open(&envelope, key.public_key()).expect("signed by the deployment's key");
    assert_eq!(statement["_type"], STATEMENT_TYPE);
    assert_eq!(statement["predicateType"], PREDICATE_TYPE);
    assert_eq!(statement["subject"][0]["digest"]["sha256"], json!(run.patch_hash));
    let predicate = &statement["predicate"];
    assert_eq!(predicate["candidate"], json!(fixture.candidate));
    assert_eq!(predicate["rules"]["fingerprint"], json!(run.rules_fingerprint));
    assert_eq!(predicate["seal"]["tree"], json!(run.seal_hash));
    assert_eq!(predicate["seal"].get("submodules"), None);
    assert_eq!(predicate["verification"]["checks"][0]["passed"], true);
    assert_eq!(predicate["approval"]["by"]["id"], fixture.engineer.id);
    assert_eq!(predicate["agent"]["image"], common::IMAGE);

    // The journal records the statement's digest after the event the statement names.
    let issued = RunEvent::first_where(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq("evidence.issued"))
        .await?
        .unwrap();
    assert!(issued.payload.contains(&envelope.digest()));
    assert_eq!(predicate["journal"], json!(issued.prev_hash));
    assert!(evidence::check(&run, key.public_key()).await?.is_empty());
    app.command(&format!("tollgate:verify-evidence {}", run.id))
        .await
        .assert_successful();

    // Anyone may fetch the public key; the run's viewers may download the statement.
    app.get("/api/evidence/key")
        .await
        .assert_ok()
        .assert_json_path("keyid", key.keyid());
    app.get(format!("/runs/{}/evidence", run.id))
        .acting_as(&fixture.engineer)
        .await
        .assert_ok()
        .assert_header_contains("content-disposition", "intoto.json");
    let (_, reader) = tokens::issue(&fixture.engineer, "ci", vec![Scope::ReadRuns], 30).await?;
    let (_, submitter) = tokens::issue(&fixture.engineer, "ci", vec![Scope::SubmitRuns], 30).await?;
    app.get(format!("/api/runs/{}/evidence", run.id))
        .token(&reader)
        .await
        .assert_ok();
    app.get(format!("/api/runs/{}/evidence", run.id))
        .token(&submitter)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = signing_app)]
async fn a_statement_names_the_links_the_copy_left_out(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let mut fixture = awaiting_approval(&mut scratch).await?;
    update!(fixture.run {
        submodules: vec!["vendor/lib".to_string()],
    })
    .await?;
    let (run, _) = deliver(&app, fixture).await?;

    let key = SigningKey::parse(key())?;
    let statement = evidence::open(&run.evidence.as_ref().unwrap().0, key.public_key()).unwrap();
    assert_eq!(statement["predicate"]["seal"]["submodules"], json!(["vendor/lib"]));
    assert!(evidence::check(&run, key.public_key()).await?.is_empty());
    Ok(())
}

#[laravel::test(app = signing_app)]
async fn evidence_that_was_altered_or_no_longer_matches_its_run_fails_the_check(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (mut run, _) = delivered(&app, &mut scratch).await?;
    let key = SigningKey::parse(key())?;
    let original = run.evidence.as_ref().unwrap().0.clone();

    // A statement edited after signing.
    let mut statement = original.statement().unwrap();
    statement["predicate"]["approval"]["by"]["name"] = json!("Someone else");
    let forged = Envelope {
        payload: STANDARD.encode(serde_json::to_vec(&statement)?),
        ..original.clone()
    };
    assert!(evidence::open(&forged, key.public_key()).is_err());

    // Another key's signature.
    let stranger = SigningKey::parse(&SigningKey::generate()?)?;
    assert!(evidence::open(&original, stranger.public_key()).is_err());
    let resigned = evidence::envelope(&statement, Some(&stranger));
    assert!(evidence::open(&resigned, key.public_key()).is_err());

    // A record changed after the statement was issued.
    update!(run {
        patch_hash: "0".repeat(64)
    })
    .await?;
    let problems = evidence::check(&AgentRun::find_or_fail(run.id).await?, key.public_key()).await?;
    assert!(problems.iter().any(|problem| problem.contains("patch")), "{problems:?}");
    app.command(&format!("tollgate:verify-evidence {}", run.id))
        .await
        .assert_failed();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn without_a_key_evidence_is_issued_unsigned_and_cannot_be_verified(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (run, _) = delivered(&app, &mut scratch).await?;

    let envelope = &run.evidence.as_ref().unwrap().0;
    assert!(envelope.signatures.is_empty());
    assert_eq!(envelope.statement().unwrap()["predicateType"], PREDICATE_TYPE);
    app.get("/api/evidence/key").await.assert_not_found();
    app.command(&format!("tollgate:verify-evidence {}", run.id))
        .await
        .assert_failed()
        .assert_error_output_contains("TOLLGATE_EVIDENCE_KEY is not set");
    Ok(())
}
