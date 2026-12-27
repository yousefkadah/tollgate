//! Signed evidence for each delivered change (decision 0015): an in-toto statement in a
//! DSSE envelope, signed with the deployment's Ed25519 key. The core defines the signed
//! bytes and decides whether a statement matches its run; this module builds, signs and
//! reads statements.

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::model::update;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tollgate_core::evidence::{Claims, PAYLOAD_TYPE, PREDICATE_TYPE, STATEMENT_TYPE, pae};
use tollgate_core::hash::sha256;
use tollgate_core::review::Assessment;

use crate::actions::runs::{RunDirs, run_url};
use crate::actions::{journal, plans, proofs, security};
use crate::config::tollgate::Tollgate;
use crate::models::{AgentRun, Approval, ModelRoute, Project, Role, RunEvent, User};

/// A DSSE envelope, as stored on the run and served to whoever checks it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Envelope {
    #[serde(rename = "payloadType")]
    pub payload_type: String,
    /// The statement's exact bytes, base64.
    pub payload: String,
    pub signatures: Vec<Signature>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature {
    pub keyid: String,
    pub sig: String,
}

impl Envelope {
    pub fn statement(&self) -> Result<Value, String> {
        let bytes = STANDARD
            .decode(&self.payload)
            .map_err(|_| "the payload is not base64")?;
        serde_json::from_slice(&bytes).map_err(|_| "the payload is not JSON".to_string())
    }

    /// The SHA-256 of the statement's bytes, as the journal records it.
    pub fn digest(&self) -> String {
        sha256(&STANDARD.decode(&self.payload).unwrap_or_default()).to_hex()
    }
}

/// The deployment's evidence signing key.
pub struct SigningKey(Ed25519KeyPair);

impl SigningKey {
    /// The configured key, if one is set.
    pub fn configured() -> laravel::Result<Option<SigningKey>> {
        let config = laravel::config().section::<Tollgate>().clone();
        config
            .evidence_key
            .map(|key| SigningKey::parse(key.expose()))
            .transpose()
    }

    pub fn parse(encoded: &str) -> laravel::Result<SigningKey> {
        let der = STANDARD
            .decode(encoded.trim())
            .map_err(|_| laravel::Error::msg("TOLLGATE_EVIDENCE_KEY is not base64"))?;
        Ed25519KeyPair::from_pkcs8(&der)
            .or_else(|_| Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der))
            .map(SigningKey)
            .map_err(|_| laravel::Error::msg("TOLLGATE_EVIDENCE_KEY is not an Ed25519 PKCS#8 key"))
    }

    /// A new key, as base64 PKCS#8 for `TOLLGATE_EVIDENCE_KEY`.
    pub fn generate() -> laravel::Result<String> {
        let document = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| laravel::Error::msg("could not generate a key"))?;
        Ok(STANDARD.encode(document.as_ref()))
    }

    pub fn public_key(&self) -> &[u8] {
        self.0.public_key().as_ref()
    }

    pub fn keyid(&self) -> String {
        keyid(self.public_key())
    }
}

/// A key's ID: the SHA-256 of its raw public key.
pub fn keyid(public_key: &[u8]) -> String {
    sha256(public_key).to_hex()
}

/// Wraps `statement` in an envelope, signed if a key is given.
pub fn envelope(statement: &Value, key: Option<&SigningKey>) -> Envelope {
    let payload = serde_json::to_vec(statement).expect("statements always serialize");
    let signatures = key
        .map(|key| Signature {
            keyid: key.keyid(),
            sig: STANDARD.encode(key.0.sign(&pae(PAYLOAD_TYPE, &payload)).as_ref()),
        })
        .into_iter()
        .collect();
    Envelope {
        payload_type: PAYLOAD_TYPE.into(),
        payload: STANDARD.encode(&payload),
        signatures,
    }
}

/// The statement inside `envelope`, if `public_key` signed it.
pub fn open(envelope: &Envelope, public_key: &[u8]) -> Result<Value, String> {
    if envelope.payload_type != PAYLOAD_TYPE {
        return Err(format!("the payload type is {:?}", envelope.payload_type));
    }
    let payload = STANDARD
        .decode(&envelope.payload)
        .map_err(|_| "the payload is not base64")?;
    let id = keyid(public_key);
    let signature = envelope
        .signatures
        .iter()
        .find(|signature| signature.keyid == id)
        .ok_or("no signature by this key")?;
    let sig = STANDARD
        .decode(&signature.sig)
        .map_err(|_| "the signature is not base64")?;
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(&pae(PAYLOAD_TYPE, &payload), &sig)
        .map_err(|_| "the signature does not match the statement")?;
    serde_json::from_slice(&payload).map_err(|_| "the payload is not JSON".to_string())
}

