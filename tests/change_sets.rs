//! Changes to several projects that belong together: each is approved by itself, and the one
//! that follows another waits, on its code host, until that one merged.

mod common;

use std::sync::{Arc, Mutex};

use app::actions::{change_sets, outside_checks};
use app::integrations::{DeliveryRecord, Outcome, OutcomeState};
use app::models::{
    AgentRun, CodeHost, Organization, Project, ProjectUse, Provider, Role, RunEvent, RunMode, RunStatus, User,
};
use laravel::db::Json;
use laravel::http::client::HttpFake;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tollgate_core::request::Followed;

use common::github::{self, DELIVERED, Github, PULL_URL};
use common::{Scratch, active_rules, github_project, member, org_rules};

struct Two {
    organization: Organization,
    engineer: User,
    api: Project,
    web: Project,
    http: HttpFake,
}

/// `web` uses `api`, and both are on GitHub.
async fn two(scratch: &mut Scratch) -> laravel::Result<Two> {
    let organization = Organization::factory().create().await?;
    let (web, head) = github_project(&organization, scratch).await?;
    let api = create!(Project {
        organization_id: organization.id,
        name: "shop-api",
        code_host: CodeHost::Github,
        repo: "acme/demo",
        default_branch: "main",
        data_class: "internal",
        image: web.image.clone(),
        agent_command: vec!["true".to_string()],
    })
    .await?;
    create!(ProjectUse {
        project_id: web.id,
        used_project_id: api.id,
        how: Some("calls its API".to_string()),
    })
    .await?;
    active_rules(&organization, org_rules()).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let request = json!({
        "pull": { "state": "open", "merged_at": null, "closed_at": null, "head": { "sha": DELIVERED } },
        "check_runs": { "check_runs": [] }, "statuses": { "statuses": [] }, "comments": [], "reviews": [],
    });
    let http = github::fake(Github {
        head,
        request: Arc::new(Mutex::new(request)),
        ..Github::default()
    });
    Ok(Two {
        organization,
        engineer,
        api,
        web,
        http,
    })
}

impl Two {
    async fn run(&self, project: &Project, status: RunStatus, follows: Option<u64>) -> laravel::Result<AgentRun> {
        create!(AgentRun {
            project_id: project.id,
            requested_by_id: self.engineer.id,
            ticket: format!("Change {}", project.name),
            mode: RunMode::Build,
            status,
            rule_version_ids: Vec::<u64>::new(),
            agent: "command",
            base_ref: "main",
            follows_run_id: follows,
        })
        .await
    }

    async fn delivered(&self, project: &Project, follows: Option<u64>) -> laravel::Result<AgentRun> {
        let mut run = self.run(project, RunStatus::Delivered, follows).await?;
        update!(run {
            delivery: Some(Json(record()))
        })
        .await?;
        Ok(run)
    }

    /// The states Tollgate's own status was set to, with what it said, in order.
    fn statuses(&self) -> Vec<(String, String)> {
        self.http
            .recorded()
            .into_iter()
            .filter(|(request, _)| request.url().contains(&format!("/statuses/{DELIVERED}")))
            .map(|(request, _)| {
                let said = |key: &str| request.data()[key].as_str().unwrap_or_default().to_string();
                (said("state"), said("description"))
            })
            .collect()
    }
}

fn record() -> DeliveryRecord {
    DeliveryRecord {
        provider: Provider::Github,
        url: PULL_URL.into(),
        number: Some(5),
        branch: "tollgate/run-1".into(),
        commit: DELIVERED.into(),
        ready: true,
    }
}

async fn ended(mut run: AgentRun, state: OutcomeState) -> laravel::Result<()> {
    update!(run {
        outcome: Some(Json(Outcome {
            state,
            at: laravel::now().timestamp(),
            head: Some(DELIVERED.into()),
        }))
    })
    .await
    .map(|_| ())
}

