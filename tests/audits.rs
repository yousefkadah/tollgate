//! Acceptance (V3): two weeks after a delivered change merges, Tollgate reads the branch
//! it merged into and records whether the approved change is still there, was reworked or
//! was reverted. The metrics page sets that against each change's risk band and factors,
//! for the chief engineer to act on through a rule change.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use app::actions::{audits, journal};
use app::integrations::{DeliveryRecord, Outcome, OutcomeState, Review};
use app::models::{
    AgentRun, CodeHost, Integration, Organization, Project, Provider, Role, RunEvent, RunMode, RunStatus, User,
};
use app::support::artifacts::{StoredAssessment, StoredAudit, StoredAuditedFile, StoredFactor};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

use common::{IMAGE, Scratch, git, git_output, github, member, unique_dir};

/// Long enough that an edit at its end is outside the context of a change near its start.
const LIB: &str =
    "pub fn add(a: i32, b: i32) -> i32 {\n    a - b\n}\n\n// one\n// two\n// three\n// four\n// five\n// six\n";

/// A code host serving repositories over `file://`, and the organization's integration
/// with it.
struct Host {
    organization: Organization,
    engineer: User,
    account: Integration,
    dir: PathBuf,
}

impl Host {
    async fn new(scratch: &mut Scratch) -> laravel::Result<Host> {
        let organization = Organization::factory().create().await?;
        let engineer = member(&organization, Role::Engineer).await?;
        let dir = scratch.keep(unique_dir("host"));
        let account = create!(Integration {
            organization_id: organization.id,
            provider: Provider::Github,
            settings: json!({ "url": format!("file://{}", dir.display()), "api_url": github::API }),
            token: github::TOKEN,
        })
        .await?;
        Ok(Host {
            organization,
            engineer,
            account,
            dir,
        })
    }

    /// A project whose repository `acme/{name}` merged the approved change on `main`
    /// `days` ago. Returns the run that delivered it and a clone to push later commits from.
    async fn merged(&self, scratch: &mut Scratch, name: &str, days: i64) -> laravel::Result<(AgentRun, PathBuf)> {
        let work = scratch.keep(unique_dir("clone"));
        fs::create_dir_all(work.join("src")).unwrap();
        fs::write(work.join("src/lib.rs"), LIB).unwrap();
        fs::write(work.join("README.md"), "demo\n").unwrap();
        git(&work, &["init", "--quiet", "--initial-branch=main"]);
        git(&work, &["add", "--all"]);
        git(&work, &["commit", "--quiet", "-m", "start"]);
        let base = git_output(&work, &["rev-parse", "HEAD"]);

        fs::write(work.join("src/lib.rs"), LIB.replacen("a - b", "a + b", 1)).unwrap();
        fs::write(work.join("src/sub.rs"), "pub fn sub(a: i32, b: i32) -> i32 { a - b }\n").unwrap();
        git(&work, &["add", "--all"]);
        git(&work, &["commit", "--quiet", "-m", "Fix add"]);
        let delivered = git_output(&work, &["rev-parse", "HEAD"]);
        let patch = diff(&work, &base, &delivered);

        let bare = self.dir.join(format!("acme/{name}.git"));
        fs::create_dir_all(bare.parent().unwrap()).unwrap();
        git(&work, &["clone", "--quiet", "--bare", ".", bare.to_str().unwrap()]);
        git(&work, &["remote", "add", "host", bare.to_str().unwrap()]);

        let project = create!(Project {
            organization_id: self.organization.id,
            name,
            code_host: CodeHost::Github,
            integration_id: Some(self.account.id),
            repo: format!("acme/{name}"),
            default_branch: "main",
            data_class: "internal",
            image: IMAGE,
            agent_command: vec!["true".to_string()],
        })
        .await?;
        let run = delivered_run(&project, &self.engineer, &delivered, patch, days).await?;
        Ok((run, work))
    }
}

fn diff(work: &Path, from: &str, to: &str) -> Vec<u8> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(work)
        .args(["diff", "--binary", "--full-index", from, to])
        .output()
        .unwrap();
    assert!(output.status.success());
    output.stdout
}

/// Commits `edit` in `work` and pushes it to the host's `main`.
fn later(work: &Path, edit: impl FnOnce(&Path)) {
    edit(work);
    git(work, &["add", "--all"]);
    git(work, &["commit", "--quiet", "--allow-empty", "-m", "later"]);
    git(work, &["push", "--quiet", "host", "main"]);
}

