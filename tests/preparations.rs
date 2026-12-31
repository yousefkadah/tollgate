//! Acceptance (V47): whoever adds a project has their own Claude Code work out how its changes
//! are checked, with one press and without a terminal. It only reads a copy. Tollgate tries what
//! it wrote, hands it back when a check fails, and the person reads and adds the result.
//!
//! Tollgate's own program does it, apart from the page, so most of this runs the real one.

mod common;

use std::fs;
use std::path::PathBuf;

use app::actions::project_suggestions::Place as Repository;
use app::actions::{preparations, tokens};
use app::models::{
    CodeHost, Integration, Organization, Preparation, Project, ProjectSuggestion, Provider, Role, RuleDocument,
    RuleLevel, RuleSet, RuleStatus, RuleVersion, Scope, User,
};
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};

use common::place::{KEY, Place};
use common::terminal::{self, Held, Terminal, beside, until};
use common::{IMAGE, Scratch, demo_repo, git, member, unique_dir};

const PASSES: &str = "grep -q 'a - b' src/lib.rs";
const FAILS: &str = "echo 'no such tool: jest'; exit 3";

struct Here {
    organization: Organization,
    person: User,
}

/// Runs `test` on a Tollgate that one person has to themselves, under `rules`, whose program can
/// be started beside it.
async fn alone_under(
    rules: RuleDocument,
    test: impl AsyncFnOnce(&Place, &Application, &mut Scratch, Here) -> laravel::Result<()>,
) -> laravel::Result<()> {
    let place = Place::new(KEY);
    let app = beside(&place);
    app.scope(async || {
        laravel::db::migrate().await?;
        let mut scratch = Scratch::new();
        let organization = Organization::factory().create().await?;
        let person = member(&organization, Role::ChiefEngineer).await?;
        let set = create!(RuleSet {
            organization_id: organization.id,
            level: RuleLevel::Org,
            name: "Organization rules",
        })
        .await?;
        create!(RuleVersion {
            rule_set_id: set.id,
            number: 1,
            fingerprint: rules.fingerprint(),
            document: rules,
            status: RuleStatus::Active,
            proposed_by_id: person.id,
            approved_by_id: person.id,
            self_approved: true,
            activated_at: laravel::now(),
        })
        .await?;
        test(&place, &app, &mut scratch, Here { organization, person }).await
    })
    .await?;
    drop(app);
    place.gone();
    Ok(())
}

/// The rules someone starts with who said that Claude Code may work on their computer.
fn rules() -> RuleDocument {
    RuleDocument {
        writable: Some(vec!["**".into()]),
        own_computer: Some(true),
        ..RuleDocument::default()
    }
}

/// `acme/demo` on a GitHub that this organization connected, with a workflow in it.
async fn on_github(here: &Here, scratch: &mut Scratch) -> laravel::Result<Repository> {
    let source = demo_repo(scratch);
    fs::create_dir_all(source.join(".github/workflows"))?;
    fs::write(source.join(".github/workflows/ci.yml"), "run: cargo test\n")?;
    git(&source, &["add", "--all"]);
    git(&source, &["commit", "--quiet", "-m", "Check every change"]);
    git(&source, &["branch", "develop"]);
    let host = scratch.keep(unique_dir("host"));
    common::github::host_repository(&source, &host);
    let account = create!(Integration {
        organization_id: here.organization.id,
        provider: Provider::Github,
        settings: json!({ "url": format!("file://{}", host.display()), "api_url": common::github::API }),
        token: common::github::TOKEN,
    })
    .await?;
    Ok(Repository::Hosted {
        host: CodeHost::Github,
        repo: "acme/demo".into(),
        account: account.id,
    })
}

/// What GitHub says of that repository.
fn github() -> HttpFake {
    client::fake()
        .with("api.github.test/*", |request: &Request| {
            let path = request.url().trim_start_matches(common::github::API);
            let ok = |value: Value| client::response().json(value);
            match path.split('?').next().unwrap_or_default() {
                "/repos/acme/demo" => ok(json!({ "full_name": "acme/demo", "default_branch": "main" })),
                "/repos/acme/demo/git/trees/HEAD" => ok(json!({
                    "truncated": false,
                    "tree": [
                        { "path": "pubspec.yaml", "type": "blob" },
                        { "path": "package.json", "type": "blob" },
                        { "path": "test/adds_test.dart", "type": "blob" },
                    ],
                })),
                _ => client::response().status(404),
            }
        })
        .prevent_stray_requests()
}

