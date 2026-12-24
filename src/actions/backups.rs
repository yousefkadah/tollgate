//! One file with everything this Tollgate keeps, made while it runs, and putting it back into
//! an empty one. The keys in `.env` are never part of it.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};

use laravel::config::database::Source;
use laravel::db::{self, Driver, col};
use laravel::prelude::*;
use laravel::process::Process;
use laravel::time::{Timestamp, civil, tz};
use laravel::workflow::{self, RunId};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tollgate_core::hash::{FieldHasher, Sha256};

use crate::actions::{journal, marked_tickets, restorations, runs};
use crate::models::{AgentRun, Organization, Project, TicketWatch, User};
use crate::support::postgres;

/// How its files are laid out. A Tollgate that knows only an older layout refuses it.
const FORMAT: u32 = 1;
const ABOUT: &str = "about.json";
const DELIVERIES: &str = "deliveries";
/// What a backup is called, by when it was made.
const NAME: &str = "tollgate-%Y-%m-%d-%H%M%S.tar.gz";
/// How one that is being made or put back is called meanwhile.
const UNFINISHED: &str = ".tollgate-backup-";
/// How often one is made by itself.
const EVERY_HOURS: i64 = 24;
/// How old the newest may be before someone should look why there is no newer one.
const LATE_HOURS: i64 = 48;
/// How many run numbers are left out after a restore. Runs that aren't in the backup had some
/// of them, and their branches and signed evidence are still out there.
const LEFT_OUT: i64 = 10_000;
/// What Tollgate writes for itself before anyone has used it.
const HOUSEKEEPING: [&str; 7] = [
    "migrations",
    "cache",
    "cache_locks",
    "sessions",
    "jobs",
    "job_batches",
    "failed_jobs",
];

/// What a backup says about itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    pub format: u32,
    /// The Tollgate that made it.
    pub version: String,
    pub made_at: Timestamp,
    /// `sqlite` or `postgres`: it goes back into the same kind.
    pub database: String,
    /// Which `APP_KEY` opens the tokens in it, without telling the key.
    key: String,
    /// The database changes it has. One this Tollgate doesn't know means a newer one made it.
    migrations: Vec<String>,
    /// Every other file in it, by its SHA-256.
    files: BTreeMap<String, String>,
}

/// A backup in a folder.
#[derive(Clone, Debug, Serialize)]
pub struct Kept {
    pub name: String,
    pub made_at: Timestamp,
    pub bytes: u64,
}

/// What came back, for whoever put it back.
#[derive(Debug)]
pub struct Restored {
    pub about: About,
    pub people: u64,
    pub projects: u64,
    pub runs: u64,
    /// The runs that were under way when it was made. What they worked on isn't in it.
    pub ended: usize,
    /// How many projects no longer start their marked tickets.
    pub unwatched: usize,
    /// The journals that no longer add up.
    pub broken: Vec<String>,
}

/// Why a backup can't be made or put back.
#[derive(Debug)]
pub enum Problem {
    /// Something for whoever runs Tollgate to put right, in words for them.
    Refused(String),
    Failed(laravel::Error),
}

impl<E: Into<laravel::Error>> From<E> for Problem {
    fn from(error: E) -> Problem {
        Problem::Failed(error.into())
    }
}

fn refused<T>(why: impl Into<String>) -> Result<T, Problem> {
    Err(Problem::Refused(why.into()))
}

/// The folder backups are made in by themselves, if one is set.
pub fn dir() -> Option<PathBuf> {
    let set = runs::settings().backup_dir.clone()?;
    let set = set.trim();
    (!set.is_empty()).then(|| laravel::config().app.base_path.join(set))
}

/// The folder backups are in: that one, or the one a person makes them in.
pub fn folder() -> PathBuf {
    dir().unwrap_or_else(|| laravel::config().app.storage_path("backups"))
}