fn days_ago(days: i64) -> Timestamp {
    Timestamp::from_second(Timestamp::now().as_second() - days * 86_400).unwrap()
}

/// A low-risk assessment, as the run page stored it when the candidate was proposed.
fn assessed(score: u32, tier: &str, factors: &[&str]) -> Review {
    Review {
        risk: Some(StoredAssessment {
            model: "tollgate.risk.v1".into(),
            score,
            tier: tier.into(),
            factors: factors
                .iter()
                .map(|name| StoredFactor {
                    name: name.to_string(),
                    points: 1,
                    reason: format!("{name}."),
                    paths: Vec::new(),
                })
                .collect(),
            requirements: Vec::new(),
            reviews: Vec::new(),
        }),
        ..Review::default()
    }
}

async fn delivered_run(
    project: &Project,
    engineer: &User,
    commit: &str,
    patch: Vec<u8>,
    merged_days_ago: i64,
) -> laravel::Result<AgentRun> {
    let run = create!(AgentRun {
        project_id: project.id,
        requested_by_id: engineer.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Delivered,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        patch: Some(patch),
        patch_tree: Some("a".repeat(64)),
        review: Some(Json(assessed(3, "low", &["files"]))),
        delivery: Some(Json(DeliveryRecord {
            ready: false,
            provider: Provider::Github,
            branch: "tollgate/run".into(),
            commit: commit.to_string(),
            url: "https://github.test/acme/demo/pull/5".into(),
            number: Some(5),
        })),
        outcome: Some(Json(Outcome {
            state: OutcomeState::Merged,
            at: days_ago(merged_days_ago),
            head: Some(commit.to_string()),
        })),
    })
    .await?;
    journal::record(&run, "delivered", json!({ "commit": commit })).await?;
    Ok(run)
}

async fn audit_of(run: &AgentRun) -> laravel::Result<Option<StoredAudit>> {
    Ok(AgentRun::find_or_fail(run.id).await?.audit.map(|audit| audit.0))
}

async fn last_event(run: &AgentRun) -> laravel::Result<RunEvent> {
    Ok(RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id))
        .order_by(RunEvent::seq.desc())
        .first()
        .await?
        .expect("an event"))
}

fn fates(audit: &StoredAudit) -> Vec<(&str, &str)> {
    audit
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.fate.as_str()))
        .collect()
}

// Acceptance: a merge two weeks old is audited once, on the branch it merged into. An
// unrelated commit leaves the change kept, a revert reverts it, and an edit to a line it
// changed reworks it. Each audit is in the run's journal, with the commit it read.
#[laravel::test(app = common::app_with_local_remotes)]
async fn a_merged_change_is_audited_once_two_weeks_after_its_merge(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let host = Host::new(&mut scratch).await?;
    let (kept, work) = host.merged(&mut scratch, "kept", 15).await?;
    later(&work, |dir| {
        fs::write(dir.join("README.md"), "demo, documented\n").unwrap();
        fs::write(
            dir.join("src/lib.rs"),
            LIB.replacen("a - b", "a + b", 1).replace("// six", "// 6"),
        )
        .unwrap();
    });
    let (reverted, work) = host.merged(&mut scratch, "reverted", 20).await?;
    later(&work, |dir| git(dir, &["revert", "--no-commit", "HEAD"]));
    let reverted_tip = git_output(&work, &["rev-parse", "HEAD"]);
    let (reworked, work) = host.merged(&mut scratch, "reworked", 14).await?;
    later(&work, |dir| {
        fs::write(dir.join("src/lib.rs"), LIB.replacen("a - b", "a.wrapping_add(b)", 1)).unwrap()
    });
    let (recent, _) = host.merged(&mut scratch, "recent", 3).await?;
    let (too_old, _) = host.merged(&mut scratch, "too-old", 120).await?;
    let (closed, _) = host.merged(&mut scratch, "closed", 30).await?;
    let mut closed = closed;
    update!(closed {
        outcome: Some(Json(Outcome {
            state: OutcomeState::Closed,
            at: days_ago(30),
            head: None,
        })),
    })
    .await?;

    let checked = audits::check().await?;
    assert!(checked.failed.is_empty(), "{:?}", checked.failed);
    assert_eq!(
        (checked.audited, checked.kept, checked.reworked, checked.reverted),
        (3, 1, 1, 1)
    );

    let audit = audit_of(&kept).await?.expect("audited");
    assert_eq!(audit.fate, "kept");
    assert_eq!(fates(&audit), [("src/lib.rs", "kept"), ("src/sub.rs", "kept")]);
    assert_eq!((audit.branch.as_str(), audit.days_after_merge), ("main", 15));

    let audit = audit_of(&reverted).await?.expect("audited");
    assert_eq!(audit.fate, "reverted");
    assert_eq!(audit.tip, reverted_tip, "the branch's tip when it was audited");
    assert_eq!(fates(&audit), [("src/lib.rs", "undone"), ("src/sub.rs", "undone")]);

    let audit = audit_of(&reworked).await?.expect("audited");
    assert_eq!(audit.fate, "reworked");
    assert_eq!(fates(&audit), [("src/lib.rs", "changed"), ("src/sub.rs", "kept")]);
    let event = last_event(&reworked).await?;
    assert_eq!(event.kind, "delivery.audited");
    let payload: Value = serde_json::from_str(&event.payload).unwrap();
    assert_eq!(payload["fate"], json!("reworked"));
    assert_eq!(payload["not_kept"], json!(["src/lib.rs"]));
    assert_eq!(payload["tip"], json!(audit.tip));
    journal::verify(reworked.id).await?;

    for run in [&recent, &too_old, &closed] {
        assert!(audit_of(run).await?.is_none(), "run {} isn't due", run.id);
        assert_eq!(last_event(run).await?.kind, "delivered");
    }

    let again = audits::check().await?;
    assert_eq!(again.audited, 0, "each change is audited once");
    assert_eq!(
        RunEvent::query()
            .filter(RunEvent::agent_run_id.eq(kept.id) & RunEvent::kind.eq("delivery.audited"))
            .count()
            .await?,
        1
    );
    Ok(())
}

