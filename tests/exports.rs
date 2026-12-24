mod common;

use app::actions::evidence::{self, Envelope, SigningKey};
use app::actions::{journal, rules, tokens};
use app::integrations::exports::s3;
use app::models::{
    AgentRun, ExportDestination, Organization, OrganizationEvent, Role, RuleLevel, RuleSet, RunEvent, RunMode,
    RunStatus, Scope,
};
use app::notifications;
use app::workflows::RunAgent;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::db::{self, col};
use laravel::http::Method;
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;
use tollgate_core::hash::{Digest, sha256};
use tollgate_core::journal::Event;

use common::{AwaitingApproval, Scratch, awaiting_approval, member, org_rules};

const ENDPOINT: &str = "https://splunk.example.com:8088/services/collector/event";
const HEC_TOKEN: &str = "hec-3f9a1c7e-5b2d-4e8f-9a6b-0c1d2e3f4a5b";
const SECRET: &str = "tollgate_whsec_9c41f0a2b7e64d18a3c5e0f7b2d9416c";
const TASK: &str = "Fix add TASK-MARKER-7f3a";
const PATCH_LINE: &str = "i32 { a + b }";
const SECRET_KEY: &str = "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY";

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

/// Approves the fixture's change, which delivers it and issues its evidence.
async fn deliver(app: &Application, fixture: &AwaitingApproval) -> laravel::Result<AgentRun> {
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
    Ok(run)
}

/// The records a Splunk HTTP Event Collector request carries, in order.
fn splunk_records(request: &Request) -> Vec<Value> {
    String::from_utf8_lossy(request.body())
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let envelope: Value = serde_json::from_str(line).expect("each line is one event");
            assert_eq!(envelope["source"], "tollgate");
            envelope["event"].clone()
        })
        .collect()
}

/// A chain of exported journal records, as a receiver rebuilds it to check.
fn chain<'a>(records: impl Iterator<Item = &'a Value>) -> Vec<Event> {
    records
        .map(|record| {
            assert_eq!(record["key"], record["hash"], "a journal record is keyed by its hash");
            Event {
                seq: record["seq"].as_u64().unwrap(),
                kind: record["kind"].as_str().unwrap().to_string(),
                payload: record["payload"].as_str().unwrap().to_string(),
                prev: Digest::from_hex(record["prev_hash"].as_str().unwrap()).unwrap(),
                hash: Digest::from_hex(record["hash"].as_str().unwrap()).unwrap(),
            }
        })
        .collect()
}

fn refused(status: u16) -> bool {
    (300..500).contains(&status)
}