/// The backups in `dir`, newest first.
pub fn kept(dir: &Path) -> Vec<Kept> {
    let mut kept: Vec<Kept> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let made_at = made_at(&name)?;
            let file = entry.metadata().ok().filter(|file| file.is_file())?;
            Some(Kept {
                name,
                made_at,
                bytes: file.len(),
            })
        })
        .collect();
    kept.sort_by_key(|backup| std::cmp::Reverse(backup.made_at));
    kept
}

/// When a file with this name was made, or `None` if it is no backup of ours.
fn made_at(name: &str) -> Option<Timestamp> {
    let at = civil::DateTime::strptime(NAME, name).ok()?;
    Some(at.to_zoned_datetime(tz::TimeZone::UTC).ok()?.timestamp())
}

/// Whether it is time to make the next one by itself.
pub fn is_due(dir: &Path) -> bool {
    older_than(dir, EVERY_HOURS)
}

/// Whether they are made by themselves, and stopped being made.
pub async fn is_late() -> laravel::Result<bool> {
    Ok(late_since().await?.is_some())
}

/// Since when there is no newer one, if they stopped being made. Before the first, it counts
/// from when Tollgate got its first person.
pub async fn late_since() -> laravel::Result<Option<Timestamp>> {
    let Some(dir) = dir() else {
        return Ok(None);
    };
    let newest = match kept(&dir).first() {
        Some(newest) => Some(newest.made_at),
        None => User::query()
            .order_by(User::created_at.asc())
            .first()
            .await?
            .map(|first| first.created_at),
    };
    Ok(newest.filter(|at| *at <= ago(LATE_HOURS)))
}

fn older_than(dir: &Path, hours: i64) -> bool {
    kept(dir).first().is_none_or(|newest| newest.made_at <= ago(hours))
}

fn ago(hours: i64) -> Timestamp {
    laravel::now().timestamp() - hours.hours()
}

/// Removes the backups in `dir` that are neither among the newest `keep` nor from the last
/// `keep` days, so that some made on one day don't push out all the days before it.
pub fn prune(dir: &Path, keep: usize) -> std::io::Result<()> {
    let keep = keep.max(1);
    // A hundred years at most, so that a day that far back still exists.
    let since = ago(keep.min(36_500) as i64 * 24);
    for old in kept(dir).iter().skip(keep).filter(|backup| backup.made_at < since) {
        fs::remove_file(dir.join(&old.name))?;
    }
    Ok(())
}

/// Makes a backup in `dir`.
pub async fn make(dir: &Path) -> Result<PathBuf, Problem> {
    fs::create_dir_all(dir)?;
    let now = laravel::now().timestamp();
    let name = now.strftime(NAME).to_string();
    let file = dir.join(&name);
    if file.exists() {
        return refused(format!("{} is there already.", file.display()));
    }
    let making = Unfinished::new(dir)?;
    let connection = db::default_connection()?;
    let database = kind(connection.driver())?;
    let dump = making.0.join(dump_name(database));
    match database {
        "sqlite" => {
            // One consistent picture, however much is written meanwhile.
            let path = dump.display().to_string();
            db::query!("VACUUM INTO {path}").statement().await?;
        }
        _ => {
            let address = postgres_address()?;
            let command = [
                "pg_dump",
                "--format=custom",
                "--no-owner",
                "--no-acl",
                "--file",
                &dump.display().to_string(),
                &address.database,
            ];
            run(address.on(Process::new(command)), "pg_dump").await?;
        }
    }
    // The database first: whatever it says was delivered by then has its file by now.
    let deliveries = runs::settings().work_dir().join(DELIVERIES);
    let copies = making.0.join(DELIVERIES);
    fs::create_dir(&copies)?;
    for entry in fs::read_dir(&deliveries).into_iter().flatten() {
        let entry = entry?;
        if entry.metadata()?.is_file() && is_delivery(&entry.file_name().to_string_lossy()) {
            fs::copy(entry.path(), copies.join(entry.file_name()))?;
        }
    }
    let about = About {
        format: FORMAT,
        version: env!("CARGO_PKG_VERSION").to_string(),
        made_at: now,
        database: database.to_string(),
        key: key_print(&laravel::config().app.key.clone().unwrap_or_default()),
        migrations: migrations().await?,
        files: digests(&making.0)?,
    };
    fs::write(making.0.join(ABOUT), serde_json::to_vec_pretty(&about)?)?;
    let packed = making.0.join(&name);
    let tar = ["tar", "-czf", &name, ABOUT, dump_name(database), DELIVERIES];
    // Otherwise macOS adds files of its own.
    run(Process::new(tar).path(&making.0).env("COPYFILE_DISABLE", "1"), "tar").await?;
    fs::set_permissions(&packed, fs::Permissions::from_mode(0o600))?;
    fs::File::open(&packed)?.sync_all()?;
    fs::rename(&packed, &file)?;
    Ok(file)
}

