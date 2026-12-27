//! What docs/STABLE.md promises for every 1.x. When one of these fails, the change breaks
//! something people build on: add beside it instead of changing the test.

mod common;

use std::collections::BTreeSet;
use std::fs;

use app::actions::runs::RunDirs;
use app::models::{
    AgentRun, ApiToken, ExportDestination, Membership, ModelRoute, Role, RuleDocument, RuleVersion, RunMode, RunStatus,
    Scope, User,
};
use laravel::Application;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use common::place::{KEY, Place};
use common::{Scratch, awaiting_approval};

/// The key the evidence in `tests/databases` is signed with. It was made for that.
const EVIDENCE_KEY: &str =
    "MFECAQEwBQYDK2VwBCIEIJqFNpxWW0FVj+TDxm64myn1M9xZwmIjaRChEaW/oOeMgSEA7Qk1xDMooNA5hJXzL6HX0bgEuiMHyRU7BPcySLZS8NM=";

/// The API token in `tests/databases`.
const TOKEN: &str = "tg_a-token-from-before-1-0";

/// `tests/databases` holds what 1.0.0-beta.4 left behind after its quickstart, one approved
/// change, a model route, an API token and an export with a made-up secret.
#[laravel::test]
async fn a_database_from_the_last_beta_goes_on() -> laravel::Result<()> {
    let place = Place::new(KEY);
    let postgres = place.url.starts_with("postgres");
    place
        .app
        .scope(async || {
            laravel::db::default_connection()?
                .query(if postgres {
                    include_str!("databases/beta-4.postgres.sql")
                } else {
                    include_str!("databases/beta-4.sqlite.sql")
                })
                .unprepared()
                .await?;
            Ok::<_, laravel::Error>(())
        })
        .await?;

    let new = place.with("TOLLGATE_EVIDENCE_KEY", EVIDENCE_KEY);
    new.command("migrate").await.assert_successful();
    new.scope(async || {
        assert_eq!(
            (User::query().count().await?, Membership::query().count().await?),
            (3, 3)
        );
        let run = AgentRun::find_or_fail(2).await?;
        assert_eq!(run.status, RunStatus::Delivered);
        let patch = RunDirs::delivered_patch(run.id);
        fs::create_dir_all(patch.parent().unwrap())?;
        fs::write(patch, run.patch_text().unwrap())?;

        let rules = RuleVersion::find_or_fail(1).await?;
        assert_eq!(rules.document.protected, ["tests/**"]);
        assert_eq!(rules.document.checks[0].name, "tests");
        assert!(ModelRoute::find_or_fail(1).await?.in_force, "runs go on using it");
        let export = ExportDestination::find_or_fail(1).await?;
        assert_eq!(export.credential.unwrap().as_str(), "a-made-up-secret");

        let token = ApiToken::find_or_fail(1).await?;
        let ends = token.expires_at.expect("every token ends now");
        let day = |days: i64| (laravel::now() + (days * 24).hours()).timestamp();
        assert!(ends > day(89) && ends <= day(90));
        Ok::<_, laravel::Error>(())
    })
    .await?;

    new.command("tollgate:verify-journal 2").await.assert_successful();
    new.command("tollgate:verify-evidence 2").await.assert_successful();
    new.get("/api/runs/2")
        .header("Authorization", format!("Bearer {TOKEN}"))
        .await
        .assert_ok()
        .assert_json_path("status", "delivered");
    new.post("/login")
        .form([("email", "chief@example.com"), ("password", "password")])
        .await
        .assert_redirect_to("/dashboard");
    drop(new);
    place.gone();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_api_answers_with_the_same_fields(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let fixture = awaiting_approval(&mut scratch).await?;
    let (_, token) = app::actions::tokens::issue(&fixture.engineer, "ci", vec![Scope::ReadRuns], 30).await?;
    let bearer = format!("Bearer {token}");

    let answer: serde_json::Value = app
        .get(format!("/api/runs/{}", fixture.run.id))
        .header("Authorization", bearer.as_str())
        .await
        .assert_ok()
        .json();
    let fields: BTreeSet<&str> = answer.as_object().unwrap().keys().map(String::as_str).collect();
    for field in [
        "id",
        "project_id",
        "mode",
        "status",
        "agent",
        "base_commit",
        "seal_hash",
        "patch_hash",
        "report_hash",
        "candidate_hash",
        "failure",
    ] {
        assert!(fields.contains(field), "{field} is gone");
    }

    app.get("/api/version")
        .header("Authorization", bearer.as_str())
        .await
        .assert_ok()
        .assert_json(json!({ "version": env!("CARGO_PKG_VERSION") }));
    app.get("/api/version").await.assert_unauthorized();
    app.get("/api/evidence/key").await.assert_not_found();
    Ok(())
}

#[test]
fn modes_and_statuses_keep_their_names() {
    for name in ["analyze", "assist", "build"] {
        assert!(serde_json::from_value::<RunMode>(json!(name)).is_ok(), "{name}");
    }
    let page = include_str!("../docs/STABLE.md");
    for name in [
        "queued",
        "running",
        "awaiting_plan",
        "awaiting_approval",
        "approved",
        "delivered",
        "completed",
        "sent_back",
        "declined",
        "rejected",
        "failed",
        "blocked",
        "stopped",
    ] {
        assert!(serde_json::from_value::<RunStatus>(json!(name)).is_ok(), "{name}");
        assert!(page.contains(&format!("`{name}`")), "docs/STABLE.md leaves out {name}");
    }
    for name in ["runs:submit", "runs:read"] {
        assert!(serde_json::from_value::<Scope>(json!(name)).is_ok(), "{name}");
    }
}

/// Every kind of rule there is in 1.0, and what a document with all of them hashes to. The
/// hash is in journals, evidence and approvals, so it may never change.
#[test]
fn a_rule_document_reads_and_hashes_the_same() {
    let everything = json!({
        "writable": ["src/**"],
        "protected": ["tests/**"],
        "max_changed_files": 10,
        "checks": [{ "name": "tests", "command": ["npm", "test"] }],
        "agents": ["claude-code"],
        "models": ["fast"],
        "data_class": "internal",
        "sandboxes": ["docker"],
        "budget_cents": 5000,
        "requester_may_approve": false,
        "review": {
            "approvals": 2,
            "sensitive": ["src/billing/**"],
            "require": [{ "paths": ["migrations/**"], "approvals": 1, "role": "chief_engineer" }],
            "high_risk": { "score": 50, "approvals": 3, "role": "rule_approver" },
            "reviewers": [{ "name": "security", "agent": "codex", "on": "medium", "approvals": 1, "role": "chief_engineer" }],
            "guide": { "agent": "claude-code" },
            "attempts": 3
        },
        "improvements": { "tests": ["tests/**"], "alerts": ["monitoring/**"], "docs": ["docs/**"] },
        "services": [{
            "name": "postgres",
            "image": "postgres@sha256:0000000000000000000000000000000000000000000000000000000000000000",
            "port": 5432,
            "command": ["postgres"],
            "env": { "POSTGRES_PASSWORD": "{password}" },
            "connect": { "DATABASE_URL": "postgres://postgres:{password}@postgres/app" }
        }],
        "agent_services": true,
        "own_computer": true,
        "team_size": 4,
        "tests": { "paths": ["tests/**"], "always": true },
        "lessons": false,
        "challenger": { "agent": "codex", "route": "fast", "share": 10 },
        "automatic": {
            "retry_checks": true, "start_marked": true, "follow_requests": true, "label": "tollgate", "at_once": 2
        },
        "request": { "open_as": "draft", "checks": ["review"] },
        "study": { "agent": "claude-code" }
    });
    let document: RuleDocument = serde_json::from_value(everything.clone()).unwrap();
    assert_eq!(serde_json::to_value(&document).unwrap(), everything);
    assert_eq!(
        document.fingerprint(),
        "1315a41c2bbb0ff8d76fed9cc37053f048c30dafd25c14bc4ede704bcbdb0578"
    );
    // Whatever a document doesn't mention hashes as if there were no such rule.
    assert_eq!(
        RuleDocument::default().fingerprint(),
        "e663cb21bea97d89c70286b70aa6c7a64efa2ebe864c805a6a07a2031728f119"
    );

    for role in ["chief_engineer", "rule_approver", "engineer", "auditor", "viewer"] {
        assert!(serde_json::from_value::<Role>(json!(role)).is_ok(), "{role}");
    }
}

#[laravel::test(app = common::app)]
async fn the_commands_and_settings_the_guides_name_are_there(app: Application) -> laravel::Result<()> {
    let guides = [
        include_str!("../README.md"),
        include_str!("../docs/GUIDE.md"),
        include_str!("../docs/SERVER.md"),
        include_str!("../docs/STABLE.md"),
        include_str!("../docs/EVIDENCE.md"),
    ]
    .join("\n");
    let list = app.command("list").await;
    let there = list.output();
    for name in named(&guides, "tollgate:", |c| c.is_ascii_lowercase() || c == '-') {
        assert!(
            there.contains(&name),
            "a guide names {name}, and there is no such command"
        );
    }

    let settings = include_str!("../src/config/tollgate.rs");
    let example = include_str!("../.env.example");
    let compose = include_str!("../deploy/compose.yaml");
    let agents = include_str!("../src/actions/agents.rs");
    for name in named(&guides, "TOLLGATE_", |c| {
        c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'
    }) {
        assert!(
            [settings, example, compose, agents]
                .iter()
                .any(|text| text.contains(&name)),
            "a guide names {name}, and nothing reads it"
        );
    }
    Ok(())
}

/// Every word in `text` that starts with `start` and goes on with what `goes_on` allows.
fn named(text: &str, start: &str, goes_on: fn(char) -> bool) -> BTreeSet<String> {
    text.match_indices(start)
        .map(|(at, _)| {
            let rest: String = text[at + start.len()..].chars().take_while(|c| goes_on(*c)).collect();
            format!("{start}{}", rest.trim_end_matches(['-', '_']))
        })
        .filter(|name| name.len() > start.len())
        .collect()
}