/// Issues the evidence for a delivered run, after its `delivered` event, and journals
/// the statement's digest. `approval` is the one that completed the approvals, and
/// `approvals` every one delivery counted.
pub async fn issue(
    run_id: u64,
    approval: &Approval,
    approvals: &[(Approval, Role)],
    review: &Assessment,
) -> laravel::Result<()> {
    let mut run = AgentRun::find_or_fail(run_id).await?;
    let key = SigningKey::configured()?;
    let statement = Box::pin(statement(&run, approval, approvals, review)).await?;
    let envelope = envelope(&statement, key.as_ref());
    update!(run {
        evidence: laravel::db::Json(envelope.clone())
    })
    .await?;
    journal::record(
        &run,
        "evidence.issued",
        json!({ "statement": envelope.digest(), "keyid": key.as_ref().map(SigningKey::keyid) }),
    )
    .await?;
    Ok(())
}

async fn statement(
    run: &AgentRun,
    approval: &Approval,
    approvals: &[(Approval, Role)],
    review: &Assessment,
) -> laravel::Result<Value> {
    let project = Project::find_or_fail(run.project_id).await?;
    let requester = User::find_or_fail(run.requested_by_id).await?;
    let approver = User::find_or_fail(approval.approver_id).await?;
    let mut approved = Vec::new();
    for (each, role) in approvals {
        let by = User::find_or_fail(each.approver_id).await?;
        approved.push(json!({
            "by": { "id": by.id, "name": by.name },
            "role": role,
            "at": each.created_at.map(|at| at.to_string()),
        }));
    }
    let head = journal_head(run.id).await?;
    let route = match &run.route {
        Some(name) => {
            ModelRoute::first_where(ModelRoute::organization_id.eq(project.organization_id) & ModelRoute::name.eq(name))
                .await?
        }
        None => None,
    };
    let plan_tokens = match run.plan_token_limit {
        Some(_) => Some(plans::used_by_runs(&[run.id]).await?.get(&run.id).copied().unwrap_or(0)),
        None => None,
    };
    let report = run.report.as_ref().map(|report| &report.0);
    let security = security::for_evidence(run, review).await?;
    let proof = proofs::for_evidence(run).await?;

    let mut seal = json!({ "repository": project.repo, "commit": run.base_commit, "tree": run.seal_hash });
    if let Some(submodules) = &run.submodules {
        seal["submodules"] = json!(submodules);
    }

    let mut subject = vec![json!({ "name": format!("run-{}.patch", run.id), "digest": { "sha256": run.patch_hash } })];
    if let Some(delivery) = &run.delivery {
        subject.push(json!({ "name": delivery.0.url, "digest": { "gitCommit": delivery.0.commit } }));
    }
    Ok(json!({
        "_type": STATEMENT_TYPE,
        "subject": subject,
        "predicateType": PREDICATE_TYPE,
        "predicate": {
            "run": {
                "id": run.id,
                "url": run_url(run.id),
                "mode": run.mode,
                "requestedBy": { "id": requester.id, "name": requester.name },
                "startedAt": run.created_at.to_string(),
            },
            "task": {
                "sha256": sha256(run.ticket.as_bytes()).to_hex(),
                "source": run.ticket_source.as_ref().map(|source| json!({
                    "provider": source.0.provider,
                    "reference": source.0.reference,
                    "url": source.0.url,
                    "digest": source.0.digest,
                })),
            },
            "agent": agent(run, &project).await?,
            "model": route.map(|route| json!({
                "route": route.name,
                "provider": route.provider,
                "model": route.model,
                "spentCents": run.budget_spent_cents,
                "ownPlanTokens": plan_tokens,
            })),
            "rules": { "fingerprint": run.rules_fingerprint, "versions": run.rule_version_ids.0 },
            "seal": seal,
            "verification": {
                "report": run.report_hash,
                "sandbox": report.map(|report| report.sandbox.clone()),
                "isolated": report.map(|report| report.isolated),
                "checks": report.map(|report| report.checks.iter().map(|check| json!({
                    "name": check.name,
                    "passed": check.passed,
                })).collect::<Vec<_>>()),
            },
            "candidate": run.candidate_hash,
            "approval": {
                "by": { "id": approver.id, "name": approver.name },
                "at": approval.created_at.map(|at| at.to_string()),
            },
            "approvals": approved,
            "review": {
                "model": review.model,
                "score": review.score,
                "requirements": review.requirements.iter().map(|requirement| json!({
                    "level": requirement.level,
                    "reason": requirement.reason,
                    "approvals": requirement.approvals,
                    "role": requirement.role,
                })).collect::<Vec<_>>(),
                "verdicts": review.verdicts().map(|digest| digest.to_hex()),
                "reviewers": review.reviews.iter().map(|verdict| json!({
                    "name": verdict.reviewer(),
                    "verdict": verdict.hash().to_hex(),
                    "findings": verdict.findings().iter().map(|finding| json!({
                        "severity": finding.severity.as_str(),
                        "path": finding.path,
                        "line": finding.line,
                        "message": finding.message,
                    })).collect::<Vec<_>>(),
                    "no_verdict": verdict.failure(),
                })).collect::<Vec<_>>(),
                "security": security,
            },
            "proof": proof,
            "delivery": run.delivery.as_ref().map(|delivery| &delivery.0),
            "journal": head,
        },
    }))
}