/// [`restore`], from what `source` gives, such as another program.
pub async fn restore_from(source: &mut impl std::io::Read) -> Result<Restored, Problem> {
    let work_dir = runs::settings().work_dir();
    fs::create_dir_all(&work_dir)?;
    let received = Unfinished::new(&work_dir)?;
    let file = received.0.join("received.tar.gz");
    std::io::copy(source, &mut fs::File::create(&file)?)?;
    restore(&file).await
}

/// Puts a backup back into this Tollgate, which must be an empty one. Nothing is overwritten.
pub async fn restore(file: &Path) -> Result<Restored, Problem> {
    if !file.is_file() {
        return refused(format!("There is no file {}.", file.display()));
    }
    let work_dir = runs::settings().work_dir();
    fs::create_dir_all(&work_dir)?;
    let unpacked = Unfinished::new(&work_dir)?;
    let from = std::path::absolute(file)?.display().to_string();
    if run(Process::new(["tar", "-xzf", &from]).path(&unpacked.0), "tar")
        .await
        .is_err()
    {
        return refused(format!("{from} is no backup of Tollgate, or it is damaged."));
    }
    let about = read(&unpacked.0)?;
    let connection = db::default_connection()?;
    if kind(connection.driver())? != about.database {
        return refused(format!(
            "The backup is of a {} database, and this Tollgate's is another kind. Set DATABASE_URL to an empty {0} \
             database.",
            about.database
        ));
    }
    let app = &laravel::config().app;
    let mut keys = app.key.iter().chain(&app.previous_keys);
    if !keys.any(|key| key_print(key) == about.key) {
        return refused(
            "This Tollgate's APP_KEY isn't the one the backup was made with, so the tokens in it couldn't be opened. \
             Put that APP_KEY in .env first.",
        );
    }
    let deliveries = work_dir.join(DELIVERIES);
    if let Some(patch) = another_delivery(&deliveries, &about)? {
        return refused(format!(
            "This Tollgate isn't empty: {} is a change another one delivered. Set TOLLGATE_WORK_DIR to a new folder, \
             or move that one away.",
            patch.display()
        ));
    }
    if let Some(table) = first_with_rows(&connection).await? {
        return refused(format!(
            "This Tollgate isn't empty: there is something in its table {table}. A backup only goes into an empty \
             one, so nothing is lost. How to put this one aside first: \
             https://github.com/yousefkadah/tollgate/blob/main/docs/SERVER.md#putting-one-back"
        ));
    }
    db::migrate().await?;
    let known = migrations().await?;
    if let Some(newer) = about.migrations.iter().find(|name| !known.contains(name)) {
        return refused(format!(
            "The backup was made by Tollgate {}, which is newer than this one ({}): this one doesn't know {newer}. \
             Update first.",
            about.version,
            env!("CARGO_PKG_VERSION")
        ));
    }
    put_back(&connection, &about, &unpacked.0).await?;
    // What an older one is missing.
    db::migrate().await?;
    fs::create_dir_all(&deliveries)?;
    for name in about.files.keys().filter(|name| name.starts_with(DELIVERIES)) {
        fs::copy(unpacked.0.join(name), work_dir.join(name))?;
    }
    settle(about).await
}

