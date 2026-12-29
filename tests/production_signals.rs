//! Acceptance (V44): whoever manages an organization's services says on the project's page
//! which Sentry project, PagerDuty service or Datadog tag is its own. They pick it from what
//! the service lists, only what Tollgate can read there is taken, and the page says what is
//! still missing before Tollgate proposes anything.

mod common;

use std::io::ErrorKind;

use app::actions::improvements;
use app::integrations::Connection;
use app::integrations::mcp::Refusal;
use app::models::{
    CheckSpec, Improvement, ImprovementsDocument, Integration, Organization, OrganizationEvent, Project, Provider,
    Role, RuleDocument, RuleLevel, RuleSet, RuleStatus, RuleVersion, TestsDocument, User,
};
use laravel::cache;
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use common::datadog::{self, Datadog};
use common::pagerduty::{self, PagerDuty};
use common::sentry::{self, Sentry};
use common::{Scratch, active_rules, demo_repo, member, signals};

/// Rules that ask for a test, an alert and a runbook.
fn asking() -> RuleDocument {
    RuleDocument {
        writable: Some(vec!["**".into()]),
        checks: vec![CheckSpec {
            name: "tests".into(),
            command: vec!["true".into()],
        }],
        improvements: Some(ImprovementsDocument {
            tests: vec!["tests/**".into()],
            alerts: vec!["monitoring/**".into()],
            docs: vec!["docs/runbooks/**".into()],
        }),
        ..RuleDocument::default()
    }
}

/// A place a service lists, and what is said once a project hears from it.
struct Place {
    source: &'static str,
    offered: Value,
    id: &'static str,
    said: &'static str,
    /// What looking there proposes.
    proposes: usize,
}

fn places() -> [Place; 3] {
    [
        Place {
            source: "sentry",
            offered: json!([
                { "id": "demo-api", "name": "Demo API" },
                { "id": "web", "name": "Web shop" },
            ]),
            id: "demo-api",
            said: "demo hears from Demo API at Sentry. It has 2 resolved errors from the last 14 days.",
            proposes: 2,
        },
        Place {
            source: "pagerduty",
            offered: json!([
                { "id": pagerduty::SERVICE, "name": "Checkout" },
                // Its name hides something, and would be read as another one's.
                { "id": "PODD", "name": "PODD" },
                { "id": "PSEARCH", "name": "Search" },
            ]),
            id: pagerduty::SERVICE,
            said: "demo hears from Checkout at PagerDuty. It has 2 resolved incidents from the last 14 days.",
            proposes: 2,
        },
        Place {
            source: "datadog",
            // Those that name a service come first.
            offered: json!([
                { "id": "service:billing", "name": "service:billing" },
                { "id": datadog::TAG, "name": datadog::TAG },
                { "id": "env:production", "name": "env:production" },
            ]),
            id: datadog::TAG,
            said: "demo hears from service:checkout at Datadog. It has 2 monitors that fired in the last 14 days and recovered.",
            proposes: 2,
        },
    ]
}

async fn connect(organization: &Organization, provider: Provider) -> laravel::Result<Integration> {
    let (settings, token) = match provider {
        Provider::Sentry => (
            json!({ "url": sentry::URL, "organization": "acme" }),
            sentry::TOKEN.to_string(),
        ),
        Provider::Pagerduty => (json!({ "url": pagerduty::URL }), pagerduty::TOKEN.to_string()),
        _ => (
            json!({ "url": datadog::URL }),
            format!("{}:{}", datadog::API_KEY, datadog::APPLICATION_KEY),
        ),
    };
    create!(Integration {
        organization_id: organization.id,
        provider,
        settings,
        token,
    })
    .await
}

/// An organization with all three services connected, whoever manages them, and a project.
async fn watched(scratch: &mut Scratch, rules: RuleDocument) -> laravel::Result<(Organization, User, Project)> {
    let organization = Organization::factory().create().await?;
    active_rules(&organization, rules).await?;
    let repo = demo_repo(scratch);
    let project = common::project(&organization, &repo, &["true"]).await?;
    for provider in [Provider::Sentry, Provider::Pagerduty, Provider::Datadog] {
        connect(&organization, provider).await?;
    }
    let person = member(&organization, Role::ChiefEngineer).await?;
    Ok((organization, person, project))
}

async fn choose(app: &Application, user: &User, project: &Project, source: &str, place: &str) -> TestResponse {
    app.put(format!("/projects/{}/signals/{source}", project.id))
        .acting_as(user)
        .from(&format!("/projects/{}/edit", project.id))
        .form([("place", place)])
        .await
}

/// What the page says about `source`.
async fn row(app: &Application, user: &User, project: &Project, source: &str) -> Value {
    let page = app.get(format!("/projects/{}/edit", project.id)).acting_as(user).await;
    page.assert_ok();
    let page = page.assert_inertia();
    let rows = page.prop("signals.sources").unwrap().as_array().unwrap();
    rows.iter().find(|row| row["source"] == source).unwrap().clone()
}