/// What Claude Code writes down, as the skill's file has it.
fn written(command: &str, more: Value) -> String {
    let mut project = json!({
        "name": "named by Claude",
        "about": "Adds numbers.",
        "branch": "main",
        "image": IMAGE,
        "checks": [{ "name": "tests", "command": command }],
        "protected": [".github/**"],
        "watch_out": ["Merging into main deploys."],
    });
    for (key, value) in more.as_object().unwrap() {
        project[key] = value.clone();
    }
    json!({ "projects": [project] }).to_string()
}

/// Puts a stand-in for Claude Code at `place` that answers with each of `answers` in turn, after
/// `first`. It notes what it was started with and told.
fn claude(place: &Place, first: &str, answers: &[String]) -> PathBuf {
    let seen = place.work.join("seen");
    fs::create_dir_all(&seen).unwrap();
    for (index, answer) in answers.iter().enumerate() {
        let line = json!({ "type": "result", "subtype": "success", "is_error": false, "result": answer });
        fs::write(seen.join(format!("answer.{}", index + 1)), format!("{line}\n")).unwrap();
    }
    let reads = json!({ "type": "assistant", "message": { "content": [
        { "type": "tool_use", "name": "Read", "input": { "file_path": "WHERE/.github/workflows/ci.yml" } },
    ] } });
    terminal::claude(
        place,
        &format!(
            "seen='{}'\ntime=$(ls \"$seen\" | grep -c '^task\\.')\ntime=$((time+1))\ncat > \"$seen/task.$time\"\n\
             printf '%s\\n' \"$@\" > \"$seen/arguments.$time\"\nenv > \"$seen/environment.$time\"\n\
             pwd > \"$seen/folder.$time\"\nls -A > \"$seen/files.$time\"\n\
             printf '%s\\n' '{reads}' | sed \"s#WHERE#$PWD#\"\n{first}\ncat \"$seen/answer.$time\"",
            seen.display()
        ),
    );
    seen
}

fn noted(seen: &std::path::Path, name: &str, time: usize) -> String {
    fs::read_to_string(seen.join(format!("{name}.{time}"))).unwrap_or_default()
}

/// Asks for it like the button does, and starts what the button starts.
async fn press(
    place: &Place,
    here: &Here,
    repository: &Repository,
    again: Option<&ProjectSuggestion>,
) -> laravel::Result<(Preparation, Terminal)> {
    let asked = preparations::ask(&here.organization, &here.person, repository, again).await?;
    let program = Terminal::types(place, &["tollgate:prepare-project", &asked.id.to_string()]);
    Ok((asked, program))
}

/// Why the button does nothing, in the words the page shows.
async fn refused(here: &Here, repository: &Repository) -> String {
    match preparations::ask(&here.organization, &here.person, repository, None).await {
        Ok(_) => panic!("it was started"),
        Err(error) => {
            assert_eq!(error.status().as_u16(), 409, "{error}");
            error.to_string()
        }
    }
}

async fn suggested() -> laravel::Result<ProjectSuggestion> {
    let mut all = ProjectSuggestion::query().get().await?;
    assert_eq!(all.len(), 1, "{:?}", Preparation::query().get().await?);
    Ok(all.remove(0))
}

/// What the Projects page shows of the first organization.
async fn page(app: &Application, here: &Here, prop: &str) -> Value {
    let page = app.get("/projects").acting_as(&here.person).await;
    page.assert_ok();
    page.assert_inertia()
        .prop(&format!("organizations.0.{prop}"))
        .cloned()
        .unwrap_or_default()
}