/// Reads what an unpacked backup says about itself, and checks that every file is as it was.
fn read(unpacked: &Path) -> Result<About, Problem> {
    let damaged = || Problem::Refused("The backup is damaged: what is in it isn't what was put in.".to_string());
    let about = unpacked.join(ABOUT);
    if !fs::symlink_metadata(&about).is_ok_and(|file| file.is_file()) {
        return refused("That is no backup of Tollgate.");
    }
    let about: serde_json::Value = serde_json::from_slice(&fs::read(&about)?).map_err(|_| damaged())?;
    if about["format"].as_u64().is_some_and(|format| format > FORMAT.into()) {
        return refused("The backup was made by a newer Tollgate than this one. Update first.");
    }
    let about: About = serde_json::from_value(about).map_err(|_| damaged())?;
    if digests(unpacked)? != about.files || !about.files.contains_key(dump_name(&about.database)) {
        return Err(damaged());
    }
    Ok(about)
}

/// The backup's database in place of the one just made, which has nothing in it.
async fn put_back(connection: &db::Connection, about: &About, unpacked: &Path) -> Result<(), Problem> {
    let dump = unpacked.join(dump_name(&about.database));
    if about.database == "sqlite" {
        let row = db::query!("SELECT file FROM pragma_database_list WHERE name = 'main'")
            .scalar::<String>()
            .await?;
        let Some(place) = row.filter(|file| !file.is_empty()).map(PathBuf::from) else {
            return refused("DATABASE_URL names a database that is in memory only.");
        };
        alone(connection).await?;
        connection.close().await;
        for beside in ["-wal", "-shm"] {
            let mut beside_it = place.clone().into_os_string();
            beside_it.push(beside);
            if let Err(error) = fs::remove_file(beside_it)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                return Err(error.into());
            }
        }
        fs::copy(&dump, &place)?;
        connection.disconnect();
        return Ok(());
    }
    // Together, so that none of them hangs on another.
    let tables = tables(connection).await?;
    if !tables.is_empty() {
        let names: Vec<_> = tables.iter().map(|table| format!("\"{table}\"")).collect();
        let drop = db::AssertSqlSafe(format!("DROP TABLE {}", names.join(", ")));
        connection.query(drop).unprepared().await?;
    }
    let address = postgres_address()?;
    let command = [
        "pg_restore",
        "--no-owner",
        "--no-acl",
        "--single-transaction",
        "--exit-on-error",
        "--dbname",
        &address.database,
        &dump.display().to_string(),
    ];
    run(address.on(Process::new(command)), "pg_restore").await?;
    connection.disconnect();
    Ok(())
}

/// Refuses a database file that something else has open, such as `tollgate serve`: that would go
/// on writing into the middle of the new one.
async fn alone(connection: &db::Connection) -> Result<(), Problem> {
    connection.close().await;
    connection.disconnect();
    // SQLite lets go of its journal only where nobody else has the file open.
    let journal = db::query!("PRAGMA journal_mode = DELETE").scalar::<String>().await;
    if !matches!(journal, Ok(Some(mode)) if mode == "delete") {
        return refused("Something else has this Tollgate's database open. Stop `tollgate serve` first.");
    }
    Ok(())
}