/// What the page says of rules under which what a source saw can become a proposal.
fn open() -> Value {
    json!({ "state": "open", "version": null, "missing": [], "blocked": [] })
}

/// The rules that hold for `project` alone.
async fn own_rules(project: &Project) -> laravel::Result<RuleSet> {
    create!(RuleSet {
        organization_id: project.organization_id,
        level: RuleLevel::Repo,
        project_id: project.id,
        name: "demo",
    })
    .await
}

async fn version(
    set: &RuleSet,
    number: i32,
    document: &RuleDocument,
    status: RuleStatus,
    by: &User,
) -> laravel::Result<RuleVersion> {
    create!(RuleVersion {
        rule_set_id: set.id,
        number,
        document: document.clone(),
        fingerprint: document.fingerprint(),
        status,
        proposed_by_id: by.id,
    })
    .await
}

/// What `project` hears from, in the order the page has it.
async fn heard(project: &Project) -> laravel::Result<[Option<String>; 3]> {
    let project = Project::find_or_fail(project.id).await?;
    Ok([
        project.sentry_project,
        project.pagerduty_service,
        project.datadog_monitor_tag,
    ])
}

async fn journaled(organization: &Organization) -> laravel::Result<Vec<Value>> {
    let events = OrganizationEvent::query()
        .filter(OrganizationEvent::organization_id.eq(organization.id) & OrganizationEvent::kind.eq("project.changed"))
        .order_by(OrganizationEvent::seq.asc())
        .get()
        .await?;
    Ok(events
        .iter()
        .map(|event| serde_json::from_str(&event.payload).unwrap())
        .collect())
}

#[laravel::test(app = common::app)]
async fn a_project_hears_from_the_place_a_person_picks(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let _http = signals::fake(Sentry::default(), PagerDuty::default(), Datadog::default());
    let (organization, person, project) = watched(&mut scratch, asking()).await?;
    let address = format!("/projects/{}/signals", project.id);

    for (at, place) in places().into_iter().enumerate() {
        let source = place.source;
        assert_eq!(
            row(&app, &person, &project, source).await,
            json!({
                "source": source,
                "connected": true,
                "problem": null,
                "place": null,
                "called": null,
                "rules": open(),
                "waiting": 0,
            })
        );
        // The service is asked only once someone wants to choose.
        let page = app
            .get(format!("/projects/{}/edit?signals={source}", project.id))
            .acting_as(&person)
            .await;
        page.assert_ok()
            .assert_inertia()
            .missing("offered")
            .reload_only(&["offered"])
            .await
            .equals(
                "offered",
                json!({ "source": source, "places": place.offered, "problem": null }),
            );

        choose(&app, &person, &project, source, place.id)
            .await
            .assert_redirect_to(format!("/projects/{}/edit", project.id))
            .assert_session_has("status", place.said);
        let mut expected = [None, None, None];
        expected[at] = Some(place.id.to_string());
        assert_eq!(heard(&project).await?, expected);
        let said = journaled(&organization).await?.pop().unwrap();
        assert_eq!(said["project"]["name"], "demo");
        assert_eq!(said["before"][source], Value::Null);
        assert_eq!(said["after"][source], place.id);
        assert_eq!(said["by"]["id"], person.id);

        // Nobody waits for the next round to see what comes of it.
        app.post(format!("{address}/checks"))
            .acting_as(&person)
            .from(&format!("/projects/{}/edit", project.id))
            .await
            .assert_session_has("status", format!("Looked just now: {} new proposals.", place.proposes));
        let found = Improvement::query()
            .filter(Improvement::project_id.eq(project.id))
            .get()
            .await?;
        assert_eq!(found.len(), place.proposes);
        let now = row(&app, &person, &project, source).await;
        assert_eq!(now["place"], place.id);
        // An ID of PagerDuty's says nothing to anybody.
        let called = if source == "pagerduty" {
            json!("Checkout")
        } else {
            Value::Null
        };
        assert_eq!(now["called"], called);
        assert_eq!(now["waiting"], place.proposes);
        app.post(format!("{address}/checks"))
            .acting_as(&person)
            .from(&format!("/projects/{}/edit", project.id))
            .await
            .assert_session_has("status", "Looked just now: nothing new.");

        app.delete(format!("{address}/{source}"))
            .acting_as(&person)
            .from(&format!("/projects/{}/edit", project.id))
            .await
            .assert_redirect_to(format!("/projects/{}/edit", project.id));
        assert_eq!(heard(&project).await?, [None, None, None]);
        let said = journaled(&organization).await?.pop().unwrap();
        assert_eq!(said["before"][source], place.id);
        assert_eq!(said["after"][source], Value::Null);
        for one in found {
            one.delete().await?;
        }
    }
    Ok(())
}

