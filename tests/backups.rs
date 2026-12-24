//! Making a backup of a Tollgate at work, and putting it back into an empty one, on the kind of
//! database the tests run on.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use app::actions::backups::{self, Problem, Restored};
use app::actions::{journal, runs};
use app::models::{AgentRun, Approval, Organization, Project, Role, RunStatus, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use common::place::{KEY, Place, did};
use common::{Scratch, awaiting_approval_in, awaiting_approval_under, member, org_rules, unique_dir};

const ANOTHER_KEY: &str = "base64:HxweHRsaGRgXFhUUExIREA8ODQwLCgkIBwYFBAMCAQA=";

fn refusal(result: Result<Restored, Problem>) -> String {
    match result {
        Err(Problem::Refused(why)) => why,
        other => panic!("it wasn't refused: {other:?}"),
    }
}

/// One change delivered, and one that waits for approval.
async fn at_work(scratch: &mut Scratch) -> laravel::Result<(AgentRun, AgentRun)> {
    let delivered = awaiting_approval_under(scratch, org_rules()).await?;
    let colleague = member(&delivered.organization, Role::Engineer).await?;
    let approval = create!(Approval {
        agent_run_id: delivered.run.id,
        approver_id: colleague.id,
        candidate_hash: delivered.candidate.as_str(),
        created_at: laravel::now(),
    })
    .await?;
    assert!(runs::deliver(delivered.run.id, approval.id).await?);
    let project = Project::find_or_fail(delivered.run.project_id).await?;
    let waiting = awaiting_approval_in(delivered.organization, project, org_rules()).await?;
    Ok((delivered.run, waiting.run))
}

#[laravel::test]
async fn everything_comes_back_in_an_empty_tollgate() -> laravel::Result<()> {
    let old = Place::new(KEY);
    let backups = old.work.join("backups");
    let (file, delivered, waiting, people, _scratch) = old
        .app
        .scope(async || {
            laravel::db::migrate().await?;
            let mut scratch = Scratch::new();
            let (delivered, waiting) = at_work(&mut scratch).await?;
            let file = backups::make(&backups, 14)
                .await
                .map_err(|why| laravel::Error::msg(format!("{why:?}")))?;
            // Whatever happens after it isn't in it.
            User::factory().create().await?;
            let people = User::query().count().await? - 1;
            Ok::<_, laravel::Error>((file, delivered, waiting, people, scratch))
        })
        .await?;
    assert_eq!(
        fs::metadata(&file)?.permissions().mode() & 0o777,
        0o600,
        "only whoever runs Tollgate reads it"
    );
    let names: Vec<_> = fs::read_dir(&backups)?
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, [file.file_name().unwrap()], "nothing else is left there");

    let new = Place::new(KEY);
    let restored = new.app.scope(async || backups::restore(&file).await).await.unwrap();
    assert_eq!((restored.people, restored.projects, restored.runs), (people, 1, 2));
    assert_eq!((restored.ended, restored.broken), (1, Vec::<String>::new()));

    new.again()
        .scope(async || {
            let back = AgentRun::find_or_fail(delivered.id).await?;
            assert_eq!(back.status, RunStatus::Delivered);
            assert_eq!(back.candidate_hash, delivered.candidate_hash);
            assert_eq!(
                fs::read(runs::RunDirs::delivered_patch(delivered.id))?,
                fs::read(old.work.join("work/deliveries").join(format!("{}.patch", delivered.id)))?
            );
            let stopped = AgentRun::find_or_fail(waiting.id).await?;
            assert_eq!(stopped.status, RunStatus::Stopped);
            assert!(stopped.failure.unwrap().contains("backup"));
            // It goes on from there: new rows get numbers nobody has.
            let organization = Organization::query().first().await?.expect("it is there");
            journal::verify_organization(organization.id).await?;
            let last = User::query().latest(User::id).first().await?.unwrap();
            assert!(member(&organization, Role::Viewer).await?.id > last.id);
            Ok::<_, laravel::Error>(())
        })
        .await?;

    // It isn't empty any more, so nothing goes over it.
    let again = new.again();
    assert!(refusal(again.scope(async || backups::restore(&file).await).await).contains("isn't empty"));
    old.gone();
    new.gone();
    Ok(())
}

