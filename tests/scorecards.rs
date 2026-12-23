//! Acceptance (V5): the metrics page keeps a scorecard for each agent and model route, by
//! project and overall. A run counts once, under the agent and route that ran it, with
//! what became of it, whether a person approved its first attempt, and what the audit
//! found of what it delivered. Scorecards only report: they change no route and no rule.

mod common;

use std::path::Path;

use app::actions::journal;
use app::models::{AgentRun, ModelRoute, Organization, Project, Role, RuleVersion, RunMode, RunStatus, User};
use app::support::artifacts::{StoredAudit, StoredAuditedFile};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

use common::member;

fn hours_ago(hours: i64) -> Timestamp {
    Timestamp::from_second(Timestamp::now().as_second() - hours * 3600).unwrap()
}

async fn project(organization: &Organization, name: &str) -> laravel::Result<Project> {
    let mut project = common::project(organization, Path::new("/nonexistent"), &["true"]).await?;
    update!(project { name: name }).await?;
    Ok(project)
}

/// A build run by `agent` on `route`, started `hours` ago, that ended as `status`.
async fn ran(
    project: &Project,
    by: &User,
    (agent, route): (&str, Option<&str>),
    status: RunStatus,
    spent: i64,
    hours: i64,
) -> laravel::Result<AgentRun> {
    create!(AgentRun {
        project_id: project.id,
        requested_by_id: by.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status,
        rule_version_ids: Vec::<u64>::new(),
        agent,
        route: route.map(String::from),
        base_ref: "main",
        budget_spent_cents: spent,
        created_at: hours_ago(hours),
    })
    .await
}

/// The attempt that answers `previous`, after it was sent back.
async fn next_attempt(
    previous: &AgentRun,
    by: &User,
    route: Option<&str>,
    status: RunStatus,
    spent: i64,
    hours: i64,
) -> laravel::Result<AgentRun> {
    create!(AgentRun {
        project_id: previous.project_id,
        requested_by_id: by.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status,
        rule_version_ids: Vec::<u64>::new(),
        agent: previous.agent.as_str(),
        route: route.map(String::from),
        base_ref: "main",
        budget_spent_cents: spent,
        attempt: previous.attempt + 1,
        previous_run_id: previous.id,
        notes: "Cover the zero case too",
        created_at: hours_ago(hours),
    })
    .await
}

/// Records the delivery now and, when given, what the audit found of it.
async fn delivered(mut run: AgentRun, fate: Option<&str>) -> laravel::Result<AgentRun> {
    journal::record(&run, "delivered", json!({ "commit": "a".repeat(40) })).await?;
    if let Some(fate) = fate {
        update!(run {
            audited_at: laravel::now(),
            audit: Some(Json(StoredAudit {
                fate: fate.into(),
                files: vec![StoredAuditedFile {
                    path: "src/lib.rs".into(),
                    fate: if fate == "kept" { "kept" } else { "changed" }.into(),
                }],
                branch: "main".into(),
                tip: "b".repeat(40),
                days_after_merge: 14,
            })),
        })
        .await?;
    }
    Ok(run)
}

const OPUS: (&str, Option<&str>) = ("claude-code", Some("opus"));
const SONNET: (&str, Option<&str>) = ("claude-code", Some("sonnet"));
const GPT: (&str, Option<&str>) = ("codex", Some("gpt"));
const COMMAND: (&str, Option<&str>) = ("command", None);

