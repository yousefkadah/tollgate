mod common;

use app::actions::journal;
use app::models::{AgentRun, RunEvent};
use laravel::model::update;
use laravel::testing::prelude::*;

#[laravel::test]
async fn editing_a_stored_run_event_makes_verify_journal_fail(app: Application) -> laravel::Result<()> {
    let run = AgentRun::factory().create().await?;
    let other = AgentRun::factory().create().await?;
    for (kind, payload) in [
        ("run.submitted", json!({ "mode": "build" })),
        ("sealed", json!({ "seal": "aa" })),
        ("scope.checked", json!({ "passed": true })),
    ] {
        journal::record(&run, kind, payload.clone()).await?;
        journal::record(&other, kind, payload).await?;
    }

    app.command("tollgate:verify-journal")
        .await
        .assert_successful()
        .assert_error_output_contains("2 journals verified");

    let mut event = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id))
        .filter(RunEvent::seq.eq(1))
        .first_or_fail()
        .await?;
    update!(event {
        payload: json!({ "seal": "bb" }).to_string()
    })
    .await?;

    app.command("tollgate:verify-journal")
        .await
        .assert_failed()
        .assert_error_output_contains(&format!("run {}: journal broken at event 1", run.id))
        .assert_error_output_contains("1 of 2 journals are broken");
    app.command(&format!("tollgate:verify-journal {}", other.id))
        .await
        .assert_successful();

    let error = journal::record(&run, "approved", json!({})).await.unwrap_err();
    assert!(error.to_string().contains("journal broken"), "{error}");
    Ok(())
}

#[laravel::test]
async fn deleting_a_run_event_breaks_the_chain(app: Application) -> laravel::Result<()> {
    let run = AgentRun::factory().create().await?;
    for kind in ["a", "b", "c"] {
        journal::record(&run, kind, json!({})).await?;
    }

    RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id))
        .filter(RunEvent::seq.eq(2))
        .delete()
        .await?;
    RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id))
        .filter(RunEvent::seq.eq(0))
        .delete()
        .await?;

    app.command(&format!("tollgate:verify-journal {}", run.id))
        .await
        .assert_failed();
    Ok(())
}

#[laravel::test]
async fn tests_never_use_the_checkouts_own_work_directory(_app: laravel::Application) {
    let work = laravel::config()
        .section::<app::config::tollgate::Tollgate>()
        .work_dir();
    assert!(!work.starts_with(env!("CARGO_MANIFEST_DIR")), "{}", work.display());
}
