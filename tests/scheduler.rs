//! `serve` runs Tollgate's timed jobs itself, so a Tollgate that runs only `serve` still
//! checks merges, audits deliveries, reads production signals and exports the journal. A
//! cron entry or a second server beside it doesn't run a job twice in the same minute.

use laravel::process::{self, ProcessFake};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

fn at(time: &str) -> Timestamp {
    time.parse().unwrap()
}

/// How many times Tollgate started its own program to run the scheduler.
fn scheduler_runs(processes: &ProcessFake) -> usize {
    processes
        .ran()
        .iter()
        .filter(|run| {
            run.program() == std::env::current_exe().unwrap().as_os_str()
                && run.arguments() == ["schedule:run", "--no-interaction", "--silent-when-idle", "--quiet"]
        })
        .count()
}

#[laravel::test]
async fn serve_starts_the_timed_jobs_once_each_minute(app: Application) -> laravel::Result<()> {
    let processes = process::fake();
    app.travel_to(at("2026-12-22T10:00:05Z"));

    app.tick("timed-jobs").await?;
    app.tick("timed-jobs").await?;
    assert_eq!(scheduler_runs(&processes), 1);

    app.travel(40.seconds());
    app.tick("timed-jobs").await?;
    assert_eq!(scheduler_runs(&processes), 1);

    app.travel(20.seconds());
    app.tick("timed-jobs").await?;
    assert_eq!(scheduler_runs(&processes), 2);

    app.travel(10.seconds());
    app.tick("timed-jobs").await?;
    assert_eq!(scheduler_runs(&processes), 2);

    Ok(())
}

#[laravel::test]
async fn each_job_runs_on_one_runner_a_minute(app: Application) -> laravel::Result<()> {
    let listed = app.command("schedule:list --json").await;
    listed.assert_successful();
    let jobs: Vec<Value> = serde_json::from_str(listed.output().trim())?;

    let commands: Vec<&str> = jobs.iter().filter_map(|job| job["command"].as_str()).collect();
    for expected in [
        "tollgate:check-merges",
        "tollgate:follow-up-requests",
        "tollgate:check-connections",
        "tollgate:audit-deliveries",
        "tollgate:collect-signals",
        "tollgate:export",
    ] {
        assert!(
            commands.iter().any(|command| command.contains(expected)),
            "{expected} is not scheduled: {commands:?}"
        );
    }
    // `serve` and a cron entry may both run the scheduler; the shared cache lets one of them
    // run each job in a given minute.
    for job in &jobs {
        assert_eq!(job["on_one_server"], true, "{job}");
    }
    // Tests keep the cache in memory; a real Tollgate shares it through the database.
    let example = std::fs::read_to_string(".env.example")?;
    assert!(example.lines().any(|line| line == "CACHE_STORE=database"));

    Ok(())
}

/// A laptop asleep at midnight would skip a daily job for the whole day.
#[laravel::test]
async fn no_job_waits_longer_than_an_hour_for_a_computer_that_slept(app: Application) -> laravel::Result<()> {
    let listed = app.command("schedule:list --json").await;
    listed.assert_successful();
    let jobs: Vec<Value> = serde_json::from_str(listed.output().trim())?;
    assert!(!jobs.is_empty());
    for job in &jobs {
        let expression = job["expression"].as_str().unwrap_or_default();
        assert!(expression.ends_with(" * * * *"), "{job}");
    }
    Ok(())
}
