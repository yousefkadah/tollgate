//! Acceptance (V6): a level of the rules can name a challenger, another agent or model
//! route or both, and the share of build runs it gets. Which changes go is a draw no one
//! picks, the same for every attempt of a change. A challenger some level refuses never
//! runs, and the journal says why. The run page marks a challenger's run, and the
//! scorecards set the challenger beside the usual route without changing either.

mod common;

use std::path::Path;

use app::actions::runs::{self, NewRun};
use app::models::{
    AgentRun, ChallengerDocument, ChallengerDraw, ModelProvider, ModelRoute, Organization, Project, Role, RuleDocument,
    RuleLevel, RuleSet, RuleStatus, RuleVersion, RunEvent, RunMode, User,
};
use app::workflows::RunAgent;
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::TestRun;
use laravel::testing::prelude::*;
use laravel::workflow;
use serde_json::Value;
use tollgate_core::hash::Digest;
use tollgate_core::routing::draws_challenger;

use common::{Scratch, active_rules, awaiting_approval_in, demo_repo, member, org_rules};

const NOTES: &str = "Keep the old signature for callers outside this crate.";

fn build() -> NewRun {
    NewRun {
        ticket: "Fix add".into(),
        mode: RunMode::Build,
        agent: "command".into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
    }
}

fn challenger(agent: Option<&str>, route: Option<&str>, share: u32) -> Option<ChallengerDocument> {
    Some(ChallengerDocument {
        agent: agent.map(String::from),
        route: route.map(String::from),
        share,
    })
}

/// `sonnet`, the usual route since it is cheaper, and `opus`, the challenger's.
async fn routes(organization: &Organization) -> laravel::Result<()> {
    for (name, model, (input, output)) in [("sonnet", "claude-sonnet", (3, 15)), ("opus", "claude-opus", (15, 75))] {
        create!(ModelRoute {
            organization_id: organization.id,
            name,
            provider: ModelProvider::Anthropic,
            model,
            base_url: "https://models.test",
            input_price: input * 1_000_000_i64,
            output_price: output * 1_000_000_i64,
            max_data_class: "confidential",
            credential: "env:HOME",
        })
        .await?;
    }
    Ok(())
}

/// Rules for `project` alone, in force.
async fn repo_rules(organization: &Organization, project: &Project, document: RuleDocument) -> laravel::Result<()> {
    let proposer = member(organization, Role::ChiefEngineer).await?;
    let approver = member(organization, Role::RuleApprover).await?;
    let set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Repo,
        name: "demo",
        project_id: project.id,
    })
    .await?;
    let fingerprint = document.fingerprint();
    create!(RuleVersion {
        rule_set_id: set.id,
        number: 1,
        document,
        fingerprint,
        status: RuleStatus::Active,
        proposed_by_id: proposer.id,
        approved_by_id: approver.id,
        activated_at: laravel::now(),
    })
    .await?;
    Ok(())
}

async fn journal_entry(run: &AgentRun, kind: &str) -> laravel::Result<Value> {
    let event = RunEvent::first_where(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq(kind))
        .await?
        .unwrap_or_else(|| panic!("run {} has no {kind} event", run.id));
    Ok(serde_json::from_str(&event.payload)?)
}

fn draw_of(run: &AgentRun) -> ChallengerDraw {
    run.challenger
        .as_ref()
        .map(|draw| draw.0.clone())
        .unwrap_or_else(|| panic!("run {} drew no challenger", run.id))
}

async fn waiting_workflow(app: &Application, run: &AgentRun, candidate: &str) -> TestRun {
    app.workflow(RunAgent {
        agent_run_id: run.id,
        mode: RunMode::Build,
        on_workers: false,
        on_own_computer: false,
    })
    .with_step("seal", ())
    .with_step("agent", true)
    .with_step("inspect", true)
    .with_step("verify", true)
    .with_step("candidate", candidate.to_string())
    .await
}

/// Sends `run` back and returns its next attempt.
async fn send_back(app: &Application, run: &AgentRun, candidate: &str, by: &User) -> laravel::Result<AgentRun> {
    let workflow = waiting_workflow(app, run, candidate).await;
    app.post(format!("/runs/{}/send-back", run.id))
        .acting_as(by)
        .form([("notes", NOTES)])
        .await
        .assert_redirect()
        .assert_valid(&["notes"]);
    workflow.advance().await.assert_completed();
    Ok(AgentRun::first_where(AgentRun::previous_run_id.eq(run.id))
        .await?
        .expect("sending back starts the next attempt"))
}