/// Choosing one leaves the others as they are.
#[laravel::test(app = common::app)]
async fn a_project_can_hear_from_all_of_them(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let _http = signals::fake(Sentry::default(), PagerDuty::default(), Datadog::default());
    let (_, person, project) = watched(&mut scratch, asking()).await?;
    for place in places() {
        choose(&app, &person, &project, place.source, place.id)
            .await
            .assert_session_has("status", place.said);
    }
    let every = places().map(|place| Some(place.id.to_string()));
    assert_eq!(heard(&project).await?, every);
    app.delete(format!("/projects/{}/signals/pagerduty", project.id))
        .acting_as(&person)
        .await;
    assert_eq!(heard(&project).await?, [every[0].clone(), None, every[2].clone()]);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_a_place_tollgate_can_read_is_taken(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (organization, person, project) = watched(&mut scratch, asking()).await?;
    {
        let _http = signals::fake(Sentry::default(), PagerDuty::default(), Datadog::default());
        for (source, place, problem) in [
            ("sentry", "", "Choose one from the list."),
            (
                "sentry",
                "someone-elses",
                "Sentry doesn't list that one. Choose one from the list.",
            ),
            (
                "sentry",
                "../demo-api",
                "Sentry doesn't list that one. Choose one from the list.",
            ),
            (
                "pagerduty",
                "PELSEWHERE",
                "PagerDuty doesn't list that one. Choose one from the list.",
            ),
            (
                "datadog",
                "service:elsewhere",
                "Datadog doesn't list that one. Choose one from the list.",
            ),
            // It is in the list, but closed to whoever connected Sentry.
            (
                "sentry",
                "web",
                "Sentry lists Web shop, but Tollgate couldn't read it. Try again in a moment, connect Sentry as someone who may read it, or choose another one.",
            ),
        ] {
            choose(&app, &person, &project, source, place)
                .await
                .assert_invalid_messages(&[("place", problem)]);
            assert_eq!(heard(&project).await?, [None, None, None], "{source} {place}");
        }
    }

    let _http = signals::fake(
        Sentry {
            down: true,
            ..Sentry::default()
        },
        PagerDuty::default(),
        Datadog::default(),
    );
    let unanswered = "Sentry didn't answer. Try again in a moment.";
    choose(&app, &person, &project, "sentry", "demo-api")
        .await
        .assert_invalid_messages(&[("place", unanswered)]);
    app.get(format!("/projects/{}/edit?signals=sentry", project.id))
        .acting_as(&person)
        .await
        .assert_inertia()
        .reload_only(&["offered"])
        .await
        .equals(
            "offered",
            json!({ "source": "sentry", "places": [], "problem": unanswered }),
        );

    // A key Datadog no longer takes.
    let mut datadog = Integration::first_where(
        Integration::organization_id.eq(organization.id) & Integration::provider.eq(Provider::Datadog),
    )
    .await?
    .unwrap();
    update!(datadog { token: "gone:gone" }).await?;
    choose(&app, &person, &project, "datadog", datadog::TAG)
        .await
        .assert_invalid_messages(&[(
            "place",
            "Datadog doesn't let Tollgate list what it has. Connect it again on the Integrations page.",
        )]);
    datadog.delete().await?;
    choose(&app, &person, &project, "datadog", datadog::TAG)
        .await
        .assert_invalid_messages(&[("place", "Set up the Datadog integration first.")]);
    assert_eq!(heard(&project).await?, [None, None, None]);
    assert!(journaled(&organization).await?.is_empty());
    Ok(())
}

/// Tollgate reads nothing before the rules ask for it, so the page says that they don't, and
/// which rules someone would change.
#[laravel::test(app = common::app)]
async fn the_page_says_what_is_still_missing(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let only_tests = RuleDocument {
        improvements: Some(ImprovementsDocument {
            tests: vec!["tests/**".into()],
            ..ImprovementsDocument::default()
        }),
        ..asking()
    };
    let (organization, person, mut project) = watched(&mut scratch, only_tests).await?;
    update!(project {
        sentry_project: Some("demo-api".to_string()),
        datadog_monitor_tag: Some(datadog::TAG.to_string()),
    })
    .await?;
    let shown = async |source: &'static str| row(&app, &person, &project, source).await;
    assert_eq!(shown("sentry").await["rules"], open());
    for (source, missing) in [("pagerduty", json!(["alert", "doc"])), ("datadog", json!(["doc"]))] {
        assert_eq!(
            shown(source).await["rules"],
            json!({ "state": "silent", "version": null, "missing": missing, "blocked": [] })
        );
    }

    let rules_to_change = async || -> Value {
        app.get(format!("/projects/{}/edit", project.id))
            .acting_as(&person)
            .await
            .assert_inertia()
            .prop("signals.rule_set")
            .cloned()
            .unwrap()
    };
    let of_the_organization = RuleSet::first_where(RuleSet::organization_id.eq(organization.id))
        .await?
        .unwrap();
    assert_eq!(rules_to_change().await, of_the_organization.id);
    // Its own are enough, and then nothing changes for any other project.
    let own = own_rules(&project).await?;
    assert_eq!(rules_to_change().await, own.id);

    // An alert alone is half of what PagerDuty leads to.
    let alerts = RuleDocument {
        improvements: Some(ImprovementsDocument {
            alerts: vec!["monitoring/**".into()],
            ..ImprovementsDocument::default()
        }),
        ..RuleDocument::default()
    };
    let mut asks = version(&own, 1, &alerts, RuleStatus::Active, &person).await?;
    let half = json!({ "state": "open", "version": null, "missing": ["doc"], "blocked": [] });
    assert_eq!(shown("pagerduty").await["rules"], half);
    // Nobody can say what rules ask for that somebody changed behind Tollgate's back.
    update!(asks { fingerprint: "changed" }).await?;
    let unread = json!({ "state": "unread", "version": null, "missing": [], "blocked": [] });
    assert_eq!(shown("sentry").await["rules"], unread);
    asks.delete().await?;

    let connected = async |provider| {
        Integration::first_where(Integration::organization_id.eq(organization.id) & Integration::provider.eq(provider))
            .await
    };
    let mut sentry = connected(Provider::Sentry).await?.unwrap();
    update!(sentry {
        settings: json!({ "url": sentry::URL, "organization": "acme", "problem": "Sentry doesn't accept this token." }),
    })
    .await?;
    assert_eq!(shown("sentry").await["problem"], "Sentry doesn't accept this token.");
    connected(Provider::Datadog).await?.unwrap().delete().await?;
    let gone = shown("datadog").await;
    assert_eq!(gone["connected"], false);
    assert_eq!(gone["place"], datadog::TAG);
    Ok(())
}

/// Most looks happen with nobody there. One that failed would look like a quiet week.
#[laravel::test(app = common::app)]
async fn the_page_says_what_could_not_be_read(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (_, person, mut project) = watched(&mut scratch, asking()).await?;
    update!(project {
        sentry_project: Some("demo-api".to_string()),
        datadog_monitor_tag: Some(datadog::TAG.to_string()),
    })
    .await?;
    let address = format!("/projects/{}/edit", project.id);
    let looked = async || -> Value {
        let page = app.get(&address).acting_as(&person).await;
        page.assert_inertia().prop("signals.looked").cloned().unwrap()
    };
    assert_eq!(looked().await, Value::Null);

    app.freeze_second();
    let gone = Sentry {
        down: true,
        ..Sentry::default()
    };
    {
        let _http = signals::fake(gone, PagerDuty::default(), Datadog::default());
        let collected = improvements::collect().await?;
        assert_eq!(collected.proposed, 2);
        assert_eq!(collected.failed.len(), 1);
    }
    let last = json!(laravel::now().timestamp());
    assert_eq!(
        looked().await,
        json!({ "at": last, "read": ["datadog"], "unread": ["sentry"] })
    );

    app.travel(1.hour());
    let _http = signals::fake(Sentry::default(), PagerDuty::default(), Datadog::default());
    app.post(format!("/projects/{}/signals/checks", project.id))
        .acting_as(&person)
        .from(&address)
        .await
        .assert_session_has("status", "Looked just now: 2 new proposals.");
    let now = json!(laravel::now().timestamp());
    assert_ne!(now, last);
    let both = json!({ "at": now, "read": ["sentry", "datadog"], "unread": [] });
    assert_eq!(looked().await, both);

    // How it went at the last place says nothing about another one.
    choose(&app, &person, &project, "pagerduty", pagerduty::SERVICE).await;
    assert_eq!(looked().await, Value::Null);
    // And where nothing is read, nobody looked.
    for source in ["sentry", "pagerduty", "datadog"] {
        app.delete(format!("/projects/{}/signals/{source}", project.id))
            .acting_as(&person)
            .await;
    }
    let collected = improvements::look(&Project::find_or_fail(project.id).await?).await?;
    assert!(collected.is_some_and(|read| read.is_empty()));
    assert_eq!(looked().await, Value::Null);
    Ok(())
}

/// One error that is gone doesn't keep the next one from being read, and nobody takes what was
/// found for all there is.
#[laravel::test(app = common::app)]
async fn a_look_that_misses_something_says_so(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let one_gone = Sentry {
        one_gone: true,
        ..Sentry::default()
    };
    let _http = signals::fake(one_gone, PagerDuty::default(), Datadog::default());
    let (_, person, mut project) = watched(&mut scratch, asking()).await?;
    update!(project {
        sentry_project: Some("demo-api".to_string()),
    })
    .await?;
    let look = async || {
        app.post(format!("/projects/{}/signals/checks", project.id))
            .acting_as(&person)
            .from(&format!("/projects/{}/edit", project.id))
            .await
    };
    look().await.assert_session_has(
        "status",
        "Looked just now: 1 new proposal. Sentry couldn't be read in full, so something may be missing.",
    );
    let mut found = Improvement::query().get().await?;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].reference, "DEMO-API-2");
    look().await.assert_session_has(
        "status",
        "Looked just now. Sentry couldn't be read in full, so something may be missing.",
    );
    // The hourly look counts what it found there as well.
    found.remove(0).delete().await?;
    let collected = improvements::collect().await?;
    assert_eq!((collected.proposed, collected.failed.len()), (1, 1));
    Ok(())
}

