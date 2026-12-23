//! Acceptance (M7): Tollgate asks the code host what became of each pull or merge request
//! it delivered. It times delivery to merge, and notices a request merged with commits no
//! one approved in Tollgate.

mod common;

use app::actions::{journal, merges, metrics};
use app::integrations::{DeliveryRecord, OutcomeState};
use app::models::{
    AgentRun, CodeHost, Integration, Organization, Project, Provider, Role, RunEvent, RunMode, RunStatus,
};
use laravel::db::Json;
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::Value;

use common::{IMAGE, github, gitlab, member};

const OTHER_HEAD: &str = "f00df00df00df00df00df00df00df00df00df00d";

#[laravel::test(app = common::app)]
async fn a_merged_pull_request_is_timed_from_delivery_to_merge(_app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let project = hosted(&organization, Provider::Github).await?;
    let merged = delivered(&project, Provider::Github, 5, github::DELIVERED).await?;
    let open = delivered(&project, Provider::Github, 6, github::DELIVERED).await?;
    let closed = delivered(&project, Provider::Github, 7, github::DELIVERED).await?;
    let merged_at = later(2);
    let http = fake_github(move |number| match number {
        5 => {
            json!({ "state": "closed", "merged_at": merged_at, "closed_at": merged_at, "head": { "sha": github::DELIVERED } })
        }
        6 => json!({ "state": "open", "merged_at": null, "closed_at": null, "head": { "sha": github::DELIVERED } }),
        _ => {
            json!({ "state": "closed", "merged_at": null, "closed_at": merged_at, "head": { "sha": github::DELIVERED } })
        }
    });

    let checked = merges::check().await?;
    assert_eq!((checked.asked, checked.merged, checked.closed), (3, 1, 1));
    assert!(checked.failed.is_empty(), "{:?}", checked.failed);
    http.assert_not_sent(|request| !request.has_header("authorization", &format!("Bearer {}", github::TOKEN)));

    let run = AgentRun::find_or_fail(merged.id).await?;
    let outcome = run.outcome.expect("an outcome").0;
    assert_eq!(outcome.state, OutcomeState::Merged);
    assert_eq!(outcome.at, merged_at);
    assert_eq!(outcome.head.as_deref(), Some(github::DELIVERED));
    let event = last_event(merged.id).await?;
    assert_eq!(event.kind, "delivery.merged");
    assert_eq!(payload(&event)["as_delivered"], json!(true));
    journal::verify(merged.id).await?;

    assert!(
        AgentRun::find_or_fail(open.id).await?.outcome.is_none(),
        "an open request is asked again later"
    );
    let closed = AgentRun::find_or_fail(closed.id).await?;
    assert_eq!(closed.outcome.expect("an outcome").0.state, OutcomeState::Closed);
    assert_eq!(last_event(closed.id).await?.kind, "delivery.closed");

    let metrics = metrics::for_organization(&organization, 30, None).await?;
    assert_eq!((metrics.merged, metrics.closed_unmerged), (1, 1));
    assert_eq!(metrics.merged_with_other_commits, 0);
    assert_eq!(metrics.time_to_merge.count, 1);
    let seconds = metrics.time_to_merge.median_seconds.expect("a median");
    assert!((2 * 3600 - 60..=2 * 3600 + 60).contains(&seconds), "{seconds}");
    assert!(
        metrics
            .not_measured
            .iter()
            .all(|line| !line.starts_with("Time to merge")),
        "{:?}",
        metrics.not_measured
    );

    // Only the open request is asked about again.
    merges::check().await?;
    let asked = |number: &str| {
        http.sent()
            .iter()
            .filter(|request| request.url().ends_with(&format!("/pulls/{number}")))
            .count()
    };
    assert_eq!((asked("5"), asked("6")), (1, 2));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_request_merged_with_commits_no_one_approved_is_counted(_app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let project = hosted(&organization, Provider::Github).await?;
    let run = delivered(&project, Provider::Github, 5, github::DELIVERED).await?;
    let merged_at = later(1);
    let _http = fake_github(
        move |_| json!({ "state": "closed", "merged_at": merged_at, "closed_at": merged_at, "head": { "sha": OTHER_HEAD } }),
    );

    merges::check().await?;

    let outcome = AgentRun::find_or_fail(run.id).await?.outcome.expect("an outcome").0;
    assert_eq!(outcome.head.as_deref(), Some(OTHER_HEAD));
    let event = last_event(run.id).await?;
    assert_eq!(payload(&event)["as_delivered"], json!(false));
    assert_eq!(payload(&event)["head"], json!(OTHER_HEAD));
    let metrics = metrics::for_organization(&organization, 30, None).await?;
    assert_eq!((metrics.merged, metrics.merged_with_other_commits), (1, 1));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_gitlab_merge_request_is_read_by_its_iid(_app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let project = hosted(&organization, Provider::Gitlab).await?;
    let merged = delivered(&project, Provider::Gitlab, 9, gitlab::DELIVERED).await?;
    let closed = delivered(&project, Provider::Gitlab, 10, gitlab::DELIVERED).await?;
    let at = later(3);
    let http = client::fake()
        .with("gitlab.test/api/v4/*", move |request: &Request| {
            match request.url().rsplit('/').next() {
                Some("9") => client::response()
                    .json(json!({ "state": "merged", "merged_at": at, "closed_at": null, "sha": gitlab::DELIVERED })),
                Some("10") => client::response()
                    .json(json!({ "state": "closed", "merged_at": null, "closed_at": at, "sha": gitlab::DELIVERED })),
                _ => client::response().status(404),
            }
        })
        .prevent_stray_requests();

    let checked = merges::check().await?;
    assert_eq!((checked.merged, checked.closed), (1, 1));
    http.assert_sent(|request| request.url().ends_with("/projects/acme%2Fdemo/merge_requests/9"));

    let outcome = AgentRun::find_or_fail(merged.id).await?.outcome.expect("an outcome").0;
    assert_eq!((outcome.state, outcome.at), (OutcomeState::Merged, at));
    assert_eq!(outcome.head.as_deref(), Some(gitlab::DELIVERED));
    let closed = AgentRun::find_or_fail(closed.id).await?;
    assert_eq!(closed.outcome.expect("an outcome").0.state, OutcomeState::Closed);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_host_that_fails_leaves_its_runs_to_the_next_check(_app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let project = hosted(&organization, Provider::Github).await?;
    let failing = delivered(&project, Provider::Github, 5, github::DELIVERED).await?;
    let fine = delivered(&project, Provider::Github, 6, github::DELIVERED).await?;
    let merged_at = later(1);
    let _http = client::fake()
        .with("api.github.test/*", move |request: &Request| {
            if request.url().ends_with("/pulls/5") {
                return client::response().status(502);
            }
            client::response().json(
                json!({ "state": "closed", "merged_at": merged_at, "closed_at": merged_at, "head": { "sha": github::DELIVERED } }),
            )
        })
        .prevent_stray_requests();

    let checked = merges::check().await?;
    assert_eq!(checked.merged, 1);
    assert_eq!(checked.failed.len(), 1);
    assert_eq!(checked.failed[0].0, failing.id);
    assert!(
        !checked.failed[0].1.contains(github::TOKEN),
        "errors never carry the token"
    );
    assert!(AgentRun::find_or_fail(failing.id).await?.outcome.is_none());
    assert!(AgentRun::find_or_fail(fine.id).await?.outcome.is_some());
    assert_eq!(
        last_event(failing.id).await?.kind,
        "delivered",
        "a failed check adds nothing to the journal"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_metrics_page_shows_time_to_merge(app: Application) -> laravel::Result<()> {
    let organization = Organization::factory().create().await?;
    let project = hosted(&organization, Provider::Github).await?;
    delivered(&project, Provider::Github, 5, github::DELIVERED).await?;
    let merged_at = later(1);
    let _http = fake_github(
        move |_| json!({ "state": "closed", "merged_at": merged_at, "closed_at": merged_at, "head": { "sha": OTHER_HEAD } }),
    );
    merges::check().await?;

    let chief = member(&organization, Role::ChiefEngineer).await?;
    let metrics = "organizations.0.metrics";
    app.get("/metrics")
        .acting_as(&chief)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Metrics/Index")
        .equals(&format!("{metrics}.merged"), 1)
        .equals(&format!("{metrics}.merged_with_other_commits"), 1)
        .equals(&format!("{metrics}.time_to_merge.count"), 1)
        .has_count(&format!("{metrics}.not_measured"), 3);
    Ok(())
}

/// A project on `provider`, whose integration reaches the faked API.
async fn hosted(organization: &Organization, provider: Provider) -> laravel::Result<Project> {
    let (code_host, api) = match provider {
        Provider::Gitlab => (CodeHost::Gitlab, gitlab::API),
        _ => (CodeHost::Github, github::API),
    };
    let account = create!(Integration {
        organization_id: organization.id,
        provider,
        settings: json!({ "api_url": api }),
        token: github::TOKEN,
    })
    .await?;
    create!(Project {
        organization_id: organization.id,
        name: "demo",
        code_host,
        integration_id: Some(account.id),
        repo: "acme/demo",
        default_branch: "main",
        data_class: "internal",
        image: IMAGE,
        agent_command: vec!["true".to_string()],
    })
    .await
}

/// A run that delivered `commit` as request `number`, journaled as delivered now.
async fn delivered(project: &Project, provider: Provider, number: u64, commit: &str) -> laravel::Result<AgentRun> {
    let organization = Organization::find_or_fail(project.organization_id).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let run = create!(AgentRun {
        project_id: project.id,
        requested_by_id: engineer.id,
        ticket: "Fix add",
        mode: RunMode::Build,
        status: RunStatus::Delivered,
        rule_version_ids: Vec::<u64>::new(),
        agent: "command",
        base_ref: "main",
        delivery: Some(Json(DeliveryRecord {
            ready: false,
            provider,
            branch: format!("tollgate/run-{number}"),
            commit: commit.to_string(),
            url: format!("https://code.test/acme/demo/{number}"),
            number: Some(number),
        })),
    })
    .await?;
    journal::record(&run, "delivered", json!({ "commit": commit })).await?;
    Ok(run)
}

/// GitHub's pull request API, answering each pull request number with `pull`.
fn fake_github(pull: impl Fn(u64) -> Value + Send + Sync + 'static) -> HttpFake {
    client::fake()
        .with("api.github.test/repos/acme/demo/pulls/*", move |request: &Request| {
            let number = request
                .url()
                .rsplit('/')
                .next()
                .and_then(|n| n.parse().ok())
                .unwrap_or(0);
            client::response().json(pull(number))
        })
        .prevent_stray_requests()
}

/// `hours` from now, to the second, as the hosts report times.
fn later(hours: i64) -> Timestamp {
    Timestamp::from_second(Timestamp::now().as_second() + hours * 3600).unwrap()
}

async fn last_event(run_id: u64) -> laravel::Result<RunEvent> {
    RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run_id))
        .order_by(RunEvent::seq.desc())
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("no events"))
}

fn payload(event: &RunEvent) -> Value {
    serde_json::from_str(&event.payload).unwrap()
}