/// Leaves behind what was true only then: who was signed in, what was queued, and the runs that
/// were under way, whose sources aren't in a backup. Then Tollgate waits until someone says that
/// it is the one in use.
async fn settle(about: About) -> Result<Restored, Problem> {
    for table in ["sessions", "jobs", "cache", "cache_locks"] {
        db::table(table).delete().await?;
    }
    let why = "Tollgate was put back from a backup made while this run was under way. Start it again.";
    let ended = runs::end_unfinished(why).await?;
    // Also those of runs that had just ended, which would find nothing to go on with.
    let unfinished = db::table("workflow_runs").filter(col("finished_at").is_null());
    for workflow_run in unfinished.pluck::<RunId>("id").await? {
        workflow::cancel(workflow_run).reason(why).await?;
    }
    leave_numbers_out().await?;
    let mut unwatched = 0;
    for watch in TicketWatch::query().get().await? {
        // It is off even where its organization's journal can't say so, which is told below.
        if let Err(error) = marked_tickets::switch_off(watch, None).await {
            tracing::warn!(%error, "marked tickets no longer start, and the journal can't say so");
        }
        unwatched += 1;
    }
    let mut broken = Vec::new();
    for run in AgentRun::query().pluck(AgentRun::id).await? {
        if journal::verify(run).await.is_err() {
            broken.push(format!("run {run}"));
        }
    }
    for organization in Organization::all().await? {
        if journal::verify_organization(organization.id).await.is_err() {
            broken.push(format!("the organization {}", organization.name));
            continue;
        }
        let made = json!({ "version": about.version, "made_at": about.made_at, "runs_ended": ended });
        journal::record_organization(organization.id, "backup.restored", made).await?;
    }
    restorations::wait(&about.version, about.made_at).await?;
    Ok(Restored {
        people: User::query().count().await?,
        projects: Project::query().count().await?,
        runs: AgentRun::query().count().await?,
        about,
        ended,
        unwatched,
        broken,
    })
}

/// Has the next runs start at a number that no run after the backup had.
async fn leave_numbers_out() -> laravel::Result<()> {
    match db::default_connection()?.driver() {
        Driver::Postgres => {
            db::query!(
                "SELECT setval(pg_get_serial_sequence('agent_runs', 'id'), \
                 (SELECT COALESCE(MAX(id), 0) FROM agent_runs) + {LEFT_OUT})"
            )
            .select()
            .await?;
        }
        _ => {
            db::query!("DELETE FROM sqlite_sequence WHERE name = 'agent_runs'")
                .statement()
                .await?;
            db::query!(
                "INSERT INTO sqlite_sequence (name, seq) \
                 SELECT 'agent_runs', COALESCE(MAX(id), 0) + {LEFT_OUT} FROM agent_runs"
            )
            .statement()
            .await?;
        }
    }
    Ok(())
}

/// A delivered change in `deliveries` that isn't one of the backup's.
fn another_delivery(deliveries: &Path, about: &About) -> Result<Option<PathBuf>, Problem> {
    for patch in fs::read_dir(deliveries).into_iter().flatten() {
        let patch = patch?;
        let name = format!("{DELIVERIES}/{}", patch.file_name().to_string_lossy());
        if about.files.get(&name) != Some(&digest(&patch.path())?) {
            return Ok(Some(patch.path()));
        }
    }
    Ok(None)
}

/// The first table with something of someone's in it.
async fn first_with_rows(connection: &db::Connection) -> laravel::Result<Option<String>> {
    for table in tables(connection).await? {
        if !HOUSEKEEPING.contains(&table.as_str()) && db::table(table.clone()).exists().await? {
            return Ok(Some(table));
        }
    }
    Ok(None)
}

async fn tables(connection: &db::Connection) -> laravel::Result<Vec<String>> {
    let rows = match connection.driver() {
        Driver::Postgres => {
            db::query!("SELECT tablename::text AS name FROM pg_tables WHERE schemaname = current_schema() ORDER BY 1")
                .select()
                .await?
        }
        _ => {
            db::query!("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY 1")
                .select()
                .await?
        }
    };
    rows.iter().map(|row| row.try_get("name")).collect()
}

async fn migrations() -> laravel::Result<Vec<String>> {
    let rows = db::query!("SELECT migration FROM migrations ORDER BY migration")
        .select()
        .await?;
    rows.iter().map(|row| row.try_get("migration")).collect()
}