/// Whoever stopped answering won't for the next error either, and each try takes its time.
#[laravel::test(app = common::app)]
async fn a_service_that_stops_answering_is_asked_no_further(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let http = client::fake()
        .with("sentry.test/*/events/latest/", client::failed_connection())
        .with("sentry.test/*", |request: &Request| {
            sentry::respond(&Sentry::default(), request)
        })
        .prevent_stray_requests();
    let (_, _, mut project) = watched(&mut scratch, asking()).await?;
    update!(project {
        sentry_project: Some("demo-api".to_string()),
    })
    .await?;
    let collected = improvements::collect().await?;
    assert_eq!((collected.proposed, collected.failed.len()), (0, 1));
    http.assert_sent(|request| request.url().contains("/issues/1001/events/"));
    http.assert_not_sent(|request| request.url().contains("/issues/1002/events/"));
    Ok(())
}

/// Two that look at once would propose the same twice, and one that waited for its turn would
/// read what the project no longer hears from.
#[laravel::test(app = common::app)]
async fn one_look_at_a_time_reads_what_the_project_hears_from_now(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let http = signals::fake(Sentry::default(), PagerDuty::default(), Datadog::default());
    let (_, person, mut project) = watched(&mut scratch, asking()).await?;
    update!(project {
        sentry_project: Some("demo-api".to_string()),
    })
    .await?;
    let other = cache::lock(&format!("signals:{}", project.id), 1.minutes())?;
    assert!(other.acquire().await?);
    app.post(format!("/projects/{}/signals/checks", project.id))
        .acting_as(&person)
        .from(&format!("/projects/{}/edit", project.id))
        .await
        .assert_session_has(
            "status",
            "Tollgate is looking there right now. Open this page again in a moment.",
        );
    assert!(improvements::collect().await?.failed.is_empty());
    http.assert_sent_count(0);
    other.release().await?;

    // Someone removed the project, or had it hear from nothing, since the look was asked for.
    let before = Project::find_or_fail(project.id).await?;
    update!(project {
        removed_at: Some(laravel::now().timestamp())
    })
    .await?;
    improvements::look(&before).await?;
    update!(project {
        removed_at: None,
        sentry_project: None,
    })
    .await?;
    improvements::look(&before).await?;
    http.assert_sent_count(0);
    Ok(())
}