#[laravel::test(app = common::app)]
async fn a_share_of_build_runs_goes_to_the_challenger_and_each_change_always_draws_the_same_way(
    app: Application,
) -> laravel::Result<()> {
    let workflows = workflow::fake();
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    routes(&organization).await?;
    active_rules(
        &organization,
        RuleDocument {
            challenger: challenger(None, Some("opus"), 30),
            ..org_rules()
        },
    )
    .await?;
    let project = common::project(&organization, Path::new("/nonexistent"), &["true"]).await?;

    let mut challenged = Vec::new();
    let mut usual = Vec::new();
    for _ in 0..40 {
        let run = runs::submit(&project, &engineer, build()).await?;
        let draw = draw_of(&run);
        let submitted = journal_entry(&run, "run.submitted").await?;
        let fingerprint = Digest::from_hex(submitted["rules"].as_str().unwrap()).unwrap();
        assert_eq!(
            draw.drawn,
            draws_challenger(run.id, &fingerprint, 30),
            "anyone can draw run {} again from its journal",
            run.id
        );
        assert_eq!(submitted["challenger"]["drawn"], draw.drawn);
        assert_eq!(submitted["challenger"]["route"], "opus");
        assert_eq!(submitted["challenger"]["share"], 30);
        assert_eq!(submitted["challenger"]["level"], "org");
        assert_eq!(draw.refused, None);
        assert_eq!(run.agent, "command", "the challenger names only a route");
        if draw.drawn {
            assert_eq!(run.route.as_deref(), Some("opus"));
            assert_eq!(submitted["route"], "opus");
            challenged.push(run.id);
        } else {
            assert_eq!(run.route.as_deref(), Some("sonnet"));
            usual.push(run.id);
        }
        workflows.assert_started_where::<RunAgent>(|started| started.agent_run_id == run.id);
    }
    assert!(
        (4..=22).contains(&challenged.len()),
        "{} of 40 changes went to a challenger with 30%",
        challenged.len()
    );

    let assist = runs::submit(
        &project,
        &engineer,
        NewRun {
            mode: RunMode::Assist,
            ..build()
        },
    )
    .await?;
    assert!(assist.challenger.is_none(), "only build runs draw");
    assert_eq!(assist.route.as_deref(), Some("sonnet"));

    // Approvers see that a run is a challenger's.
    let response = app.get(format!("/runs/{}", challenged[0])).acting_as(&chief).await;
    let page = response.assert_ok().assert_inertia();
    page.equals("run.challenger.drawn", true)
        .equals("run.challenger.route", "opus")
        .equals("run.challenger.share", 30);
    let response = app.get(format!("/runs/{}", usual[0])).acting_as(&chief).await;
    response
        .assert_ok()
        .assert_inertia()
        .equals("run.challenger.drawn", false);

    // The scorecards set the challenger beside the usual route, and change nothing.
    let routes_before = ModelRoute::query().count().await?;
    let versions_before: Vec<String> = RuleVersion::query()
        .get()
        .await?
        .into_iter()
        .map(|version| format!("{}:{:?}:{}", version.id, version.status, version.fingerprint))
        .collect();
    let response = app.get("/metrics?days=30").acting_as(&chief).await;
    let page = response.assert_ok().assert_inertia();
    let comparisons = page
        .prop("organizations.0.metrics.scorecards.challengers")
        .cloned()
        .unwrap_or(Value::Null);
    let comparisons = comparisons.as_array().expect("a list of comparisons");
    assert_eq!(comparisons.len(), 1);
    let comparison = &comparisons[0];
    assert_eq!(comparison["route"], "opus");
    assert_eq!(comparison["agent"], Value::Null);
    assert_eq!(comparison["share"], 30);
    assert_eq!(comparison["projects"], serde_json::json!(["demo"]));
    assert_eq!(comparison["challenger"]["runs"], challenged.len());
    assert_eq!(comparison["usual"]["runs"], usual.len());
    assert_eq!(comparison["challenger"]["going"], challenged.len());

    assert_eq!(ModelRoute::query().count().await?, routes_before);
    let versions_after: Vec<String> = RuleVersion::query()
        .get()
        .await?
        .into_iter()
        .map(|version| format!("{}:{:?}:{}", version.id, version.status, version.fingerprint))
        .collect();
    assert_eq!(
        versions_after, versions_before,
        "no rule changes because of the scorecards"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_attempt_of_a_change_drawn_for_the_challenger_stays_with_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    routes(&organization).await?;
    let repo = demo_repo(&mut scratch);
    let project = common::project(&organization, &repo, &["true"]).await?;
    // At 1%, a draw of its own would almost never pick the challenger.
    let rules = RuleDocument {
        challenger: challenger(Some("acp"), Some("opus"), 1),
        ..org_rules()
    };
    let fixture = Box::pin(awaiting_approval_in(organization.clone(), project, rules)).await?;
    let mut first = fixture.run.clone();
    update!(first {
        agent: "acp",
        route: "opus",
        challenger: Json(ChallengerDraw {
            level: "org".into(),
            agent: Some("acp".into()),
            route: Some("opus".into()),
            share: 1,
            drawn: true,
            refused: None,
            usual_agent: "command".into(),
        }),
    })
    .await?;

    let next = Box::pin(send_back(&app, &first, &fixture.candidate, &fixture.engineer)).await?;
    let draw = draw_of(&next);
    assert!(draw.drawn, "the next attempt keeps its change's draw");
    assert_eq!(draw.refused, None);
    assert_eq!(draw.usual_agent, "command");
    assert_eq!((next.agent.as_str(), next.route.as_deref()), ("acp", Some("opus")));
    let submitted = journal_entry(&next, "run.submitted").await?;
    assert_eq!(submitted["challenger"]["drawn"], true);
    assert_eq!(submitted["attempt"]["previous"], first.id);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_attempt_of_a_change_drawn_for_the_usual_route_stays_there(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    routes(&organization).await?;
    let repo = demo_repo(&mut scratch);
    let project = common::project(&organization, &repo, &["true"]).await?;
    // At 100%, a draw of its own would always pick the challenger.
    let rules = RuleDocument {
        challenger: challenger(None, Some("opus"), 100),
        ..org_rules()
    };
    let fixture = Box::pin(awaiting_approval_in(organization.clone(), project, rules)).await?;
    let mut first = fixture.run.clone();
    update!(first {
        route: "sonnet",
        challenger: Json(ChallengerDraw {
            level: "org".into(),
            agent: None,
            route: Some("opus".into()),
            share: 100,
            drawn: false,
            refused: None,
            usual_agent: "command".into(),
        }),
    })
    .await?;

    let next = Box::pin(send_back(&app, &first, &fixture.candidate, &fixture.engineer)).await?;
    let draw = draw_of(&next);
    assert!(!draw.drawn, "the next attempt keeps its change's draw");
    assert_eq!(
        (next.agent.as_str(), next.route.as_deref()),
        ("command", Some("sonnet"))
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_attempt_whose_challenger_the_rules_no_longer_name_takes_the_usual_route(
    app: Application,
) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let repo = demo_repo(&mut scratch);
    let project = common::project(&organization, &repo, &["true"]).await?;
    // A share of 0 turns the challenger off.
    let rules = RuleDocument {
        challenger: challenger(Some("acp"), None, 0),
        ..org_rules()
    };
    let fixture = Box::pin(awaiting_approval_in(organization.clone(), project, rules)).await?;
    let mut first = fixture.run.clone();
    update!(first {
        agent: "acp",
        challenger: Json(ChallengerDraw {
            level: "org".into(),
            agent: Some("acp".into()),
            route: None,
            share: 20,
            drawn: true,
            refused: None,
            usual_agent: "command".into(),
        }),
    })
    .await?;

    let next = Box::pin(send_back(&app, &first, &fixture.candidate, &fixture.engineer)).await?;
    let draw = draw_of(&next);
    assert!(draw.drawn);
    assert_eq!(
        draw.refused.as_deref(),
        Some("the rules no longer name this challenger")
    );
    assert_eq!(next.agent, "command", "the change goes back to its usual agent");
    let submitted = journal_entry(&next, "run.submitted").await?;
    assert_eq!(
        submitted["challenger"]["refused"],
        "the rules no longer name this challenger"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_challenger_some_level_refuses_is_never_used_and_the_journal_says_why(
    _app: Application,
) -> laravel::Result<()> {
    let _workflows = workflow::fake();

    // The organization allows both models, but the repository's rules allow only one.
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    routes(&organization).await?;
    active_rules(
        &organization,
        RuleDocument {
            models: vec!["claude-sonnet".into(), "claude-opus".into()],
            challenger: challenger(None, Some("opus"), 100),
            ..org_rules()
        },
    )
    .await?;
    let project = common::project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    repo_rules(
        &organization,
        &project,
        RuleDocument {
            models: vec!["claude-sonnet".into()],
            ..RuleDocument::default()
        },
    )
    .await?;
    for _ in 0..3 {
        let run = runs::submit(&project, &engineer, build()).await?;
        let draw = draw_of(&run);
        assert!(draw.drawn, "every change draws a challenger with 100%");
        assert_eq!(draw.refused.as_deref(), Some("opus: the rules do not allow this model"));
        assert_eq!(run.route.as_deref(), Some("sonnet"), "it takes its usual route");
        let submitted = journal_entry(&run, "run.submitted").await?;
        assert_eq!(
            submitted["challenger"]["refused"],
            "opus: the rules do not allow this model"
        );
        assert_eq!(submitted["route"], "sonnet");
    }

    // An agent no level of the rules allows.
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    active_rules(
        &organization,
        RuleDocument {
            agents: vec!["command".into()],
            challenger: challenger(Some("acp"), None, 100),
            ..org_rules()
        },
    )
    .await?;
    let project = common::project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    let run = runs::submit(&project, &engineer, build()).await?;
    let draw = draw_of(&run);
    assert_eq!(
        draw.refused.as_deref(),
        Some("not every level of the rules allows the agent acp")
    );
    assert_eq!(run.agent, "command");

    // A route that may not see the project's code.
    let organization = Organization::factory().create().await?;
    let engineer = member(&organization, Role::Engineer).await?;
    routes(&organization).await?;
    let mut opus =
        ModelRoute::first_where(ModelRoute::organization_id.eq(organization.id) & ModelRoute::name.eq("opus"))
            .await?
            .unwrap();
    update!(opus {
        max_data_class: "public"
    })
    .await?;
    active_rules(
        &organization,
        RuleDocument {
            challenger: challenger(None, Some("opus"), 100),
            ..org_rules()
        },
    )
    .await?;
    let project = common::project(&organization, Path::new("/nonexistent"), &["true"]).await?;
    let run = runs::submit(&project, &engineer, build()).await?;
    let refused = draw_of(&run).refused.unwrap_or_default();
    assert!(refused.starts_with("opus: the code is more sensitive"), "{refused}");
    assert_eq!(run.route.as_deref(), Some("sonnet"));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn rules_name_a_challenger_only_with_an_agent_or_route_and_a_share_up_to_all(
    app: Application,
) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    routes(&organization).await?;
    let version = active_rules(&organization, org_rules()).await?;
    let set = RuleSet::find_or_fail(version.rule_set_id).await?;

    let propose = |challenger: Value| {
        let mut document = serde_json::to_value(org_rules()).unwrap();
        document["challenger"] = challenger;
        document.to_string()
    };
    for (refused, why) in [
        (serde_json::json!({ "route": "opus", "share": 101 }), "more than all"),
        (serde_json::json!({ "share": 10 }), "neither an agent nor a route"),
        (
            serde_json::json!({ "agent": "nobody", "share": 10 }),
            "an agent Tollgate doesn't know",
        ),
        (serde_json::json!({ "route": "", "share": 10 }), "a route with no name"),
        (
            serde_json::json!({ "route": "opus", "share": 10, "weight": 2 }),
            "a field it doesn't know",
        ),
    ] {
        app.post(format!("/rule-sets/{}/versions", set.id))
            .acting_as(&chief)
            .form([("document", propose(refused).as_str())])
            .await
            .assert_redirect()
            .assert_invalid(&["document"]);
        assert_eq!(
            RuleVersion::query()
                .filter(RuleVersion::rule_set_id.eq(set.id))
                .count()
                .await?,
            1,
            "a challenger with {why} is refused"
        );
    }
    app.post(format!("/rule-sets/{}/versions", set.id))
        .acting_as(&chief)
        .form([(
            "document",
            propose(serde_json::json!({ "agent": "claude-code", "route": "opus", "share": 15 })).as_str(),
        )])
        .await
        .assert_redirect()
        .assert_valid(&["document"]);
    let proposed = RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(set.id))
        .order_by(RuleVersion::id.desc())
        .first()
        .await?
        .unwrap();
    assert_eq!(
        proposed.document.challenger,
        challenger(Some("claude-code"), Some("opus"), 15)
    );

    // The editor offers the organization's routes to choose from.
    let response = app
        .get(format!("/rule-sets/{}/versions/create", set.id))
        .acting_as(&chief)
        .await;
    response
        .assert_ok()
        .assert_inertia()
        .equals("options.routes", serde_json::json!(["opus", "sonnet"]));
    Ok(())
}