#[laravel::test]
async fn what_doesnt_fit_is_refused_and_changes_nothing() -> laravel::Result<()> {
    let old = Place::new(KEY);
    let backups = old.work.join("backups");
    let file = old
        .app
        .scope(async || {
            laravel::db::migrate().await?;
            Organization::factory().create().await?;
            backups::make(&backups, 14)
                .await
                .map_err(|why| laravel::Error::msg(format!("{why:?}")))
        })
        .await?;

    let elsewhere = Place::new(ANOTHER_KEY);
    let tried = elsewhere.app.scope(async || backups::restore(&file).await).await;
    assert!(refusal(tried).contains("APP_KEY"));

    let new = Place::new(KEY);
    let try_it = async |file: PathBuf| refusal(new.app.scope(async || backups::restore(&file).await).await);
    assert!(try_it(new.work.join("nothing.tar.gz")).await.contains("no file"));
    let text = new.work.join("text.tar.gz");
    fs::write(&text, "not a backup")?;
    assert!(try_it(text).await.contains("no backup"));

    // Changed by someone, or damaged on the way.
    let open = new.work.join("open");
    fs::create_dir(&open)?;
    tar(&["-xzf", &file.display().to_string()], &open);
    let about = fs::read_to_string(open.join("about.json"))?;
    let pack = |name: &str| {
        let packed = new.work.join(name);
        tar(&["-czf", &packed.display().to_string(), "."], &open);
        packed
    };
    fs::write(open.join("deliveries/7.patch"), "another change")?;
    assert!(try_it(pack("more.tar.gz")).await.contains("damaged"));
    fs::remove_file(open.join("deliveries/7.patch"))?;
    std::os::unix::fs::symlink("/etc/hosts", open.join("deliveries/7.patch"))?;
    assert!(try_it(pack("link.tar.gz")).await.contains("no backup has"));
    fs::remove_file(open.join("deliveries/7.patch"))?;

    let newer = about.replace(
        "\"migrations\": [",
        "\"migrations\": [\"2999_01_01_000000_what_comes\",",
    );
    assert_ne!(newer, about);
    fs::write(open.join("about.json"), newer)?;
    assert!(try_it(pack("newer.tar.gz")).await.contains("newer than this one"));
    fs::write(open.join("about.json"), about.replace("\"format\": 1", "\"format\": 2"))?;
    assert!(try_it(pack("format.tar.gz")).await.contains("newer Tollgate"));

    // A change another Tollgate delivered from the same folder would be written over one day.
    let deliveries = new.work.join("work/deliveries");
    fs::create_dir_all(&deliveries)?;
    fs::write(deliveries.join("3.patch"), "of another one")?;
    assert!(try_it(file.clone()).await.contains("3.patch"));
    fs::remove_file(deliveries.join("3.patch"))?;

    // None of that got in its way.
    let restored = new.app.scope(async || backups::restore(&file).await).await.unwrap();
    assert_eq!(restored.people, 0);
    assert!(
        !fs::read_dir(new.work.join("work"))?.any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".tollgate-backup-")
        }),
        "nothing unpacked is left"
    );
    for place in [old, elsewhere, new] {
        place.gone();
    }
    Ok(())
}

fn tar(args: &[&str], dir: &Path) {
    did(Command::new("tar")
        .args(args)
        .current_dir(dir)
        .env("COPYFILE_DISABLE", "1"));
}

#[laravel::test]
async fn one_is_made_a_day_and_the_oldest_go() -> laravel::Result<()> {
    let place = Place::new(KEY);
    let dir = place.work.join("backups");
    fs::create_dir_all(&dir)?;
    // Not a backup, so never removed as one.
    fs::write(dir.join("tollgate-notes.tar.gz"), "mine")?;
    let app = app::testing::on_its_own_database()
        .with_env("DATABASE_URL", &place.url)
        .with_env("APP_KEY", KEY)
        .with_env("TOLLGATE_WORK_DIR", place.work.join("work").display().to_string())
        .with_env("TOLLGATE_BACKUP_DIR", dir.display().to_string())
        .with_env("TOLLGATE_BACKUP_KEEP", "2")
        .create();
    app.scope(async || laravel::db::migrate().await).await?;
    let number = || backups::kept(&dir).len();
    app.command("tollgate:backup --when-due").await.assert_successful();
    assert_eq!(number(), 1);
    app.travel(23.hours());
    app.command("tollgate:backup --when-due").await.assert_successful();
    assert_eq!(number(), 1, "it isn't due yet");
    let first = backups::kept(&dir)[0].name.clone();
    for _ in 0..2 {
        app.travel(24.hours());
        app.command("tollgate:backup --when-due").await.assert_successful();
    }
    assert_eq!(number(), 2);
    assert!(!dir.join(first).exists());
    assert!(dir.join("tollgate-notes.tar.gz").exists());
    assert!(!app.scope(async || backups::is_late()).await);
    app.travel(49.hours());
    assert!(app.scope(async || backups::is_late()).await);
    drop(app);
    place.gone();
    Ok(())
}

fn app_that_backs_up() -> Application {
    let work = unique_dir("work");
    app::testing::configure()
        .with_env("TOLLGATE_BACKUP_DIR", work.join("backups").display().to_string())
        .with_env("TOLLGATE_WORK_DIR", work.display().to_string())
        .create()
}

// Backups that stopped are only noticed on the day one is needed, unless someone is told.
#[laravel::test(app = app_that_backs_up)]
async fn whoever_is_in_charge_hears_when_they_stop(app: Application) -> laravel::Result<()> {
    let _scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let auditor = member(&organization, Role::Auditor).await?;
    let stopped = "No backup in two days";
    app.get("/dashboard").acting_as(&chief).await.assert_see(stopped);
    app.get("/dashboard")
        .acting_as(&engineer)
        .await
        .assert_dont_see(stopped);
    app.get("/exports")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("backups.daily", true)
        .equals("backups.late", true)
        .has_count("backups.kept", 0);

    let dir = backups::folder();
    fs::create_dir_all(&dir)?;
    let name = laravel::now()
        .timestamp()
        .strftime("tollgate-%Y-%m-%d-%H%M%S.tar.gz")
        .to_string();
    fs::write(dir.join(&name), "one")?;
    app.get("/dashboard").acting_as(&chief).await.assert_dont_see(stopped);
    app.get("/exports")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("backups.late", false)
        .equals("backups.kept.0.name", name.as_str());
    app.get("/exports")
        .acting_as(&auditor)
        .await
        .assert_inertia()
        .equals("backups", serde_json::Value::Null);
    Ok(())
}