/// Whoever comes back before somebody approved the change sees which version it is in, and
/// doesn't propose it again.
#[laravel::test(app = common::app)]
async fn the_page_names_the_version_that_would_ask(app: Application) -> laravel::Result<()> {
    use RuleStatus::{Active, Pending, Retired};

    let mut scratch = Scratch::new();
    let silent = RuleDocument {
        improvements: None,
        ..asking()
    };
    let only_docs = RuleDocument {
        improvements: Some(ImprovementsDocument {
            docs: vec!["docs/**".into()],
            ..ImprovementsDocument::default()
        }),
        ..asking()
    };
    let (organization, person, mut project) = watched(&mut scratch, silent.clone()).await?;
    let shown = async |source: &'static str| {
        let rules = row(&app, &person, &project, source).await["rules"].clone();
        (rules["state"].clone(), rules["version"].clone())
    };
    let nobody_asks = (json!("silent"), Value::Null);
    let waits = |version: &RuleVersion| (json!("waits"), json!({ "id": version.id, "number": version.number }));
    let rules = RuleSet::first_where(RuleSet::organization_id.eq(organization.id))
        .await?
        .unwrap();
    // One that is only tried asks for nothing, and one of another team's rules says nothing here.
    let mut tried = version(&rules, 2, &asking(), Pending, &person).await?;
    update!(tried { shadow: true }).await?;
    let elsewhere = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Team,
        team: "elsewhere".to_string(),
        name: "elsewhere",
    })
    .await?;
    let mut theirs = version(&elsewhere, 1, &asking(), Pending, &person).await?;
    assert_eq!(shown("sentry").await, nobody_asks);

    let runbooks = version(&rules, 3, &only_docs, Pending, &person).await?;
    assert_eq!(shown("sentry").await, nobody_asks);
    assert_eq!(shown("datadog").await, waits(&runbooks));
    // Runbooks are half of what PagerDuty leads to.
    assert_eq!(
        row(&app, &person, &project, "pagerduty").await["rules"],
        json!({
            "state": "waits",
            "version": { "id": runbooks.id, "number": 3 },
            "missing": ["alert"],
            "blocked": [],
        })
    );
    let mut all = version(&rules, 4, &asking(), Pending, &person).await?;
    let mut last = version(&rules, 5, &silent, Pending, &person).await?;
    for source in ["sentry", "pagerduty", "datadog"] {
        assert_eq!(shown(source).await, waits(&all), "{source}");
    }

    // Once runbooks are in force, the version that asks for the rest is still worth reading.
    let mut first = RuleVersion::first_where(RuleVersion::rule_set_id.eq(rules.id) & RuleVersion::number.eq(1))
        .await?
        .unwrap();
    update!(first { status: Retired }).await?;
    let mut runbooks = runbooks;
    update!(runbooks { status: Active }).await?;
    assert_eq!(shown("datadog").await, (json!("open"), Value::Null));
    assert_eq!(shown("pagerduty").await, (json!("open"), waits(&all).1));
    assert_eq!(shown("sentry").await, waits(&all));

    // Once that is in force, what still waits is a version that would ask for less.
    update!(runbooks { status: Retired }).await?;
    update!(all { status: Active }).await?;
    assert_eq!(row(&app, &person, &project, "sentry").await["rules"], open());

    // Its own page leads back to the projects that hear from there, for whoever can look now.
    let listening = async |who: &User, version: &RuleVersion| {
        let page = app.get(format!("/rule-versions/{}", version.id)).acting_as(who).await;
        page.assert_inertia().prop("listening").cloned()
    };
    assert_eq!(listening(&person, &all).await, Some(json!([])));
    update!(project {
        sentry_project: Some("demo-api".to_string())
    })
    .await?;
    let this_one = json!([{ "id": project.id, "name": project.name }]);
    assert_eq!(listening(&person, &all).await, Some(this_one));
    assert_eq!(listening(&person, &tried).await, Some(json!([])));
    update!(theirs { status: Active }).await?;
    assert_eq!(listening(&person, &theirs).await, Some(json!([])));
    let approver = member(&organization, Role::RuleApprover).await?;
    assert_eq!(listening(&approver, &all).await, Some(json!([])));

    // One that came before the version in force would take back what that changed.
    update!(all { status: Pending }).await?;
    update!(last { status: Active }).await?;
    assert_eq!(row(&app, &person, &project, "sentry").await["rules"]["state"], "silent");
    Ok(())
}