// A host that can't be read leaves the audit for the next check, says why without the
// token, and adds nothing to the journal.
#[laravel::test(app = common::app_with_local_remotes)]
async fn an_audit_the_host_cannot_answer_waits_for_the_next_check(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let host = Host::new(&mut scratch).await?;
    let (run, _) = host.merged(&mut scratch, "gone", 15).await?;
    let bare = host.dir.join("acme/gone.git");
    let moved = host.dir.join("acme/moved.git");
    fs::rename(&bare, &moved).unwrap();

    let checked = audits::check().await?;
    assert_eq!(checked.audited, 0);
    assert_eq!(checked.failed.len(), 1);
    let (failed, why) = &checked.failed[0];
    assert_eq!(*failed, run.id);
    assert!(!why.contains(github::TOKEN), "{why}");
    assert!(audit_of(&run).await?.is_none());
    assert_eq!(last_event(&run).await?.kind, "delivered");

    fs::rename(&moved, &bare).unwrap();
    let checked = audits::check().await?;
    assert_eq!((checked.audited, checked.kept), (1, 1));
    Ok(())
}

/// A run audited `days` ago, in `band`, with what became of it.
async fn audited(
    project: &Project,
    engineer: &User,
    band: Option<(&str, u32, &[&str])>,
    fate: &str,
    days: i64,
) -> laravel::Result<AgentRun> {
    let files = match fate {
        "kept" => vec![("src/lib.rs", "kept")],
        "reverted" => vec![("src/lib.rs", "undone")],
        _ => vec![("src/lib.rs", "changed"), ("src/billing/plan.rs", "kept")],
    };
    create!(AgentRun {
        project_id: project.id,
        requested_by_id: engineer.id,
        ticket: format!("Change {fate}"),
        mode: RunMode::Build,
        status: RunStatus::Delivered,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        review: band.map(|(tier, score, factors)| Json(assessed(score, tier, factors))),
        audited_at: days_ago(days),
        audit: Some(Json(StoredAudit {
            fate: fate.into(),
            files: files
                .into_iter()
                .map(|(path, fate)| StoredAuditedFile {
                    path: path.into(),
                    fate: fate.into(),
                })
                .collect(),
            branch: "main".into(),
            tip: "b".repeat(40),
            days_after_merge: 14,
        })),
    })
    .await
}