#[laravel::test(app = common::app)]
async fn scorecards_count_each_run_once_under_the_agent_and_route_that_ran_it(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let api = project(&organization, "api").await?;
    let web = project(&organization, "web").await?;

    // Sent back on opus, then delivered on sonnet: each attempt counts under its own route,
    // and the change's time to delivery runs from its first attempt.
    let first = ran(&api, &engineer, OPUS, RunStatus::SentBack, 40, 3).await?;
    let second = next_attempt(&first, &engineer, SONNET.1, RunStatus::Delivered, 20, 2).await?;
    delivered(second, Some("kept")).await?;
    delivered(
        ran(&api, &engineer, OPUS, RunStatus::Delivered, 30, 1).await?,
        Some("reverted"),
    )
    .await?;
    ran(&api, &engineer, OPUS, RunStatus::Failed, 10, 1).await?;
    ran(&api, &engineer, OPUS, RunStatus::AwaitingApproval, 5, 1).await?;
    delivered(
        ran(&web, &engineer, OPUS, RunStatus::Delivered, 25, 1).await?,
        Some("reworked"),
    )
    .await?;
    delivered(
        ran(&web, &engineer, GPT, RunStatus::Delivered, 50, 2).await?,
        Some("kept"),
    )
    .await?;
    ran(&web, &engineer, GPT, RunStatus::Declined, 15, 1).await?;
    ran(&web, &engineer, COMMAND, RunStatus::Rejected, 0, 1).await?;

    // Not counted: an analyze run, a run started before the window, another organization's.
    let mut analyze = ran(&api, &engineer, OPUS, RunStatus::Completed, 7, 1).await?;
    update!(analyze { mode: RunMode::Analyze }).await?;
    ran(&api, &engineer, OPUS, RunStatus::Delivered, 9, 24 * 40).await?;
    let elsewhere = Organization::factory().create().await?;
    let stranger = member(&elsewhere, Role::Engineer).await?;
    ran(
        &project(&elsewhere, "api").await?,
        &stranger,
        OPUS,
        RunStatus::Delivered,
        11,
        1,
    )
    .await?;

    let routes = ModelRoute::query().count().await?;
    let rules = RuleVersion::query().count().await?;
    let response = app.get("/metrics?days=30").acting_as(&chief).await;
    response.assert_ok();
    let page = response.assert_inertia();
    let scorecards = page
        .prop("organizations.0.metrics.scorecards")
        .cloned()
        .unwrap_or(Value::Null);
    let card = |list: &Value, index: usize| list[index].clone();
    let overall = &scorecards["overall"];

    // Most runs first, then by agent and route.
    let order: Vec<(Value, Value, Value)> = overall
        .as_array()
        .unwrap()
        .iter()
        .map(|card| (card["agent"].clone(), card["route"].clone(), card["runs"].clone()))
        .collect();
    assert_eq!(
        order,
        vec![
            (json!("claude-code"), json!("opus"), json!(5)),
            (json!("codex"), json!("gpt"), json!(2)),
            (json!("claude-code"), json!("sonnet"), json!(1)),
            (json!("command"), Value::Null, json!(1)),
        ]
    );

    let opus = card(overall, 0);
    assert_eq!(
        [
            &opus["delivered"],
            &opus["sent_back"],
            &opus["declined"],
            &opus["stopped"],
            &opus["going"],
        ],
        [&json!(2), &json!(1), &json!(0), &json!(1), &json!(1)]
    );
    // Three first attempts reached a person; the one sent back wasn't approved.
    assert_eq!(opus["first_attempts_decided"], 3);
    assert_eq!(opus["first_attempts_approved"], 2);
    assert_eq!(
        [&opus["kept"], &opus["reworked"], &opus["reverted"]],
        [&json!(0), &json!(1), &json!(1)]
    );
    assert_eq!(opus["spent_cents"], 110);
    assert_eq!(opus["cost_per_kept_change_cents"], Value::Null);
    assert_eq!(opus["time_to_delivery"]["count"], 2);
    let seconds = |value: &Value| value.as_i64().unwrap_or(-1);
    assert!((3600..3700).contains(&seconds(&opus["time_to_delivery"]["median_seconds"])));

    let sonnet = card(overall, 2);
    assert_eq!(sonnet["runs"], 1);
    assert_eq!(sonnet["delivered"], 1);
    assert_eq!(
        sonnet["first_attempts_decided"], 0,
        "a second attempt is no first attempt"
    );
    assert_eq!(sonnet["kept"], 1);
    assert_eq!(sonnet["cost_per_kept_change_cents"], 20);
    assert!(
        (3 * 3600..3 * 3600 + 100).contains(&seconds(&sonnet["time_to_delivery"]["median_seconds"])),
        "time to delivery runs from the first attempt: {}",
        sonnet["time_to_delivery"]
    );

    let gpt = card(overall, 1);
    assert_eq!(
        [
            &gpt["delivered"],
            &gpt["declined"],
            &gpt["first_attempts_decided"],
            &gpt["first_attempts_approved"],
        ],
        [&json!(1), &json!(1), &json!(2), &json!(1)]
    );
    assert_eq!(gpt["spent_cents"], 65);
    assert_eq!(gpt["cost_per_kept_change_cents"], 65);

    let command = card(overall, 3);
    assert_eq!(
        (command["stopped"].clone(), command["spent_cents"].clone()),
        (json!(1), json!(0))
    );

    // Narrowed to a project, each with its own runs only.
    let runs_of = async |project: &Project| -> Vec<(Value, Value, Value)> {
        let response = app
            .get(format!("/metrics?days=30&project={}", project.id))
            .acting_as(&chief)
            .await;
        let page = response.assert_ok().assert_inertia();
        page.prop("organizations.0.metrics.scorecards.overall")
            .and_then(Value::as_array)
            .unwrap()
            .iter()
            .map(|card| (card["agent"].clone(), card["route"].clone(), card["runs"].clone()))
            .collect()
    };
    assert_eq!(
        runs_of(&api).await,
        vec![
            (json!("claude-code"), json!("opus"), json!(4)),
            (json!("claude-code"), json!("sonnet"), json!(1)),
        ]
    );
    assert_eq!(
        runs_of(&web).await,
        vec![
            (json!("codex"), json!("gpt"), json!(2)),
            (json!("claude-code"), json!("opus"), json!(1)),
            (json!("command"), Value::Null, json!(1)),
        ]
    );

    // Each scorecard agrees with the runs it summarizes, and together they hold every
    // build run of the window exactly once.
    let window = hours_ago(24 * 30);
    let counted: Vec<AgentRun> = AgentRun::query()
        .filter(AgentRun::project_id.is_in([api.id, web.id]) & AgentRun::mode.eq(RunMode::Build))
        .get()
        .await?
        .into_iter()
        .filter(|run| run.created_at >= window)
        .collect();
    let mut total = 0;
    for card in overall.as_array().unwrap() {
        let route = card["route"].as_str();
        let mine: Vec<&AgentRun> = counted
            .iter()
            .filter(|run| run.agent == card["agent"] && run.route.as_deref() == route)
            .collect();
        let with = |status: RunStatus| mine.iter().filter(|run| run.status == status).count();
        assert_eq!(card["runs"], mine.len());
        assert_eq!(card["delivered"], with(RunStatus::Delivered));
        assert_eq!(card["sent_back"], with(RunStatus::SentBack));
        assert_eq!(card["declined"], with(RunStatus::Declined));
        assert_eq!(
            card["spent_cents"],
            mine.iter().map(|run| run.budget_spent_cents).sum::<i64>()
        );
        let audited = mine.iter().filter(|run| run.audit.is_some()).count();
        assert_eq!(
            card["kept"].as_u64().unwrap() + card["reworked"].as_u64().unwrap() + card["reverted"].as_u64().unwrap(),
            audited as u64
        );
        total += mine.len();
    }
    assert_eq!(total, counted.len());
    assert_eq!(total, 9);

    // Reading scorecards changes no route and no rule.
    assert_eq!(ModelRoute::query().count().await?, routes);
    assert_eq!(RuleVersion::query().count().await?, rules);

    // Engineers see runs, not scorecards.
    let response = app.get("/metrics").acting_as(&engineer).await;
    response.assert_inertia().has_count("organizations", 0);
    Ok(())
}