/// What no run could write is worth nothing to propose, so the page says what is in the way,
/// and whose rules someone would change.
#[laravel::test(app = common::app)]
async fn the_page_says_what_keeps_a_proposal_shut(app: Application) -> laravel::Result<()> {
    use RuleStatus::{Active, Pending};

    let mut scratch = Scratch::new();
    let shut = RuleDocument {
        writable: Some(vec!["src/**".into()]),
        protected: vec!["tests/**".into()],
        ..asking()
    };
    let (organization, person, project) = watched(&mut scratch, shut.clone()).await?;
    let shown = async |source: &'static str| row(&app, &person, &project, source).await["rules"].clone();
    let rules = RuleSet::first_where(RuleSet::organization_id.eq(organization.id))
        .await?
        .unwrap();
    let tests = json!({
        "kind": "test",
        "says": "A regression test would go to tests/**, which “Organization rules” protects.",
        "rule_set": rules.id,
        "tests_only": true,
    });
    let closed = json!({ "state": "closed", "version": null, "missing": [], "blocked": [tests] });
    assert_eq!(shown("sentry").await, closed);
    let left_out = |kind: &str, says: &str| {
        let says = format!("{says}, which “Organization rules” doesn't let agents change.");
        json!({ "kind": kind, "says": says, "rule_set": rules.id, "tests_only": false })
    };
    let alerts = left_out("alert", "An alert would go to monitoring/**");
    let docs = left_out("doc", "A runbook would go to docs/runbooks/**");
    assert_eq!(shown("pagerduty").await["blocked"], json!([alerts, docs]));

    // A version that lets somebody write one of them is the one to approve.
    let opened = RuleDocument {
        writable: Some(vec!["src/**".into(), "monitoring/**".into()]),
        protected: Vec::new(),
        tests: Some(TestsDocument {
            paths: vec!["tests/**".into()],
            always: None,
        }),
        ..asking()
    };
    let mut second = version(&rules, 2, &opened, Pending, &person).await?;
    let waits = json!({ "id": second.id, "number": 2 });
    assert_eq!(
        shown("sentry").await,
        json!({ "state": "waits", "version": waits, "missing": [], "blocked": [] })
    );
    assert_eq!(
        shown("pagerduty").await,
        json!({ "state": "waits", "version": waits, "missing": [], "blocked": [docs] })
    );

    // One that asks for what nobody could write needs another change first.
    let mut first = RuleVersion::first_where(RuleVersion::rule_set_id.eq(rules.id) & RuleVersion::number.eq(1))
        .await?
        .unwrap();
    let silent = RuleDocument {
        improvements: None,
        ..shut.clone()
    };
    let say = async |version: &mut RuleVersion, document: &RuleDocument| {
        update!(version {
            document: document.clone(),
            fingerprint: document.fingerprint(),
        })
        .await
    };
    say(&mut first, &silent).await?;
    say(&mut second, &shut).await?;
    let mut as_proposed = closed.clone();
    as_proposed["version"] = waits;
    assert_eq!(shown("sentry").await, as_proposed);
    second.delete().await?;

    // Whatever level is in the way, the page names its rules.
    let own = own_rules(&project).await?;
    let mut ours = version(&own, 1, &RuleDocument::default(), Active, &person).await?;
    let anywhere = |protected: &[&str], tests: &[&str], docs: &str| RuleDocument {
        writable: Some(vec!["**".into()]),
        protected: protected.iter().map(ToString::to_string).collect(),
        improvements: Some(ImprovementsDocument {
            tests: tests.iter().map(ToString::to_string).collect(),
            alerts: Vec::new(),
            docs: vec![docs.into()],
        }),
        ..asking()
    };
    let places_for_tests = |paths: &[&str]| RuleDocument {
        tests: Some(TestsDocument {
            paths: paths.iter().map(ToString::to_string).collect(),
            always: None,
        }),
        ..RuleDocument::default()
    };
    let of_their_own = RuleDocument {
        improvements: anywhere(&[], &["unit/**"], "docs/**").improvements,
        ..RuleDocument::default()
    };
    let nothing = RuleDocument::default();
    for (theirs, own_document, source, says, set, tests_only) in [
        (
            anywhere(&["**/tests/**"], &["tests/**"], "docs/**"),
            &nothing,
            "sentry",
            "A regression test would go to tests/**, but “Organization rules” protects **/tests/**.",
            rules.id,
            true,
        ),
        // More than tests is in there, so nobody opens it with one press.
        (
            anywhere(&["apps/**"], &["apps/web/tests/**", "apps/api/tests/**"], "docs/**"),
            &nothing,
            "sentry",
            "A regression test would go to apps/web/tests/** or apps/api/tests/**, but “Organization rules” protects apps/**.",
            rules.id,
            false,
        ),
        (
            anywhere(&[], &["tests/**"], "docs/**"),
            &places_for_tests(&["spec/**"]),
            "sentry",
            "A regression test would go to tests/**, which “demo” doesn't name as a place for tests.",
            own.id,
            false,
        ),
        // A test writer writes no runbooks, so letting one in wouldn't help.
        (
            anywhere(&["tests/**"], &["spec/**"], "tests/runbooks/**"),
            &nothing,
            "datadog",
            "A runbook would go to tests/runbooks/**, but “Organization rules” protects tests/**.",
            rules.id,
            false,
        ),
        (
            anywhere(&[], &["tests/**"], "docs/tests/**"),
            &places_for_tests(&["tests/**", "docs/tests/**"]),
            "datadog",
            "A runbook would go to docs/tests/**, which “demo” keeps for tests.",
            own.id,
            false,
        ),
        (
            anywhere(&[], &["tests/**"], "docs/**"),
            &of_their_own,
            "sentry",
            "A regression test would go to unit/**, but “Organization rules” gives such proposals other paths.",
            rules.id,
            false,
        ),
        (
            anywhere(&[], &["tests/**"], ".tollgate/**"),
            &nothing,
            "datadog",
            "A runbook would go to .tollgate/**, which no agent may ever change.",
            rules.id,
            false,
        ),
    ] {
        say(&mut first, &theirs).await?;
        say(&mut ours, own_document).await?;
        let now = shown(source).await;
        assert_eq!(now["state"], "closed", "{says}: {now}");
        assert_eq!(now["blocked"][0]["says"], says);
        assert_eq!(now["blocked"][0]["rule_set"], set, "{says}");
        assert_eq!(now["blocked"][0]["tests_only"], tests_only, "{says}");
    }
    Ok(())
}