#[laravel::test(app = signing_app)]
async fn a_runs_journal_its_evidence_and_rule_approvals_reach_the_siem_in_order_signed_and_chained(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("splunk.example.com*", client::sequence().push(503).when_empty(200));
    let mut scratch = Scratch::new();
    let fixture = Box::pin(awaiting_approval(&mut scratch)).await?;
    // The run was journaled with the fixture's task; evidence is issued after this, with this one.
    let first_task = fixture.run.ticket.clone();
    let mut run = fixture.run.clone();
    update!(run { ticket: TASK }).await?;
    let organization = fixture.organization.clone();
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let auditor = member(&organization, Role::Auditor).await?;
    let (_, token) = tokens::issue(&chief, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns], 30).await?;

    // Only a chief engineer, in a browser, adds a destination.
    let url = format!("/organizations/{}/exports", organization.id);
    let form = [
        ("kind", "splunk"),
        ("name", "Security SIEM"),
        ("endpoint", ENDPOINT),
        ("credential", HEC_TOKEN),
        ("secret", SECRET),
    ];
    for user in [&fixture.engineer, &approver, &auditor] {
        app.post(&url).acting_as(user).form(form).await.assert_forbidden();
    }
    app.post(&url).token(&token).form(form).await.assert_forbidden();
    for bad in [
        [
            ("kind", "splunk"),
            ("name", "Security SIEM"),
            ("endpoint", "http://splunk.example.com/services/collector/event"),
            ("credential", HEC_TOKEN),
            ("secret", SECRET),
        ],
        [
            ("kind", "splunk"),
            ("name", "Security SIEM"),
            ("endpoint", ENDPOINT),
            ("credential", ""),
            ("secret", SECRET),
        ],
        [
            ("kind", "splunk"),
            ("name", "Security SIEM"),
            ("endpoint", ENDPOINT),
            ("credential", HEC_TOKEN),
            ("secret", "short"),
        ],
        [
            ("kind", "splunk"),
            ("name", "Security SIEM"),
            (
                "endpoint",
                "https://user:pass@splunk.example.com/services/collector/event",
            ),
            ("credential", HEC_TOKEN),
            ("secret", SECRET),
        ],
    ] {
        let status = app.post(&url).acting_as(&chief).form(bad).await.status().as_u16();
        assert!(refused(status), "{bad:?}: {status}");
    }
    assert_eq!(ExportDestination::query().count().await?, 0);
    app.post(&url).acting_as(&chief).form(form).await.assert_redirect();
    let destination = ExportDestination::first_where(ExportDestination::organization_id.eq(organization.id))
        .await?
        .expect("the destination was added");

    // Its credentials are stored encrypted.
    for column in ["credential", "secret"] {
        let stored: Option<String> = db::table("export_destinations")
            .filter(col("id").eq(destination.id))
            .value(column)
            .await?;
        let stored = stored.expect("stored");
        assert!(
            !stored.contains(HEC_TOKEN) && !stored.contains(SECRET),
            "{column} is stored in the clear"
        );
    }

    // The SIEM is down: the first delivery fails and nothing moves on.
    app.travel(1.minutes());
    app.command("tollgate:export").await.assert_successful();
    let failing = ExportDestination::find_or_fail(destination.id).await?;
    assert_eq!(failing.failures, 1);
    assert!(
        failing.last_error.as_deref().is_some_and(|error| error.contains("503")),
        "{:?}",
        failing.last_error
    );
    assert_eq!(failing.exported, 0);
    assert!(failing.next_attempt_at.is_some());
    assert_eq!(http.sent().len(), 1);

    // A destination that is down never holds up a run, or a rule change.
    let run = Box::pin(deliver(&app, &fixture)).await?;
    let set = RuleSet::first_where(RuleSet::organization_id.eq(organization.id))
        .await?
        .expect("the fixture's organization rules");
    let tighter = app::models::RuleDocument {
        max_changed_files: Some(10),
        ..org_rules()
    };
    let version = rules::propose(&set, &chief, tighter, false).await?;
    let version = rules::activate(version, &approver).await?;

    // The retry waits for its turn.
    app.travel(30.seconds());
    app.command("tollgate:export").await.assert_successful();
    assert_eq!(http.sent().len(), 1);

    app.travel(2.minutes());
    app.command("tollgate:export").await.assert_successful();
    let caught_up = ExportDestination::find_or_fail(destination.id).await?;
    assert_eq!(caught_up.failures, 0, "{:?}", caught_up.last_error);
    assert_eq!(caught_up.last_error, None);

    let recorded = http.recorded();
    assert!(recorded.len() >= 2);
    for (request, _) in &recorded {
        // Signed, and authenticated with the collector's token.
        assert_eq!(request.method(), Method::POST);
        assert_eq!(request.url(), ENDPOINT);
        assert!(request.has_header("authorization", &format!("Splunk {HEC_TOKEN}")));
        let signature = request.header("tollgate-signature").expect("signed");
        let timestamp: i64 = signature
            .strip_prefix("t=")
            .and_then(|rest| rest.split(',').next())
            .and_then(|t| t.parse().ok())
            .expect("a timestamp");
        assert_eq!(signature, notifications::signature(SECRET, timestamp, request.body()));
        // Nothing sent holds the task, the patch, the collector's token, the signing
        // secret or an API token.
        let body = String::from_utf8_lossy(request.body());
        for leak in [
            TASK,
            "TASK-MARKER",
            first_task.as_str(),
            PATCH_LINE,
            HEC_TOKEN,
            SECRET,
            token.as_str(),
        ] {
            assert!(!body.contains(leak), "a delivery holds {leak:?}");
        }
    }

    // A repeat carries the same key: the record the failed delivery held went again.
    let failed: Vec<Value> = splunk_records(&recorded[0].0);
    let records: Vec<Value> = recorded
        .iter()
        .skip(1)
        .filter(|(_, response)| response.status() == 200)
        .flat_map(|(request, _)| splunk_records(request))
        .collect();
    assert!(!failed.is_empty());
    for record in &failed {
        assert!(records.iter().any(|sent| sent["key"] == record["key"]), "{record}");
    }
    assert_eq!(caught_up.exported, i64::try_from(records.len())?);

    // The run's journal arrives whole and in order, and verifies as a chain.
    let journal_records: Vec<&Value> = records
        .iter()
        .filter(|record| record["type"] == "journal_event" && record["run"]["id"] == run.id)
        .collect();
    let events = chain(journal_records.iter().copied());
    assert_eq!(
        events.len(),
        RunEvent::query()
            .filter(RunEvent::agent_run_id.eq(run.id))
            .count()
            .await? as usize
    );
    let head = tollgate_core::journal::verify(&events).expect("the exported journal verifies");
    assert_eq!(head.to_hex(), journal::verify(run.id).await?);
    assert_eq!(journal_records[0]["organization"]["id"], organization.id);
    assert_eq!(journal_records[0]["run"]["project"], "demo");

    // The signed evidence goes with it, after the event that issued it.
    let position = |predicate: &dyn Fn(&Value) -> bool| records.iter().position(predicate).unwrap();
    let issued = position(&|record| record["type"] == "journal_event" && record["kind"] == "evidence.issued");
    let statement = position(&|record| record["type"] == "evidence" && record["run"]["id"] == run.id);
    assert!(statement > issued);
    let envelope: Envelope = serde_json::from_value(records[statement]["envelope"].clone())?;
    assert_eq!(records[statement]["key"], envelope.digest());
    assert!(
        records[issued]["payload"]
            .as_str()
            .unwrap()
            .contains(&envelope.digest())
    );
    let key = SigningKey::parse(key())?;
    assert!(evidence::open(&envelope, key.public_key()).is_ok());

    // So do the organization's own events, as a chain of their own: the token that started
    // the run, adding the destination, and the rule version proposed and put in force.
    let organization_records: Vec<&Value> = records
        .iter()
        .filter(|record| record["type"] == "organization_event")
        .collect();
    let kinds: Vec<&str> = organization_records
        .iter()
        .map(|record| record["kind"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "token.created",
            "export.added",
            "rule_version.proposed",
            "rule_version.approved"
        ]
    );
    tollgate_core::journal::verify(&chain(organization_records.iter().copied())).expect("the organization's chain");
    let approved: Value = serde_json::from_str(organization_records[3]["payload"].as_str().unwrap())?;
    assert_eq!(approved["version"]["fingerprint"], version.fingerprint);
    assert_eq!(approved["version"]["status"], "active");
    assert_eq!(approved["by"]["id"], approver.id);
    assert_eq!(
        OrganizationEvent::query()
            .filter(OrganizationEvent::organization_id.eq(organization.id))
            .count()
            .await?,
        4
    );

    // Nothing new, nothing sent.
    let sent = http.sent().len();
    app.travel(1.minutes());
    app.command("tollgate:export").await.assert_successful();
    assert_eq!(http.sent().len(), sent);

    // The console shows how far each destination has got, and never its credentials;
    // auditors may look, engineers and API tokens may not.
    let response = app.get("/exports").acting_as(&chief).await;
    let page = response.assert_ok();
    let inertia = page.assert_inertia();
    assert_eq!(
        inertia.prop("organizations.0.destinations.0.exported"),
        Some(&json!(records.len()))
    );
    assert_eq!(inertia.prop("organizations.0.destinations.0.pending"), Some(&json!(0)));
    assert_eq!(inertia.prop("organizations.0.canManage"), Some(&json!(true)));
    let text = page.text();
    assert!(!text.contains(HEC_TOKEN) && !text.contains(SECRET));
    app.get("/exports")
        .acting_as(&auditor)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("organizations.0.destinations", 1);
    app.get("/exports")
        .acting_as(&fixture.engineer)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("organizations", 0);
    app.get("/exports").token(&token).await.assert_forbidden();

    // Removing a destination is recorded too.
    let remove = format!("/exports/{}", destination.id);
    app.delete(&remove)
        .acting_as(&fixture.engineer)
        .await
        .assert_forbidden();
    app.delete(&remove).token(&token).await.assert_forbidden();
    app.delete(&remove).acting_as(&chief).await.assert_redirect();
    assert_eq!(ExportDestination::query().count().await?, 0);
    let last = OrganizationEvent::query()
        .filter(OrganizationEvent::organization_id.eq(organization.id))
        .order_by(OrganizationEvent::seq.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!(last.kind, "export.removed");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn objects_in_a_bucket_are_signed_and_locked_for_the_retention_period(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("s3.example.com*", client::sequence().push(500).when_empty(200));
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let (_, token) = tokens::issue(&chief, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns], 30).await?;
    let url = format!("/organizations/{}/exports", organization.id);
    let form = [
        ("kind", "s3"),
        ("name", "Audit bucket"),
        ("endpoint", "https://s3.example.com"),
        ("region", "eu-west-1"),
        ("bucket", "audit-log"),
        ("prefix", "tollgate/"),
        ("access_key_id", "AKIDEXAMPLE"),
        ("credential", SECRET_KEY),
        ("object_lock", "compliance"),
    ];

    // Locking objects needs a retention period, which only a chief engineer sets.
    let status = app.post(&url).acting_as(&chief).form(form).await.status().as_u16();
    assert!(refused(status), "{status}");
    assert_eq!(ExportDestination::query().count().await?, 0);
    let retention = format!("/organizations/{}/retention", organization.id);
    app.put(&retention)
        .acting_as(&engineer)
        .form([("days", "400")])
        .await
        .assert_forbidden();
    app.put(&retention)
        .token(&token)
        .form([("days", "400")])
        .await
        .assert_forbidden();
    for days in ["0", "40000", "a year"] {
        let status = app
            .put(&retention)
            .acting_as(&chief)
            .form([("days", days)])
            .await
            .status()
            .as_u16();
        assert!(refused(status), "{days}: {status}");
    }
    app.put(&retention)
        .acting_as(&chief)
        .form([("days", "400")])
        .await
        .assert_redirect();
    assert_eq!(
        Organization::find_or_fail(organization.id).await?.retention_days,
        Some(400)
    );
    for bad in [("bucket", "Audit Log"), ("region", "eu west"), ("prefix", "../x/")] {
        let mut form = form;
        for field in form.iter_mut() {
            if field.0 == bad.0 {
                field.1 = bad.1;
            }
        }
        let status = app.post(&url).acting_as(&chief).form(form).await.status().as_u16();
        assert!(refused(status), "{bad:?}: {status}");
    }
    app.post(&url).acting_as(&chief).form(form).await.assert_redirect();

    // While a bucket locks objects, the retention period can't be cleared.
    let status = app
        .put(&retention)
        .acting_as(&chief)
        .form([("days", "")])
        .await
        .status()
        .as_u16();
    assert!(refused(status), "{status}");
    assert_eq!(
        Organization::find_or_fail(organization.id).await?.retention_days,
        Some(400)
    );

    let set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: "Organization rules",
    })
    .await?;
    rules::propose(&set, &chief, org_rules(), false).await?;

    app.travel(1.minutes());
    app.command("tollgate:export").await.assert_successful();
    app.travel(2.minutes());
    app.command("tollgate:export").await.assert_successful();
    let destination = ExportDestination::first_where(ExportDestination::organization_id.eq(organization.id))
        .await?
        .unwrap();
    assert_eq!(destination.failures, 0, "{:?}", destination.last_error);

    let sent = http.sent();
    assert_eq!(sent.len(), 2, "one failed write and its retry");
    // A retry writes the same object.
    assert_eq!(sent[0].url(), sent[1].url());
    let prefix = format!("https://s3.example.com/audit-log/tollgate/{}/", organization.id);
    assert!(
        sent[1].url().starts_with(&prefix) && sent[1].url().ends_with(".ndjson"),
        "{}",
        sent[1].url()
    );
    let retain_until = (laravel::now() + 400.days()).format("%Y-%m-%d").to_string();
    for request in &sent {
        assert_eq!(request.method(), Method::PUT);
        let body = request.body();
        assert!(request.has_header("x-amz-object-lock-mode", "COMPLIANCE"));
        assert!(request.header("x-amz-object-lock-retain-until-date").is_some());
        assert!(request.has_header("x-amz-content-sha256", &sha256(body).to_hex()));
        assert!(request.has_header("x-amz-checksum-sha256", &STANDARD.encode(sha256(body).0)));
        let date = request.header("x-amz-date").expect("dated");
        let authorization = request.header("authorization").expect("signed");
        assert!(
            authorization.starts_with(&format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/{}/eu-west-1/s3/aws4_request, SignedHeaders=",
                &date[..8]
            )),
            "{authorization}"
        );
        assert!(authorization.contains("x-amz-object-lock-retain-until-date"));
        for (name, value) in request.headers() {
            assert!(!value.to_str().unwrap_or_default().contains(SECRET_KEY), "{name}");
        }
        let text = String::from_utf8_lossy(body);
        assert!(!text.contains(SECRET_KEY));
        for line in text.lines() {
            let record: Value = serde_json::from_str(line)?;
            assert_eq!(record["type"], "organization_event");
            assert_eq!(record["key"], record["hash"]);
        }
    }
    assert!(
        sent[1]
            .header("x-amz-object-lock-retain-until-date")
            .unwrap()
            .starts_with(&retain_until)
    );
    Ok(())
}