/// The agent, the command it ran and where, as the journal recorded it when the agent
/// finished. Runs from before the command was recorded fall back to the project's.
pub async fn agent(run: &AgentRun, project: &Project) -> laravel::Result<Value> {
    let finished = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq("agent.finished"))
        .order_by(RunEvent::seq.desc())
        .first()
        .await?;
    let recorded: Value = finished
        .and_then(|event| serde_json::from_str(&event.payload).ok())
        .unwrap_or_default();
    let command = match &recorded["command"] {
        command if command.is_array() => command.clone(),
        _ => json!(project.agent_command.0),
    };
    Ok(json!({
        "name": run.agent,
        // The person's own computer has no image: only the checks ran in one.
        "image": (!run.on_own_computer()).then_some(run.image_in(project)),
        "command": command,
        "sandbox": recorded["sandbox"],
        "isolated": recorded["isolated"],
    }))
}

async fn journal_head(run_id: u64) -> laravel::Result<String> {
    Ok(RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run_id))
        .order_by(RunEvent::seq.desc())
        .first()
        .await?
        .map(|event| event.hash)
        .unwrap_or_default())
}

/// Checks a run's evidence: signed by `public_key`, and saying what Tollgate recorded,
/// down to the delivered patch's bytes. Returns what's wrong, if anything.
pub async fn check(run: &AgentRun, public_key: &[u8]) -> laravel::Result<Vec<String>> {
    let Some(envelope) = &run.evidence else {
        return Ok(vec!["the run has no evidence".into()]);
    };
    let statement = match open(&envelope.0, public_key) {
        Ok(statement) => statement,
        Err(problem) => return Ok(vec![problem]),
    };
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let predicate = &statement["predicate"];
    let claimed = Claims {
        patch: text(&statement["subject"][0]["digest"]["sha256"]),
        seal: text(&predicate["seal"]["tree"]),
        rules: text(&predicate["rules"]["fingerprint"]),
        report: text(&predicate["verification"]["report"]),
        candidate: text(&predicate["candidate"]),
        journal: text(&predicate["journal"]),
    };
    let issued_after = RunEvent::first_where(RunEvent::agent_run_id.eq(run.id) & RunEvent::hash.eq(&claimed.journal))
        .await?
        .map(|event| event.hash)
        .unwrap_or_default();
    let recorded = Claims {
        patch: run.patch_hash.clone().unwrap_or_default(),
        seal: run.seal_hash.clone().unwrap_or_default(),
        rules: run.rules_fingerprint.clone().unwrap_or_default(),
        report: run.report_hash.clone().unwrap_or_default(),
        candidate: run.candidate_hash.clone().unwrap_or_default(),
        journal: issued_after,
    };
    let mut problems: Vec<String> = claimed
        .mismatches(&recorded)
        .into_iter()
        .map(|field| format!("the statement's {field} does not match the run"))
        .collect();
    if statement["_type"] != STATEMENT_TYPE || statement["predicateType"] != PREDICATE_TYPE {
        problems.push("the statement is not a Tollgate evidence statement".into());
    }
    if let Ok(bytes) = std::fs::read(RunDirs::delivered_patch(run.id))
        && sha256(&bytes).to_hex() != claimed.patch
    {
        problems.push("the delivered patch file does not match the statement".into());
    }
    Ok(problems)
}