/// Each button on the page opens the rules with one thing more turned on. The second one
/// keeps what the first asked for, although nobody approved that yet.
#[laravel::test(app = common::app)]
async fn the_next_button_adds_to_the_version_that_waits(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let silent = RuleDocument {
        improvements: None,
        ..asking()
    };
    let (organization, person, _) = watched(&mut scratch, silent.clone()).await?;
    let rules = RuleSet::first_where(RuleSet::organization_id.eq(organization.id))
        .await?
        .unwrap();
    let waiting = async |asked: &str| -> Value {
        let page = app
            .get(format!("/rule-sets/{}/versions/create{asked}", rules.id))
            .acting_as(&person)
            .await;
        // What changes is said from the version in force, whatever it starts from.
        page.assert_inertia()
            .equals("basedOn", 1)
            .missing("document.improvements")
            .prop("waiting")
            .cloned()
            .unwrap()
    };
    let turn_on = "?turn_on=pagerduty";
    assert_eq!(waiting(turn_on).await, Value::Null);
    let only_tests = RuleDocument {
        improvements: Some(ImprovementsDocument {
            tests: vec!["tests/**".into()],
            ..ImprovementsDocument::default()
        }),
        protected: vec!["spec/**".into()],
        ..asking()
    };
    let mut second = version(&rules, 2, &only_tests, RuleStatus::Pending, &person).await?;
    let mut tried = version(&rules, 3, &asking(), RuleStatus::Pending, &person).await?;
    update!(tried { shadow: true }).await?;

    let waits = waiting(turn_on).await;
    assert_eq!((&waits["id"], &waits["number"]), (&json!(second.id), &json!(2)));
    assert_eq!(waits["document"]["improvements"], json!({ "tests": ["tests/**"] }));
    let page = app
        .get(format!("/rule-sets/{}/versions/create{turn_on}", rules.id))
        .acting_as(&person)
        .await;
    page.assert_inertia().equals("closedTests", json!(["spec/**"]));
    // Whoever doesn't want that one starts from the rules in force, and so does whoever
    // only opened them. A button that leads to what keeps that one shut goes on from it.
    assert_eq!(waiting("?turn_on=pagerduty&from=in_force").await, Value::Null);
    assert_eq!(waiting("").await, Value::Null);
    assert_eq!(waiting("?from=waiting").await["number"], 2);

    // Nobody goes on from one that says something else than what was proposed.
    let mut changed = version(&rules, 5, &silent, RuleStatus::Pending, &person).await?;
    update!(changed { document: asking() }).await?;
    assert_eq!(waiting(turn_on).await["number"], 2);

    // One that came before the rules in force would take them back.
    let mut third = version(&rules, 4, &silent, RuleStatus::Active, &person).await?;
    let first = RuleVersion::first_where(RuleVersion::rule_set_id.eq(rules.id) & RuleVersion::number.eq(1))
        .await?
        .unwrap();
    first.delete().await?;
    update!(third { number: 1 }).await?;
    assert_eq!(waiting(turn_on).await["number"], 2);
    update!(second { number: 0 }).await?;
    assert_eq!(waiting(turn_on).await, Value::Null);
    Ok(())
}