#[laravel::test(app = common::app)]
async fn the_status_of_a_change_waits_until_the_one_it_follows_merged(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let two = two(&mut scratch).await?;
    let first = two.run(&two.api, RunStatus::AwaitingApproval, None).await?;
    let second = two.delivered(&two.web, Some(first.id)).await?;
    outside_checks::check().await?;
    let seen = AgentRun::find_or_fail(second.id).await?.outside.unwrap();
    assert_eq!(
        (seen.standing.as_deref(), seen.followed.as_deref()),
        (Some("waiting"), Some("open"))
    );

    // Sent back: the change goes on in its next attempt, and that one's merge counts.
    let mut first = first;
    update!(first {
        status: RunStatus::SentBack
    })
    .await?;
    let mut next = two.delivered(&two.api, None).await?;
    update!(next {
        previous_run_id: Some(first.id)
    })
    .await?;
    assert_eq!(change_sets::followed(&second).await?, Some(Followed::Open));
    let page = app.get(format!("/runs/{}", second.id)).acting_as(&two.engineer).await;
    page.assert_inertia()
        .equals("changeSet.0.id", next.id)
        .equals("changeSet.0.step", 1)
        .equals("changeSet.0.project", "shop-api")
        .equals("changeSet.1.follows", next.id)
        .equals("changeSet.1.here", true)
        .equals("mayLetGo", true);

    ended(next, OutcomeState::Merged).await?;
    outside_checks::check().await?;
    let seen = AgentRun::find_or_fail(second.id).await?.outside.unwrap();
    assert_eq!(seen.standing.as_deref(), Some("passed"));
    let states: Vec<String> = two.statuses().into_iter().map(|(state, _)| state).collect();
    assert_eq!(states, ["success"], "the delivery set it to waiting");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_change_that_stopped_fails_its_follower_until_a_person_lets_go(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let two = two(&mut scratch).await?;
    let first = two.delivered(&two.api, None).await?;
    let second = two.delivered(&two.web, Some(first.id)).await?;
    ended(first.clone(), OutcomeState::Closed).await?;
    outside_checks::check().await?;
    let (state, said) = two.statuses().pop().unwrap();
    assert_eq!(state, "failure");
    assert!(said.contains("stopped before it merged"), "{said}");

    // Whoever may only look can't.
    let outsider = member(&Organization::factory().create().await?, Role::Engineer).await?;
    let path = format!("/runs/{}/follows", second.id);
    app.delete(&path).acting_as(&outsider).await.assert_not_found();
    let viewer = member(&two.organization, Role::Viewer).await?;
    app.delete(&path).acting_as(&viewer).await.assert_forbidden();
    app.delete(&path).acting_as(&two.engineer).await.assert_redirect();
    let events = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(second.id) & RunEvent::kind.eq("follows.ended"))
        .count()
        .await?;
    assert_eq!(events, 1);
    outside_checks::check().await?;
    assert_eq!(two.statuses().pop().unwrap().0, "success");

    // Let go before anyone looked at its checks, it still stops waiting.
    let open = two.delivered(&two.api, None).await?;
    let third = two.delivered(&two.web, Some(open.id)).await?;
    let before = two.statuses().len();
    change_sets::let_go(&third, &two.engineer).await?;
    outside_checks::check().await?;
    assert_eq!(
        two.statuses()[before..]
            .iter()
            .map(|(state, _)| state.as_str())
            .collect::<Vec<_>>(),
        ["success"]
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_new_run_follows_only_a_change_its_project_uses(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let two = two(&mut scratch).await?;
    let first = two.run(&two.api, RunStatus::AwaitingApproval, None).await?;
    let foreign = AgentRun::factory().create().await?;
    let start = async |project: &Project, mode: &str, follows: u64| {
        app.post("/runs")
            .acting_as(&two.engineer)
            .form([
                ("project_id", project.id.to_string()),
                ("mode", mode.to_string()),
                ("agent", "command".to_string()),
                ("ticket", "Catch up".to_string()),
                ("follows", follows.to_string()),
            ])
            .await
    };
    let following = || AgentRun::query().filter(AgentRun::follows_run_id.is_not_null());
    start(&two.api, "build", first.id).await;
    // An analysis makes no change, so it starts and waits for nothing.
    start(&two.web, "analyze", first.id).await.assert_redirect();
    start(&two.web, "build", foreign.id).await;
    assert_eq!(following().count().await?, 0);

    start(&two.web, "build", first.id).await.assert_redirect();
    let run = following().first().await?.expect("a run that follows");
    assert_eq!((run.project_id, run.follows_run_id), (two.web.id, Some(first.id)));
    let submitted = RunEvent::first_where(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq("run.submitted"))
        .await?
        .unwrap();
    assert_eq!(serde_json::from_str::<Value>(&submitted.payload)?["follows"], first.id);
    Ok(())
}