/// The signing matches AWS's published Signature Version 4 examples.
#[test]
fn requests_are_signed_as_aws_documents_signature_version_4() {
    let empty = sha256(b"").to_hex();

    // `get-vanilla` from the Signature Version 4 test suite.
    let request = s3::Signed {
        method: "GET",
        path: "/",
        query: "",
        headers: vec![
            ("host".into(), "example.amazonaws.com".into()),
            ("x-amz-date".into(), "20150830T123600Z".into()),
        ],
        payload_sha256: &empty,
    };
    let credentials = s3::Credentials {
        access_key_id: "AKIDEXAMPLE",
        secret_access_key: SECRET_KEY,
        region: "us-east-1",
        service: "service",
    };
    assert_eq!(
        s3::authorization(&request, &credentials),
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20150830/us-east-1/service/aws4_request, \
         SignedHeaders=host;x-amz-date, \
         Signature=5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31"
    );

    // Amazon S3's "GET Object" example.
    let request = s3::Signed {
        method: "GET",
        path: "/test.txt",
        query: "",
        headers: vec![
            ("Host".into(), "examplebucket.s3.amazonaws.com".into()),
            ("Range".into(), "bytes=0-9".into()),
            ("x-amz-content-sha256".into(), empty.clone()),
            ("x-amz-date".into(), "20130524T000000Z".into()),
        ],
        payload_sha256: &empty,
    };
    let credentials = s3::Credentials {
        access_key_id: "AKIAIOSFODNN7EXAMPLE",
        secret_access_key: "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
        region: "us-east-1",
        service: "s3",
    };
    assert_eq!(
        s3::authorization(&request, &credentials),
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20130524/us-east-1/s3/aws4_request, \
         SignedHeaders=host;range;x-amz-content-sha256;x-amz-date, \
         Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"
    );
}