/// Datadog's keys go in headers of their own, which a client would send on to wherever an
/// answer points.
#[laravel::test(app = common::app)]
async fn pasted_keys_go_no_further_than_the_service_they_are_for(_app: Application) -> laravel::Result<()> {
    let elsewhere = std::net::TcpListener::bind("127.0.0.1:0")?;
    elsewhere.set_nonblocking(true)?;
    let there = TcpListener::bind("127.0.0.1:0").await?;
    let settings = json!({ "url": datadog::URL, "api_url": format!("http://{}", there.local_addr()?) });
    let keys = format!("{}:{}", datadog::API_KEY, datadog::APPLICATION_KEY);
    let connection = Connection::new(Provider::Datadog, &settings, Some(keys));

    let points_elsewhere = async {
        let (mut stream, _) = there.accept().await?;
        let mut asked = Vec::new();
        while !asked.ends_with(b"\r\n\r\n") {
            assert_ne!(stream.read_buf(&mut asked).await?, 0);
        }
        let answer = format!(
            "HTTP/1.1 302 Found\r\nlocation: http://{}/api/v1/monitor/search\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            elsewhere.local_addr()?
        );
        stream.write_all(answer.as_bytes()).await?;
        Ok::<_, std::io::Error>(String::from_utf8_lossy(&asked).to_lowercase())
    };
    let (tags, asked) = tokio::join!(app::integrations::datadog::tags(&connection), points_elsewhere);
    assert!(asked?.contains(&format!("dd-api-key: {}", datadog::API_KEY.to_lowercase())));
    assert_eq!(tags.unwrap_err(), Refusal::Unanswered);
    assert_eq!(elsewhere.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_whoever_manages_the_services_says_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let http = signals::fake(Sentry::default(), PagerDuty::default(), Datadog::default());
    let (organization, person, mut project) = watched(&mut scratch, asking()).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let stranger = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    let address = format!("/projects/{}/signals", project.id);

    for (user, status) in [(&engineer, 403), (&stranger, 404)] {
        // Not even a mistake in the form says that the project is there.
        for place in ["demo-api", ""] {
            choose(&app, user, &project, "sentry", place)
                .await
                .assert_status(status);
        }
        app.put(format!("/projects/{}/account", project.id))
            .acting_as(user)
            .form([("integration_id", "")])
            .await
            .assert_status(status);
        app.delete(format!("{address}/sentry"))
            .acting_as(user)
            .await
            .assert_status(status);
        app.post(format!("{address}/checks"))
            .acting_as(user)
            .await
            .assert_status(status);
    }
    // Tickets come from Jira, and nothing that went wrong.
    for source in ["jira", "github", "elsewhere"] {
        choose(&app, &person, &project, source, "demo-api")
            .await
            .assert_not_found();
    }
    update!(project {
        removed_at: Some(laravel::now())
    })
    .await?;
    choose(&app, &person, &project, "sentry", "demo-api")
        .await
        .assert_status(409);
    app.post(format!("{address}/checks"))
        .acting_as(&person)
        .await
        .assert_status(409);
    assert_eq!(heard(&project).await?, [None, None, None]);
    http.assert_sent_count(0);
    Ok(())
}