#[laravel::test]
async fn claude_works_out_how_a_repository_on_github_is_checked() -> laravel::Result<()> {
    alone_under(rules(), async |place, app, scratch, here| {
        let _github = github();
        let repository = on_github(&here, scratch).await?;
        let held = Held::new(scratch);
        // It talks before and after, and finds out that changes go to another branch.
        let answer = format!(
            "Here it is:\n```json\n{}\n```\nTell me if I may help.",
            written(PASSES, json!({ "branch": "develop" }))
        );
        let seen = claude(place, &held.script("true"), &[answer]);
        let (asked, mut program) = press(place, &here, &repository, None).await?;

        // The page says what it does meanwhile, and nobody can start it twice.
        until("Claude Code never began", async || held.began()).await;
        until("the page never said what it reads", async || {
            page(app, &here, "preparations.0.agents.0.steps.0.what").await == ".github/workflows/ci.yml"
        })
        .await;
        let shown = page(app, &here, "preparations.0").await;
        assert_eq!((&shown["id"], &shown["name"]), (&json!(asked.id), &json!("demo")));
        assert_eq!((&shown["attempt"], &shown["at_work"]), (&json!(1), &json!(true)));
        assert!(refused(&here, &repository).await.contains("already"));
        held.let_go();
        program.ends();

        // It could only read a copy, and was told what matters.
        assert!(noted(&seen, "arguments", 1).contains("--tools=Read,Grep,Glob\n"));
        assert!(!noted(&seen, "environment", 1).contains("TOLLGATE_"));
        assert!(!noted(&seen, "files", 1).lines().any(|name| name == ".git"));
        let task = noted(&seen, "task", 1);
        for told in [
            "`main`",
            "develop",
            "`demo`",
            "What does its CI run?",
            "\"checks\"",
            "Never open secrets",
        ] {
            assert!(task.contains(told), "{told} in {task}");
        }
        assert!(
            !task.contains("$ARGUMENTS") && !task.contains("tollgate:suggest-projects"),
            "{task}"
        );
        assert!(
            !PathBuf::from(noted(&seen, "folder", 1).trim()).exists(),
            "the copy is gone"
        );

        // What came of it waits to be read, tried, and is no project yet.
        let suggestion = suggested().await?;
        assert!(suggestion.proven(), "{:?} {}", suggestion.trial, program.said());
        assert_eq!(
            (suggestion.name.as_str(), suggestion.branch.as_str()),
            ("demo", "develop")
        );
        assert_eq!(suggestion.folder, None);
        assert_eq!(Project::query().count().await?, 0);
        assert_eq!(page(app, &here, "preparations").await, json!([]));
        let places = page(app, &here, "suggestions.0.places").await;
        assert_eq!(places.as_array().unwrap().len(), 1, "it is in no folder here: {places}");
        assert_eq!(places[0]["repo"], "acme/demo");

        app.post(format!("/project-suggestions/{}/project", suggestion.id))
            .from("/projects")
            .acting_as(&here.person)
            .form([("seen", suggestion.fingerprint()?), ("host", "local".into())])
            .await
            .assert_invalid(&["seen"]);
        app.post(format!("/project-suggestions/{}/project", suggestion.id))
            .from("/projects")
            .acting_as(&here.person)
            .form([("seen", suggestion.fingerprint()?), ("host", "github".into())])
            .await
            .assert_redirect_to("/projects");
        let project = Project::first_where(Project::name.eq("demo")).await?.unwrap();
        assert_eq!(
            (project.code_host, project.repo.as_str()),
            (CodeHost::Github, "acme/demo")
        );
        assert!(refused(&here, &repository).await.contains("It is a project already"));
        Ok(())
    })
    .await
}

#[laravel::test]
async fn what_failed_goes_back_to_claude() -> laravel::Result<()> {
    alone_under(rules(), async |place, app, scratch, here| {
        let repository = Repository::Folder(demo_repo(scratch).display().to_string());
        let answers = [
            "I'd rather not.".to_string(),
            written(FAILS, json!({})),
            written(PASSES, json!({})),
        ];
        let seen = claude(place, "", &answers);
        let (_, mut program) = press(place, &here, &repository, None).await?;
        program.ends();
        let suggestion = suggested().await?;
        assert!(suggestion.proven(), "{:?} {}", suggestion.trial, program.said());
        assert!(suggestion.folder.is_some());
        let again = noted(&seen, "task", 2);
        assert!(again.contains("Tollgate couldn't read"), "{again}");
        let again = noted(&seen, "task", 3);
        assert!(again.contains("| ") && again.contains("no such tool: jest"), "{again}");
        assert!(again.contains(FAILS.split(';').next().unwrap()), "{again}");
        assert_eq!(page(app, &here, "preparations").await, json!([]));
        Ok(())
    })
    .await
}

