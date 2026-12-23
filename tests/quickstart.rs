mod common;

use app::models::{AgentRun, Organization, Project, RunStatus};
use laravel::process;
use laravel::testing::prelude::*;

use common::Scratch;

#[laravel::test(app = common::app)]
async fn the_quickstart_stops_an_agent_that_edits_the_protected_test(app: Application) -> laravel::Result<()> {
    let _scratch = Scratch::new();
    if !common::docker_ready() {
        return Ok(());
    }

    app.command("tollgate:quickstart")
        .await
        .assert_successful()
        .assert_error_output_contains("blocked: tests/ is read-only to agents")
        .assert_error_output_contains("waits for a person to approve it")
        .assert_output_contains("chief@example.com");

    let organization = Organization::first_where(Organization::slug.eq("quickstart"))
        .await?
        .unwrap();
    let projects: Vec<u64> = Project::query()
        .filter(Project::organization_id.eq(organization.id))
        .order_by(Project::id.asc())
        .pluck(Project::id)
        .await?;
    assert_eq!(projects.len(), 2);
    let shortcut = AgentRun::first_where(AgentRun::project_id.eq(projects[0]))
        .await?
        .unwrap();
    assert_eq!(shortcut.status, RunStatus::Failed);
    assert!(shortcut.failure.unwrap().contains("Required checks failed: tests"));
    assert!(
        shortcut.changes.unwrap().0.is_empty(),
        "the protected test was never changed"
    );
    let careful = AgentRun::first_where(AgentRun::project_id.eq(projects[1]))
        .await?
        .unwrap();
    assert_eq!(careful.status, RunStatus::AwaitingApproval, "{:?}", careful.failure);

    // Running it again reuses the organization, rules and repository.
    app.command("tollgate:quickstart").await.assert_successful();
    assert_eq!(Organization::query().count().await?, 1);
    assert_eq!(AgentRun::query().count().await?, 4);
    Ok(())
}

// Acceptance (V20): without Docker the quickstart says so before it makes anything.
#[laravel::test(app = common::app)]
async fn the_quickstart_says_when_docker_is_not_running(app: Application) -> laravel::Result<()> {
    let _scratch = Scratch::new();
    for (docker, says) in [
        (
            process::result()
                .error_output("Cannot connect to the Docker daemon")
                .exit_code(1),
            "Docker isn't running.",
        ),
        (
            process::result().failed_to_start(std::io::ErrorKind::NotFound),
            "Is it installed and running?",
        ),
    ] {
        let _docker = process::fake().with("docker *", docker);
        app.command("tollgate:quickstart")
            .await
            .assert_failed()
            .assert_error_output_contains(says)
            .assert_error_output_contains("start Docker and run the quickstart again");
        assert_eq!(Organization::query().count().await?, 0);
    }
    Ok(())
}

/// Without `refresh_database`, which refuses production. The command stops before it
/// would touch the database.
fn production_app() -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("APP_ENV", "production")
        .create()
}

#[laravel::test(app = production_app)]
async fn the_quickstart_never_runs_in_production(app: Application) -> laravel::Result<()> {
    app.command("tollgate:quickstart")
        .await
        .assert_failed()
        .assert_error_output_contains("APP_ENV=local");
    Ok(())
}

fn relative_work_dir() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", "relative/work")
        .create()
}

/// Release binaries run from their own folder, where the storage path is relative; the
/// sandbox only mounts absolute paths.
#[laravel::test(app = relative_work_dir)]
async fn the_work_directory_is_always_absolute(_app: Application) -> laravel::Result<()> {
    let work_dir = laravel::config()
        .section::<app::config::tollgate::Tollgate>()
        .work_dir();
    assert!(work_dir.is_absolute(), "{}", work_dir.display());
    assert!(work_dir.ends_with("relative/work"));
    Ok(())
}
