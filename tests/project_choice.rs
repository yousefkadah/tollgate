//! A person with several projects narrows every page to one of them. The choice is in the
//! page's address and stays with them from page to page. It only ever picks among the
//! projects they may see, and what waits for them elsewhere is still named.

mod common;

use app::models::{
    AgentRun, Improvement, ImprovementKind, ImprovementState, Organization, Project, ProjectUse, Provider, Role,
    RuleLevel, RuleSet, RuleStatus, RuleVersion, RunMode, RunStatus, User,
};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{Scratch, active_rules, demo_repo, member, org_rules, project};

/// Two projects of one organization, and an admin who sees both.
struct Place {
    organization: Organization,
    shop: Project,
    site: Project,
    admin: User,
    _scratch: Scratch,
}

async fn place() -> laravel::Result<Place> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    active_rules(&organization, org_rules()).await?;
    let shop = named(&organization, "shop", &mut scratch).await?;
    let site = named(&organization, "site", &mut scratch).await?;
    let admin = member(&organization, Role::ChiefEngineer).await?;
    Ok(Place {
        organization,
        shop,
        site,
        admin,
        _scratch: scratch,
    })
}

async fn named(organization: &Organization, name: &str, scratch: &mut Scratch) -> laravel::Result<Project> {
    let mut project = project(organization, &demo_repo(scratch), &["true"]).await?;
    update!(project { name }).await?;
    Ok(project)
}

async fn run(project: &Project, person: &User, status: RunStatus, ticket: &str) -> laravel::Result<AgentRun> {
    create!(AgentRun {
        project_id: project.id,
        requested_by_id: person.id,
        ticket,
        mode: RunMode::Build,
        status,
        rule_version_ids: Vec::<u64>::new(),
        agent: "claude-code",
        base_ref: "main",
    })
    .await
}

async fn proposal(project: &Project, title: &str) -> laravel::Result<Improvement> {
    create!(Improvement {
        project_id: project.id,
        kind: ImprovementKind::Test,
        provider: Provider::Sentry,
        external_id: title,
        reference: title,
        url: "",
        title,
        task: "The task.",
        hidden: Vec::<String>::new(),
        digest: "0".repeat(64),
        state: ImprovementState::Proposed,
    })
    .await
}

/// A rule set with a version that waits for an admin.
async fn pending_rules(
    organization: &Organization,
    level: RuleLevel,
    name: &str,
    team: Option<&str>,
    project: Option<&Project>,
    author: &User,
) -> laravel::Result<RuleSet> {
    let set = create!(RuleSet {
        organization_id: organization.id,
        level,
        team: team.map(str::to_string),
        project_id: project.map(|project| project.id),
        name,
    })
    .await?;
    let document = org_rules();
    let fingerprint = document.fingerprint();
    create!(RuleVersion {
        rule_set_id: set.id,
        number: 1,
        document,
        fingerprint,
        status: RuleStatus::Pending,
        proposed_by_id: author.id,
    })
    .await?;
    Ok(set)
}

/// What `key` says in each entry of the list at `path`, in order.
fn each(page: &Value, path: &str, key: &str) -> Vec<String> {
    let list = path.split('.').fold(page, |at, step| &at[step]);
    list.as_array()
        .unwrap_or_else(|| panic!("{path} is a list"))
        .iter()
        .map(|item| match &item[key] {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        })
        .collect()
}

/// The props of the page at `address`, as `person` sees them.
async fn props(app: &Application, person: &User, address: &str) -> Value {
    let page = app.get(address).acting_as(person).await;
    Value::Object(page.assert_ok().assert_inertia().page().props.clone())
}