fn kind(driver: Driver) -> Result<&'static str, Problem> {
    match driver {
        Driver::Sqlite => Ok("sqlite"),
        Driver::Postgres => Ok("postgres"),
        _ => refused("Tollgate keeps its data in SQLite or Postgres."),
    }
}

fn dump_name(database: &str) -> &'static str {
    match database {
        "sqlite" => "database.sqlite",
        _ => "database.dump",
    }
}

fn is_delivery(name: &str) -> bool {
    name.strip_suffix(".patch")
        .is_some_and(|run| !run.is_empty() && run.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Tells one key from another. The key is 32 random bytes, so nobody finds it from this.
fn key_print(key: &str) -> String {
    let mut hash = FieldHasher::new("tollgate.backup-key.v1");
    hash.text(key);
    hash.finish().to_hex()
}

fn postgres_address() -> Result<postgres::Address, Problem> {
    let database = &laravel::config().database;
    let source = database.connections.get(&database.default).map(|config| &config.source);
    match source {
        Some(Source::Url(url)) => Ok(postgres::Address::read(url)?),
        _ => refused("Set DATABASE_URL to the database's address."),
    }
}

/// Every file under `dir` but what it says about itself, by its SHA-256. Anything that is no
/// plain file, or has a name no backup has, is an error.
fn digests(dir: &Path) -> Result<BTreeMap<String, String>, Problem> {
    let mut files = BTreeMap::new();
    let mut read = |path: &Path, name: String| -> Result<(), Problem> {
        if !fs::symlink_metadata(path)?.is_file() {
            return refused(format!("The backup has something in it that no backup has: {name}."));
        }
        files.insert(name, digest(path)?);
        Ok(())
    };
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == ABOUT {
            continue;
        }
        if name != DELIVERIES || !entry.file_type()?.is_dir() {
            read(&entry.path(), name)?;
            continue;
        }
        for patch in fs::read_dir(entry.path())? {
            let patch = patch?;
            let name = patch.file_name().to_string_lossy().into_owned();
            if !is_delivery(&name) {
                return refused(format!("The backup has something in it that no backup has: {name}."));
            }
            read(&patch.path(), format!("{DELIVERIES}/{name}"))?;
        }
    }
    Ok(files)
}

/// A file's SHA-256, read in parts because a database may be large.
fn digest(path: &Path) -> std::io::Result<String> {
    let (mut file, mut hash, mut part) = (fs::File::open(path)?, Sha256::new(), vec![0; 1 << 16]);
    loop {
        let read = file.read(&mut part)?;
        if read == 0 {
            return Ok(hash.finalize().to_hex());
        }
        hash.update(&part[..read]);
    }
}

/// Runs one of the programs a backup needs, and says what it said if it fails.
async fn run(process: Process, name: &str) -> Result<(), Problem> {
    match process.forever().quietly().run().await {
        Ok(result) if result.successful() => Ok(()),
        Ok(result) => refused(format!("{name} failed: {}", result.error_output().trim())),
        Err(error) => refused(format!("{name} couldn't be started. Is it installed? {error}")),
    }
}

/// A folder only this user can read, for a backup that is being made or put back. It goes with
/// it, also when that fails.
struct Unfinished(PathBuf);

impl Unfinished {
    fn new(beside: &Path) -> std::io::Result<Unfinished> {
        // What a computer that was switched off meanwhile left behind.
        for entry in fs::read_dir(beside)?.flatten() {
            let ours = entry.file_name().to_string_lossy().starts_with(UNFINISHED);
            let old = entry
                .metadata()
                .and_then(|entry| entry.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age.as_secs() > 24 * 60 * 60));
            if ours && old {
                fs::remove_dir_all(entry.path())?;
            }
        }
        let nanos = laravel::now().timestamp().as_nanosecond();
        let dir = beside.join(format!("{UNFINISHED}{}-{nanos}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&dir)?;
        Ok(Unfinished(dir))
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            tracing::warn!(%error, "could not remove an unfinished backup");
        }
    }
}