// Acceptance: the metrics page shows what became of audited changes in each risk band and
// with each factor, lists the ones not kept, and says when the score isn't telling
// risky changes apart, for the chief engineer to act on through a rule change.
#[laravel::test(app = common::app)]
async fn the_metrics_page_sets_what_became_of_changes_against_their_risk(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let project = common::project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    let low: Option<(&str, u32, &[&str])> = Some(("low", 4, &["files", "size"]));
    let high: Option<(&str, u32, &[&str])> = Some(("high", 60, &["files", "sensitive"]));
    for _ in 0..7 {
        audited(&project, &engineer, low, "kept", 2).await?;
    }
    for _ in 0..2 {
        audited(&project, &engineer, low, "reworked", 3).await?;
    }
    let reverted = audited(&project, &engineer, low, "reverted", 1).await?;
    for _ in 0..8 {
        audited(&project, &engineer, high, "kept", 4).await?;
    }
    for _ in 0..2 {
        audited(&project, &engineer, high, "reworked", 5).await?;
    }
    audited(&project, &engineer, None, "kept", 6).await?;
    // Audited before the window: not counted.
    audited(&project, &engineer, high, "reverted", 45).await?;

    let metrics = "organizations.0.metrics.audits";
    app.get("/metrics")
        .acting_as(&chief)
        .await
        .assert_ok()
        .assert_inertia()
        .equals(&format!("{metrics}.after_days"), 14)
        .satisfies(&format!("{metrics}.bands"), |bands: Value| {
            bands
                == json!([
                    { "band": "low", "audited": 10, "kept": 7, "reworked": 2, "reverted": 1 },
                    { "band": "medium", "audited": 0, "kept": 0, "reworked": 0, "reverted": 0 },
                    { "band": "high", "audited": 10, "kept": 8, "reworked": 2, "reverted": 0 },
                    { "band": "unscored", "audited": 1, "kept": 1, "reworked": 0, "reverted": 0 },
                ])
        })
        .satisfies(&format!("{metrics}.factors"), |factors: Value| {
            factors
                == json!([
                    { "factor": "files", "audited": 20, "not_kept": 5 },
                    { "factor": "sensitive", "audited": 10, "not_kept": 2 },
                    { "factor": "size", "audited": 10, "not_kept": 3 },
                ])
        })
        .equals(&format!("{metrics}.not_kept.0.run_id"), reverted.id)
        .equals(&format!("{metrics}.not_kept.0.fate"), "reverted")
        .equals(&format!("{metrics}.not_kept.0.band"), "low")
        .equals(&format!("{metrics}.not_kept.0.score"), 4)
        .satisfies(&format!("{metrics}.not_kept.0.paths"), |paths: Value| {
            paths == json!(["src/lib.rs"])
        })
        .satisfies(&format!("{metrics}.not_kept"), |listed: Value| {
            listed.as_array().unwrap().len() == 5
        })
        .equals(
            &format!("{metrics}.signal"),
            "Low-risk changes were reworked or reverted at least as often as high-risk ones \
             (30% against 20%), so the score isn't telling them apart. The changes below show \
             which paths to mark sensitive or give a reviewer or a path requirement.",
        );

    // Once high-risk changes fare worse, the score is doing its job and there is nothing to say.
    for _ in 0..3 {
        audited(&project, &engineer, high, "reverted", 1).await?;
    }
    app.get("/metrics")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals(&format!("{metrics}.bands.2.audited"), 13)
        .satisfies(&format!("{metrics}.signal"), |signal: Value| signal.is_null());

    app.get(format!("/runs/{}", reverted.id))
        .acting_as(&engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("run.audit.fate", "reverted")
        .equals("run.audit.files.0.fate", "undone");
    Ok(())
}

// Too few audited changes in a band to compare says nothing.
#[laravel::test(app = common::app)]
async fn a_band_with_few_audits_is_not_compared(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let project = common::project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    let low: Option<(&str, u32, &[&str])> = Some(("low", 4, &["files"]));
    let high: Option<(&str, u32, &[&str])> = Some(("high", 60, &["files"]));
    for _ in 0..9 {
        audited(&project, &engineer, low, "reverted", 1).await?;
    }
    for _ in 0..20 {
        audited(&project, &engineer, high, "kept", 1).await?;
    }
    app.get("/metrics")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("organizations.0.metrics.audits.bands.0.audited", 9)
        .satisfies("organizations.0.metrics.audits.signal", |signal: Value| {
            signal.is_null()
        });
    Ok(())
}