#[laravel::test(app = common::app)]
async fn the_choice_stays_from_page_to_page(app: Application) -> laravel::Result<()> {
    let here = place().await?;
    run(&here.shop, &here.admin, RunStatus::Delivered, "Shop work").await?;
    run(&here.site, &here.admin, RunStatus::Delivered, "Site work").await?;
    proposal(&here.shop, "Shop error").await?;
    proposal(&here.site, "Site error").await?;

    let all = app.get("/runs").acting_as(&here.admin).await;
    all.assert_ok()
        .assert_inertia()
        .has_count("runs", 2)
        .equals("choice.id", ());

    let chosen = app
        .get(format!("/runs?project={}", here.shop.id))
        .acting_as(&here.admin)
        .await;
    chosen
        .assert_ok()
        .assert_session_has("project", here.shop.id)
        .assert_inertia()
        .has_count("runs", 1)
        .equals("runs.0.ticket", "Shop work")
        .equals("choice.id", here.shop.id)
        .equals("choice.missing", false);

    // The next page has no project in its address, and is still about the shop.
    let next = app
        .get("/improvements")
        .acting_as(&here.admin)
        .with_cookies_from(&chosen)
        .await;
    next.assert_ok()
        .assert_inertia()
        .has_count("improvements", 1)
        .equals("improvements.0.title", "Shop error")
        .equals("improvements.0.project_id", here.shop.id)
        .equals("choice.id", here.shop.id);

    let every = app
        .get("/runs?project=all")
        .acting_as(&here.admin)
        .with_cookies_from(&next)
        .await;
    every
        .assert_ok()
        .assert_session_missing("project")
        .assert_inertia()
        .has_count("runs", 2)
        .equals("choice.id", ());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_quiet_project_is_not_hidden_behind_a_busy_one(app: Application) -> laravel::Result<()> {
    let here = place().await?;
    run(&here.site, &here.admin, RunStatus::Delivered, "Long ago").await?;
    for number in 0..101 {
        run(&here.shop, &here.admin, RunStatus::Delivered, &format!("Shop {number}")).await?;
    }
    let page = app
        .get(format!("/runs?project={}", here.site.id))
        .acting_as(&here.admin)
        .await;
    page.assert_ok()
        .assert_inertia()
        .has_count("runs", 1)
        .equals("runs.0.ticket", "Long ago");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_project_out_of_reach_reads_like_one_that_never_was(app: Application) -> laravel::Result<()> {
    let here = place().await?;
    run(&here.shop, &here.admin, RunStatus::Delivered, "Shop work").await?;
    let elsewhere = place().await?;
    run(
        &elsewhere.shop,
        &elsewhere.admin,
        RunStatus::Delivered,
        "Someone else's",
    )
    .await?;
    let mut removed = here.site.clone();
    update!(removed {
        removed_at: Some(laravel::now().timestamp()),
    })
    .await?;

    let mut answers = Vec::new();
    for asked in [
        elsewhere.shop.id.to_string(),
        removed.id.to_string(),
        "999999".into(),
        "nonsense".into(),
    ] {
        let page = app
            .get(format!("/runs?project={asked}"))
            .acting_as(&here.admin)
            .with_session(json!({ "project": here.shop.id }))
            .await;
        let page = page.assert_ok().assert_session_missing("project").assert_inertia();
        page.has_count("runs", 1)
            .equals("choice.missing", true)
            .equals("choice.id", ());
        answers.push(page.prop("choice").cloned());
    }
    assert!(answers.windows(2).all(|pair| pair[0] == pair[1]), "{answers:?}");

    // A remembered project that was removed since is forgotten without a word: nobody asked for it.
    let page = app
        .get("/runs")
        .acting_as(&here.admin)
        .with_session(json!({ "project": removed.id }))
        .await;
    page.assert_ok()
        .assert_inertia()
        .equals("choice.id", ())
        .equals("choice.missing", false);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_page_that_refreshes_itself_changes_nothing_that_is_remembered(app: Application) -> laravel::Result<()> {
    let here = place().await?;
    run(&here.shop, &here.admin, RunStatus::Running, "Shop work").await?;
    let first = app
        .get(format!("/runs?project={}", here.shop.id))
        .acting_as(&here.admin)
        .await;
    let version = first.assert_ok().assert_inertia().page().version.clone();

    // Another tab went on to the site. This one refreshes its own list, and keeps to the shop.
    let refresh = app
        .get(format!("/runs?project={}", here.shop.id))
        .acting_as(&here.admin)
        .with_session(json!({ "project": here.site.id }))
        .header("X-Inertia", "true")
        .header("X-Inertia-Version", version)
        .header("X-Inertia-Partial-Component", "Runs/Index")
        .header("X-Inertia-Partial-Data", "runs")
        .await;
    refresh
        .assert_ok()
        .assert_session_has("project", here.site.id)
        .assert_inertia()
        .has_count("runs", 1);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_switcher_lists_who_waits_in_each_project(app: Application) -> laravel::Result<()> {
    let here = place().await?;
    run(&here.shop, &here.admin, RunStatus::AwaitingApproval, "One").await?;
    run(&here.shop, &here.admin, RunStatus::AwaitingPlan, "Two").await?;
    run(&here.site, &here.admin, RunStatus::Running, "Three").await?;
    let colleague = member(&here.organization, Role::Engineer).await?;
    let reader = member(&here.organization, Role::Viewer).await?;
    let stranger = User::factory().create().await?;

    let page = app
        .get(format!("/routes?project={}", here.site.id))
        .acting_as(&here.admin)
        .await;
    let page = page.assert_ok().assert_inertia();
    page.has_count("choice.projects", 2)
        .equals("choice.projects.0.name", "shop")
        // Their plan. The rules don't let them approve a change they asked for.
        .equals("choice.projects.0.waiting", 1)
        .equals("choice.projects.0.running", 0)
        .equals("choice.projects.1.waiting", 0)
        .equals("choice.projects.1.running", 1)
        // A page that isn't about one project keeps the choice.
        .equals("choice.id", here.site.id);

    // The same work, as it stands for a colleague who may approve it and for one who only reads.
    for (person, waits) in [(&colleague, 1), (&reader, 0)] {
        let page = app.get("/routes").acting_as(person).await;
        page.assert_ok()
            .assert_inertia()
            .equals("choice.projects.0.waiting", waits)
            .equals("choice.projects.1.running", 1);
    }

    let page = app.get("/dashboard").acting_as(&stranger).await;
    page.assert_ok().assert_inertia().has_count("choice.projects", 0);
    app.get("/login")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("choice", ());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_dashboard_of_one_project_is_its_home(app: Application) -> laravel::Result<()> {
    let here = place().await?;
    create!(ProjectUse {
        project_id: here.site.id,
        used_project_id: here.shop.id,
        how: "The site calls the shop.".to_string(),
    })
    .await?;
    run(&here.shop, &here.admin, RunStatus::Running, "Shop work").await?;
    run(&here.site, &here.admin, RunStatus::Running, "Site work").await?;
    run(&here.site, &here.admin, RunStatus::Delivered, "Site done").await?;
    proposal(&here.shop, "Shop error").await?;
    proposal(&here.site, "Site error").await?;
    let author = member(&here.organization, Role::ChiefEngineer).await?;
    pending_rules(
        &here.organization,
        RuleLevel::Repo,
        "site",
        None,
        Some(&here.site),
        &author,
    )
    .await?;
    pending_rules(&here.organization, RuleLevel::Org, "everyone", None, None, &author).await?;

    let page = props(&app, &here.admin, &format!("/dashboard?project={}", here.shop.id)).await;
    assert_eq!(each(&page, "running", "title"), ["Shop work"]);
    assert_eq!(page["delivered"], json!([]));
    assert_eq!(page["counts"]["in_progress"], 1);
    // The organization's rules hold for the shop too, so they stay. The site's do not.
    assert_eq!(
        each(&page, "waiting.for_you", "title"),
        ["everyone, version 1", "Shop error"]
    );
    // What waits for this person in the site is still named, with how much of it there is.
    assert_eq!(each(&page, "choice.projects", "waiting"), ["1", "2"]);
    assert_eq!(page["home"]["id"], here.shop.id);
    assert_eq!(page["home"]["uses"], json!([]));
    assert_eq!(each(&page, "home.used_by", "id"), [here.site.id.to_string()]);
    assert_eq!(page["home"]["used_by"][0]["how"], "The site calls the shop.");
    assert_eq!(page["home"]["rules"].as_array().map(Vec::len), Some(1));
    assert_eq!(page["overview"], json!([]));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_busy_project_never_hides_what_waits_in_a_quiet_one(app: Application) -> laravel::Result<()> {
    let here = place().await?;
    proposal(&here.site, "The quiet one").await?;
    for number in 0..60 {
        proposal(&here.shop, &format!("Error {number}")).await?;
    }

    let page = props(&app, &here.admin, "/dashboard").await;
    assert_eq!(each(&page, "choice.projects", "name"), ["shop", "site"]);
    assert_eq!(each(&page, "choice.projects", "waiting"), ["49", "1"]);
    assert_eq!(each(&page, "choice.projects", "more"), ["true", "false"]);
    let titles = each(&page, "waiting.for_you", "title");
    assert_eq!(titles.len(), 50);
    assert_eq!(titles.first().map(String::as_str), Some("Error 59"));
    assert_eq!(titles.last().map(String::as_str), Some("The quiet one"));
    assert_eq!(page["waiting"]["more"], json!([here.shop.id]));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_dashboard_of_all_starts_with_the_project_that_needs_you(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = place().await?;
    let quiet = named(&here.organization, "attic", &mut scratch).await?;
    run(&here.shop, &here.admin, RunStatus::Running, "Shop work").await?;
    run(&here.site, &here.admin, RunStatus::Delivered, "Site done").await?;
    proposal(&here.site, "Site error").await?;

    let page = props(&app, &here.admin, "/dashboard").await;
    assert_eq!(
        each(&page, "overview", "id"),
        [here.site.id, here.shop.id, quiet.id].map(|id| id.to_string())
    );
    assert_eq!(page["overview"][0]["last"]["title"], "Site done");
    assert_eq!(page["overview"][1]["running"], 1);
    assert_eq!(page["overview"][2]["last"], json!(null));
    assert_eq!(page["home"], json!(null));
    assert_eq!(each(&page, "choice.projects", "waiting"), ["0", "1", "0"]);

    // Someone with one project has nothing to choose between.
    let alone = Organization::factory().create().await?;
    named(&alone, "only", &mut scratch).await?;
    let owner = member(&alone, Role::ChiefEngineer).await?;
    let page = props(&app, &owner, "/dashboard").await;
    assert_eq!(page["overview"], json!([]));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn rules_show_every_level_that_holds_for_the_project(app: Application) -> laravel::Result<()> {
    let here = place().await?;
    let mut shop = here.shop.clone();
    update!(shop {
        team: Some("sales".to_string()),
    })
    .await?;
    for (level, name, team, project) in [
        (RuleLevel::Team, "sales team", Some("sales"), None),
        (RuleLevel::Team, "web team", Some("web"), None),
        (RuleLevel::Repo, "shop", None, Some(&here.shop)),
        (RuleLevel::Repo, "site", None, Some(&here.site)),
    ] {
        pending_rules(&here.organization, level, name, team, project, &here.admin).await?;
    }
    let page = props(&app, &here.admin, "/rule-sets").await;
    assert_eq!(each(&page, "ruleSets", "name").len(), 5);
    assert_eq!(page["hiddenRuleSets"], 0);

    let page = props(&app, &here.admin, &format!("/rule-sets?project={}", shop.id)).await;
    let mut names = each(&page, "ruleSets", "name");
    names.sort();
    assert_eq!(names.len(), 3);
    assert!(
        names.contains(&"sales team".to_string()) && names.contains(&"shop".to_string()),
        "{names:?}"
    );
    assert_eq!(page["hiddenRuleSets"], 2);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn autopilot_structure_and_metrics_follow_too(app: Application) -> laravel::Result<()> {
    let here = place().await?;
    let mut run = run(&here.shop, &here.admin, RunStatus::Delivered, "Shop work").await?;
    update!(run {
        by_itself: Some(app::models::ByItself::MarkedTicket),
    })
    .await?;
    let shop = format!("project={}", here.shop.id);
    let site = format!("project={}", here.site.id);

    let page = props(&app, &here.admin, &format!("/autopilot?{shop}")).await;
    assert_eq!(each(&page, "projects", "name"), ["shop"]);
    assert_eq!(each(&page, "started", "title"), ["Shop work"]);
    let page = props(&app, &here.admin, &format!("/autopilot?{site}")).await;
    assert_eq!(each(&page, "projects", "name"), ["site"]);
    assert_eq!(page["started"], json!([]));

    let page = props(&app, &here.admin, &format!("/metrics?days=30&{shop}")).await;
    assert_eq!(page["organizations"][0]["metrics"]["runs"], 1);
    let page = props(&app, &here.admin, &format!("/metrics?days=30&{site}")).await;
    assert_eq!(page["organizations"][0]["metrics"]["runs"], 0);

    let page = props(&app, &here.admin, &format!("/structure?{site}")).await;
    assert_eq!(page["organizations"].as_array().map(Vec::len), Some(1));
    assert_eq!(page["organizations"][0]["suggestions"], json!([]));
    Ok(())
}