#[laravel::test]
async fn it_gives_up_after_three_tries_and_can_be_sent_again() -> laravel::Result<()> {
    alone_under(rules(), async |place, app, scratch, here| {
        let repository = Repository::Folder(demo_repo(scratch).display().to_string());
        // Nothing it says can be used, so there is nothing to show but why.
        let seen = claude(place, "", &["no".into(), "{}".into(), "{\"projects\": []}".into()]);
        let (first, mut program) = press(place, &here, &repository, None).await?;
        program.ends();
        assert_eq!(ProjectSuggestion::query().count().await?, 0);
        let stopped = page(app, &here, "preparations.0").await;
        assert_eq!(stopped["at_work"], false);
        assert!(
            stopped["problem"].as_str().unwrap().contains("three times"),
            "{stopped}"
        );
        assert!(noted(&seen, "task", 4).is_empty());

        // Three that Tollgate tried, and no check passed: the page has what came of the last.
        fs::remove_dir_all(&seen)?;
        let failing = || written(FAILS, json!({}));
        claude(place, "", &[failing(), failing(), failing()]);
        let (_, mut program) = press(place, &here, &repository, None).await?;
        program.ends();
        let suggestion = suggested().await?;
        assert!(suggestion.trial.is_some() && !suggestion.proven());
        assert_eq!(suggestion.name, first.name);
        assert_eq!(page(app, &here, "preparations").await, json!([]));
        assert!(refused(&here, &repository).await.contains("prepared already"));

        // One press sends it back, with what Tollgate has.
        fs::remove_dir_all(&seen)?;
        claude(place, "", &[written(PASSES, json!({}))]);
        let (_, mut program) = press(place, &here, &repository, Some(&suggestion)).await?;
        program.ends();
        assert!(suggested().await?.proven(), "{}", program.said());
        assert!(noted(&seen, "task", 1).contains("no such tool: jest"));
        Ok(())
    })
    .await
}

/// The checks of two at once would slow each other down until their time is up.
#[laravel::test]
async fn a_second_one_waits_for_the_first() -> laravel::Result<()> {
    alone_under(rules(), async |place, app, scratch, here| {
        let folder = |scratch: &mut Scratch| Repository::Folder(demo_repo(scratch).display().to_string());
        let (one, other) = (folder(scratch), folder(scratch));
        let held = Held::new(scratch);
        let answers = [written(PASSES, json!({})), written(PASSES, json!({}))];
        let seen = claude(place, &held.script("true"), &answers);
        let (first, mut program) = press(place, &here, &one, None).await?;
        until("Claude Code never began", async || held.began()).await;
        let (_, mut waiting) = press(place, &here, &other, None).await?;
        until("the page never said what it waits for", async || {
            page(app, &here, "preparations.1.waits_for").await == first.name.as_str()
        })
        .await;
        assert!(noted(&seen, "task", 2).is_empty());
        held.let_go();
        program.ends();
        waiting.ends();
        let prepared = ProjectSuggestion::query().get().await?;
        assert!(prepared.len() == 2 && prepared.iter().all(ProjectSuggestion::proven));
        Ok(())
    })
    .await
}

#[laravel::test]
async fn its_person_stops_it() -> laravel::Result<()> {
    alone_under(rules(), async |place, app, scratch, here| {
        let repository = Repository::Folder(demo_repo(scratch).display().to_string());
        let held = Held::new(scratch);
        let seen = claude(place, &held.script("true"), &[written(PASSES, json!({}))]);
        let (asked, mut program) = press(place, &here, &repository, None).await?;
        until("Claude Code never began", async || held.began()).await;
        let stranger = User::factory().create().await?;
        app.delete(format!("/project-preparations/{}", asked.id))
            .acting_as(&stranger)
            .await
            .assert_not_found();
        stranger.delete().await?;
        app.delete(format!("/project-preparations/{}", asked.id))
            .from("/projects")
            .acting_as(&here.person)
            .await
            .assert_redirect_to("/projects");
        program.ends();
        assert_eq!(ProjectSuggestion::query().count().await?, 0);
        assert_eq!(Preparation::query().count().await?, 0);
        assert!(
            !PathBuf::from(noted(&seen, "folder", 1).trim()).exists(),
            "the copy is gone"
        );
        Ok(())
    })
    .await
}

#[laravel::test]
async fn one_that_is_gone_says_so_and_can_be_taken_off_the_page() -> laravel::Result<()> {
    alone_under(rules(), async |place, app, scratch, here| {
        let folder = demo_repo(scratch).display().to_string();
        claude(place, "", &[]);
        let mut asked = preparations::ask(
            &here.organization,
            &here.person,
            &Repository::Folder(folder.clone()),
            None,
        )
        .await?;
        assert_eq!(page(app, &here, "preparations.0.at_work").await, true);
        app.travel(1.minutes());
        let gone = page(app, &here, "preparations.0").await;
        assert_eq!(gone["at_work"], false);
        assert!(
            gone["problem"].as_str().unwrap().contains("ended without a word"),
            "{gone}"
        );

        // Whoever presses again starts over.
        let again = preparations::ask(&here.organization, &here.person, &Repository::Folder(folder), None).await?;
        assert_ne!(again.id, asked.id);
        assert_eq!(Preparation::query().count().await?, 1);
        asked = again;
        update!(asked {
            ended_at: Some(laravel::now()),
            problem: Some("It stopped.")
        })
        .await?;
        app.delete(format!("/project-preparations/{}", asked.id))
            .acting_as(&here.person)
            .await
            .assert_redirect();
        assert_eq!(Preparation::query().count().await?, 0);
        Ok(())
    })
    .await
}

#[laravel::test]
async fn it_starts_only_for_someone_alone_whose_rules_allow_it() -> laravel::Result<()> {
    alone_under(
        RuleDocument {
            own_computer: None,
            ..rules()
        },
        async |place, app, scratch, here| {
            let _github = github();
            let repository = on_github(&here, scratch).await?;
            claude(place, "", &[]);
            assert!(refused(&here, &repository).await.contains("rules"));
            let create = format!(
                "/organizations/{}/projects/create?host=github&repository=acme/demo",
                here.organization.id
            );
            app.get(&create)
                .acting_as(&here.person)
                .await
                .assert_ok()
                .assert_inertia()
                .equals("claude.may", false)
                .equals("claude.allowed", false);
            Ok(())
        },
    )
    .await?;
    alone_under(rules(), async |place, app, scratch, here| {
        let _github = github();
        let repository = on_github(&here, scratch).await?;
        claude(place, "", &[]);
        let create = format!(
            "/organizations/{}/projects/create?host=github&repository=acme/demo",
            here.organization.id
        );
        // An app that Tollgate can't guess the checks of says so, and doesn't guess wrong.
        app.get(&create)
            .acting_as(&here.person)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("claude.may", true)
            .equals("found.stack", "flutter")
            .equals("found.check", Value::Null)
            .equals("prepared", Value::Null);
        // The page about models says that this Claude Code needs nothing there.
        app.get("/routes")
            .acting_as(&here.person)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("claude", json!({ "here": true, "allowed": true }));
        // It starts a program with the person's own plan, which no API token may do.
        let start = format!("/organizations/{}/project-preparations", here.organization.id);
        let (_, token) = tokens::issue(&here.person, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns], 30).await?;
        app.post(&start).token(&token).await.assert_forbidden();

        User::factory().create().await?;
        app.get("/routes")
            .acting_as(&here.person)
            .await
            .assert_ok()
            .assert_inertia()
            .equals("claude", Value::Null);
        assert!(refused(&here, &repository).await.contains("account"));
        app.post(&start)
            .from(&create)
            .acting_as(&here.person)
            .form([("host", "github"), ("repo", "acme/demo")])
            .await
            .assert_invalid(&["claude"]);
        assert_eq!(Preparation::query().count().await?, 0);
        Ok(())
    })
    .await
}

/// Someone who types the name of a repository that is prepared already is shown the way to it.
#[laravel::test]
async fn the_form_leads_to_what_is_prepared_already() -> laravel::Result<()> {
    alone_under(rules(), async |place, app, scratch, here| {
        let _github = github();
        let repository = on_github(&here, scratch).await?;
        claude(place, "", &[written(PASSES, json!({}))]);
        let (_, mut program) = press(place, &here, &repository, None).await?;
        program.ends();
        app.get(format!(
            "/organizations/{}/projects/create?host=github&repository=acme/demo",
            here.organization.id
        ))
        .acting_as(&here.person)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("prepared.name", "demo")
        .equals("prepared.ready", true);
        Ok(())
    })
    .await
}
