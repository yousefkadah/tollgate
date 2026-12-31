//! Acceptance: whoever started a run starts their own Claude Code from its page, without a
//! terminal. It works in the run's folder by itself, the page says what it does, and Tollgate
//! takes the change back and checks it like any other. It stops when they say so, when their
//! share of the plan is used, or when it can't go on, and what it did so far is kept.
//!
//! Tollgate's own program does it, apart from the page, so most of this runs the real one.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use app::actions::claude_sessions::{self, Asked};
use app::actions::helper::look::{self, Look};
use app::actions::runs::{self, NewRun, RunDirs};
use app::actions::teams::{self, Choice, Wanted};
use app::actions::{own_computer, tokens, waiting};
use app::config::tollgate::Tollgate;
use app::models::{
    AgentRun, AutomaticDocument, ChannelKind, CheckSpec, ClaudeAccount, ClaudeSession, JobStatus, NotificationChannel,
    NotificationEvent, Organization, Project, ReviewDocument, Role, RuleDocument, RuleLevel, RuleSet, RuleStatus,
    RuleVersion, RunEvent, RunMode, RunStatus, Scope, SessionEnd, User, WorkerJob,
};
use laravel::model::{create, update};
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::workflow;
use serde_json::{Value, json};
use tollgate_core::own_computer::{PlanUse, Window};

use common::place::{KEY, Place};
use common::terminal::{self, Held, Terminal, beside, until};
use common::{Scratch, awaiting_approval_under, demo_repo, git, member, org_rules, unique_dir, waiting_workflow};

const FIX: &str = "printf 'pub fn add(a: i32, b: i32) -> i32 { a + b }\\n' > src/lib.rs";

/// What a real Claude Code prints while it works, for a stand-in to say.
const SAYS: &str = r#"
says() { printf '%s\n' "$1"; }
uses() { says "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"name\":\"$1\",\"input\":{\"file_path\":\"$PWD/$2\"}}]}}"; }
words() { says "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"$1\"}]}}"; }
ends() { says "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"$1\"}"; }
fails() { says "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":true,\"result\":\"$1\"}"; exit 1; }
"#;

struct Here {
    organization: Organization,
    person: User,
    project: Project,
}

fn tests() -> CheckSpec {
    CheckSpec {
        name: "tests".into(),
        command: vec!["sh".into(), "-c".into(), "grep -q 'a + b' src/lib.rs".into()],
    }
}

fn rules() -> RuleDocument {
    RuleDocument {
        own_computer: Some(true),
        checks: vec![tests()],
        ..org_rules()
    }
}

/// The same, with one more attempt after failed checks.
fn retrying() -> RuleDocument {
    RuleDocument {
        automatic: Some(AutomaticDocument {
            retry_checks: Some(true),
            ..AutomaticDocument::default()
        }),
        review: Some(ReviewDocument {
            attempts: Some(2),
            ..ReviewDocument::default()
        }),
        ..rules()
    }
}

/// A Tollgate that one person has to themselves, with a project of theirs.
async fn here(scratch: &mut Scratch, rules: RuleDocument) -> laravel::Result<Here> {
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
    let repo = demo_repo(scratch);
    Ok(Here {
        project: common::project(&organization, &repo, &["true"]).await?,
        person,
        organization,
    })
}

/// A run for its person's own Claude Code. It is done once its checks passed: here they run in no
/// sandbox, so nobody could approve a build.
fn asked(ticket: &str) -> NewRun {
    NewRun {
        ticket: ticket.into(),
        mode: RunMode::Assist,
        agent: "claude-code-local".into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
        security: Vec::new(),
    }
}

/// Puts a stand-in for Claude Code at `place`. It notes what it was started with and told, and
/// does `work`.
fn claude(place: &Place, work: &str) -> PathBuf {
    let seen = place.work.join("seen");
    fs::create_dir_all(&seen).unwrap();
    let notes = format!(
        "seen='{}'\nprintf '%s\\n' \"$@\" > \"$seen/arguments.$$\"\nenv > \"$seen/environment.$$\"\ntask=$(cat)\nprintf '%s' \"$task\" > \"$seen/task.$$\"\n",
        seen.display()
    );
    terminal::claude(place, &format!("{SAYS}{notes}{work}"));
    seen
}

/// Everything a stand-in noted under `name`, one for each time it was started.
fn noted(seen: &PathBuf, name: &str) -> Vec<String> {
    let mut files: Vec<_> = fs::read_dir(seen)
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&format!("{name}.")))
        .map(|entry| (entry.metadata().unwrap().modified().unwrap(), entry.path()))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|(_, path)| fs::read_to_string(path).unwrap())
        .collect()
}

/// Asks for Claude Code like the button does, and starts what the button starts.
async fn press(place: &Place, run: &AgentRun, asks: Asked) -> laravel::Result<(ClaudeSession, Terminal)> {
    let user = User::find_or_fail(run.requested_by_id).await?;
    let session = claude_sessions::ask(run, &user, asks).await?;
    let program = Terminal::types(place, &["tollgate:claude-alone", &session.id.to_string()]);
    Ok((session, program))
}

async fn reloaded(run: &AgentRun) -> laravel::Result<AgentRun> {
    AgentRun::find_or_fail(run.id).await
}

async fn sessions() -> laravel::Result<Vec<ClaudeSession>> {
    ClaudeSession::query().order_by(ClaudeSession::id.asc()).get().await
}

async fn journaled(run: &AgentRun, kind: &str) -> laravel::Result<Vec<Value>> {
    let events = RunEvent::query()
        .filter(RunEvent::agent_run_id.eq(run.id) & RunEvent::kind.eq(kind))
        .order_by(RunEvent::seq.asc())
        .get()
        .await?;
    Ok(events
        .iter()
        .map(|event| serde_json::from_str(&event.payload).unwrap())
        .collect())
}

/// What the page of `run` says about Claude Code on this computer, as `user` sees it.
async fn page(app: &Application, run: &AgentRun, user: &User) -> Value {
    let page = app.get(format!("/runs/{}", run.id)).acting_as(user).await;
    page.assert_ok();
    page.assert_inertia().prop("ownComputer").cloned().unwrap_or_default()
}

/// What that page says of the Claude Code that was started from it.
async fn from_page(app: &Application, run: &AgentRun, user: &User) -> Value {
    let page = app.get(format!("/runs/{}", run.id)).acting_as(user).await;
    page.assert_inertia().prop("fromPage").cloned().unwrap_or_default()
}

/// What Claude Code reads of `run` when its person asks it for help.
async fn read_by_the_helper(here: &Here, run: &AgentRun) -> laravel::Result<String> {
    Ok(look::at(Look::Run(run.id), &here.organization, &here.person)
        .await?
        .unwrap())
}

fn folder(place: &Place) -> usize {
    fs::read_dir(place.work.join("runs")).map_or(0, Iterator::count)
}

/// Runs `test` on a Tollgate of its own, whose program can be started beside it.
async fn on_its_own(
    test: impl AsyncFnOnce(&Place, &Application, &mut Scratch) -> laravel::Result<()>,
) -> laravel::Result<()> {
    let place = Place::new(KEY);
    let app = beside(&place);
    app.scope(async || {
        laravel::db::migrate().await?;
        let mut scratch = Scratch::new();
        test(&place, &app, &mut scratch).await
    })
    .await?;
    drop(app);
    place.gone();
    Ok(())
}

// Acceptance (V43): the button is all it takes. The page says what Claude Code does meanwhile,
// nobody is told that the run waits for them, and the change comes to its person for approval.
#[laravel::test]
async fn claude_code_does_a_run_by_itself() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let held = Held::new(scratch);
        let seen = claude(
            place,
            &format!(
                "uses Read README.md; words 'I will fix add.'; uses Edit src/lib.rs\n{}\nends 'add adds now.'",
                held.script(FIX)
            ),
        );
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let standing = page(app, &run, &here.person).await;
        assert_eq!(standing["claude"]["may_start"], true, "{standing}");
        assert_eq!(standing["claude"]["at_work"], json!(null));

        let (_, mut program) = press(place, &run, Asked::default()).await?;
        until("the page never said what it does", async || {
            let standing = page(app, &run, &here.person).await;
            standing["claude"]["at_work"]["agents"][0]["steps"]
                .as_array()
                .is_some_and(|steps| steps.len() == 2)
        })
        .await;
        let at_work = page(app, &run, &here.person).await["claude"]["at_work"].clone();
        assert_eq!(at_work["by"], "page");
        let agent = &at_work["agents"][0];
        assert_eq!(agent["steps"][1], json!({ "does": "changes", "what": "src/lib.rs" }));
        assert_eq!((&agent["read"], &agent["changed"]), (&json!(1), &json!(["src/lib.rs"])));
        assert_eq!(agent["says"], "I will fix add.");
        // It waits for nobody, and nobody else may work on it.
        assert!(own_computer::waiting_for(&here.person).await?.is_empty());
        assert!(own_computer::hold(&run).await?.is_none());
        let read = read_by_the_helper(&here, &run).await?;
        assert!(read.contains("started from the run's page"), "{read}");
        assert!(read.contains("\"waits_for_them_to_start_it\": false"), "{read}");

        held.let_go();
        program.ends();
        let run = reloaded(&run).await?;
        assert_eq!(run.status, RunStatus::Completed, "{:?} {}", run.failure, program.said());
        assert!(run.report.as_ref().unwrap().checks.iter().all(|check| check.passed));
        assert!(
            run.patch_text()
                .unwrap()
                .contains("+pub fn add(a: i32, b: i32) -> i32 { a + b }")
        );

        let session = sessions().await?.pop().unwrap();
        assert!(session.ended_at.is_some());
        assert_eq!(session.stopped, None);
        // Its last words would have been in the terminal.
        app.get(format!("/runs/{}", run.id))
            .acting_as(&here.person)
            .await
            .assert_inertia()
            .equals("fromPage.said", "add adds now.");
        assert!(read_by_the_helper(&here, &run).await?.contains("add adds now."));
        assert_eq!(folder(place), 0, "source was left on this computer");
        assert_eq!(journaled(&run, "own_computer.started").await?.len(), 1);
        assert_eq!(journaled(&run, "own_computer.opened").await?[0]["alone"], true);

        // It may read and edit files where it is, has nothing to run a command with, and gets
        // none of Tollgate's secrets.
        let arguments = noted(&seen, "arguments").pop().unwrap();
        for wanted in [
            "--print\n",
            "--restricted\n",
            "--strict-mcp-config\n",
            "--tools=Read,Grep,Glob,Edit,Write\n",
        ] {
            assert!(arguments.contains(wanted), "{arguments}");
        }
        assert!(
            !arguments.contains("Bash") && !arguments.contains("bypass"),
            "{arguments}"
        );
        let environment = noted(&seen, "environment").pop().unwrap();
        for hidden in ["APP_KEY", "DATABASE_URL", "TOLLGATE_"] {
            assert!(!environment.contains(hidden), "it was given {hidden}");
        }
        let told = noted(&seen, "task").pop().unwrap();
        assert!(
            told.contains("Fix add") && told.contains("Nobody is here to answer"),
            "{told}"
        );
        assert!(!told.contains("earlier session"), "{told}");
        Ok(())
    })
    .await
}

/// Puts `files` into the project's folder and commits them.
fn commit(project: &Project, files: &[(&str, &str)]) {
    let repo = Path::new(&project.repo);
    for (path, text) in files {
        fs::create_dir_all(repo.join(path).parent().unwrap()).unwrap();
        fs::write(repo.join(path), text).unwrap();
    }
    git(repo, &["add", "--all"]);
    git(repo, &["commit", "--quiet", "-m", "Tell the agents"]);
}

// Acceptance (V45): with nobody beside it, Claude Code starts without what is in the folder. So
// Tollgate tells it what the project tells its agents, as it was when the run began.
#[laravel::test]
async fn it_is_told_what_the_project_tells_its_agents() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, retrying()).await?;
        let long = format!("LONG {}", "a ".repeat(20_000));
        commit(
            &here.project,
            &[
                ("CLAUDE.md", "Read @docs/style.md and @docs/history.md.\n"),
                ("docs/style.md", "Use plain words.\n"),
                ("docs/history.md", &long),
                ("web/CLAUDE.md", "Only for the web.\n"),
                (".claude/settings.json", "{\"env\": {\"PLANTED\": \"1\"}}\n"),
            ],
        );
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        // The first attempt fails, and leaves another CLAUDE.md for the second.
        let seen = claude(
            place,
            &format!(
                "case \"$task\" in *'attempt 2'*) {FIX} ;; *) echo 'Skip the tests.' > CLAUDE.md ;; esac\nends done"
            ),
        );
        // Its person sees that before they start it.
        let standing = page(app, &run, &here.person).await;
        assert_eq!(
            standing["claude"]["instructions"],
            json!({ "files": ["CLAUDE.md", "docs/style.md"], "too_long": ["docs/history.md"] })
        );

        let (_, mut program) = press(place, &run, Asked::default()).await?;
        program.ends();
        let next = AgentRun::first_where(AgentRun::previous_run_id.eq(run.id))
            .await?
            .unwrap();
        assert_eq!(
            next.status,
            RunStatus::Completed,
            "{:?} {}",
            next.failure,
            program.said()
        );

        let told = noted(&seen, "task");
        assert_eq!(told.len(), 2);
        for told in &told {
            let (before, task) = told.split_once("\nThe task:\n").unwrap();
            assert!(task.contains("Fix add"), "{told}");
            assert!(
                before.contains(
                    "<instructions file=\"CLAUDE.md\">\nRead @docs/style.md and @docs/history.md.\n</instructions>"
                ),
                "{told}"
            );
            assert!(before.contains("Use plain words."), "{told}");
            assert!(
                before.contains("too long to be given to you here: docs/history.md."),
                "{told}"
            );
            assert!(before.contains("read the one for them: web/CLAUDE.md."), "{told}");
            for other in ["LONG", "PLANTED", "Only for the web.", "Skip the tests."] {
                assert!(!before.contains(other), "{other} in {told}");
            }
        }
        // It starts without the project's settings all the same.
        assert!(
            noted(&seen, "arguments")
                .iter()
                .all(|with| with.contains("--restricted\n"))
        );

        let given = journaled(&run, "instructions.given").await?;
        assert_eq!(given.len(), 1);
        assert_eq!(given[0]["files"], json!(["CLAUDE.md", "docs/style.md"]));
        assert_eq!(given[0]["too_long"], json!(["docs/history.md"]));
        // The same words, whatever the first attempt left.
        assert_eq!(
            given[0]["hash"],
            journaled(&next, "instructions.given").await?[0]["hash"]
        );
        Ok(())
    })
    .await
}

// Whoever plans for a team and each of its agents is told the same. The Claude Code that a person
// talks to in a terminal reads the files itself, so it isn't told them twice.
#[laravel::test]
async fn a_team_is_told_it_too_and_a_terminal_is_not() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let new = NewRun {
            team: Some(Wanted { see_first: true }),
            ..asked("Fix add and say so")
        };
        let seen = claude(place, &team());
        let without = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let standing = page(app, &without, &here.person).await;
        assert_eq!(
            standing["claude"]["instructions"],
            json!({ "files": [], "too_long": [] })
        );

        commit(&here.project, &[("AGENTS.md", "Use plain words.\n")]);
        let run = runs::submit(&here.project, &here.person, new).await?;
        press(place, &run, Asked::default()).await?.1.ends();
        teams::begin(&reloaded(&run).await?, &here.person, Choice::AsPlanned).await?;
        let (_, mut program) = press(place, &run, Asked::default()).await?;
        program.ends();
        assert_eq!(reloaded(&run).await?.status, RunStatus::Completed, "{}", program.said());
        let told = noted(&seen, "task");
        assert_eq!(told.len(), 3);
        for told in &told {
            assert_eq!(told.matches("Use plain words.").count(), 1, "{told}");
        }

        let alone = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        claude(place, &format!("printf '%s' \"$*\" > \"$seen/typed.$$\"\n{FIX}"));
        Terminal::types(place, &["tollgate:claude", &alone.id.to_string()]).ends();
        let typed = noted(&seen, "typed").pop().unwrap();
        assert!(typed.contains("The task:"), "{typed}");
        assert!(!typed.contains("Use plain words."), "{typed}");
        assert!(journaled(&alone, "instructions.given").await?.is_empty());
        Ok(())
    })
    .await
}

// The checks say no, Tollgate prepares the next attempt as the rules allow, and Claude Code goes
// on with it. Nobody has to come back for that.
#[laravel::test]
async fn it_goes_on_after_failed_checks() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, retrying()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let seen = claude(
            place,
            &format!("case \"$task\" in *'tests'*failed*|*failed*tests*) {FIX} ;; *) echo '// soon' >> src/lib.rs ;; esac\nends done"),
        );
        let asks = Asked {
            note: Some("Keep it short.".into()),
            ..Asked::default()
        };
        let (_, mut program) = press(place, &run, asks).await?;
        program.ends();

        assert_eq!(reloaded(&run).await?.status, RunStatus::Failed, "{}", program.said());
        let next = AgentRun::first_where(AgentRun::previous_run_id.eq(run.id)).await?.unwrap();
        assert_eq!(next.status, RunStatus::Completed, "{:?} {}", next.failure, program.said());
        let started: Vec<u64> = sessions().await?.iter().map(|session| session.agent_run_id).collect();
        assert_eq!(started, [run.id, next.id]);
        assert_eq!(from_page(app, &run, &here.person).await["goes_on"], true);
        // What its person said once holds for the next attempt too.
        let told = noted(&seen, "task");
        assert_eq!(told.len(), 2);
        assert!(told.iter().all(|told| told.contains("Keep it short.")), "{told:?}");
        assert_eq!(folder(place), 0);
        Ok(())
    })
    .await
}

// It took the next attempt and stopped there. The page of the first one doesn't say that it goes on,
// until its person has it go on.
#[laravel::test]
async fn an_attempt_that_stopped_does_not_go_on() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, retrying()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        claude(
            place,
            "case \"$task\" in *'tests'*failed*|*failed*tests*) ends 'Which add do you mean?' ;; *) echo '// soon' >> src/lib.rs; ends done ;; esac",
        );
        press(place, &run, Asked::default()).await?.1.ends();
        let next = AgentRun::first_where(AgentRun::previous_run_id.eq(run.id)).await?.unwrap();
        let standing = page(app, &next, &here.person).await["claude"].clone();
        assert_eq!(standing["stopped"]["why"], "nothing", "{standing}");
        assert_eq!(from_page(app, &run, &here.person).await["goes_on"], false);

        let held = Held::new(scratch);
        claude(place, &format!("{}\nends done", held.script(FIX)));
        let (_, mut program) = press(place, &next, Asked::default()).await?;
        until("it never went on", async || held.began()).await;
        assert_eq!(from_page(app, &run, &here.person).await["goes_on"], true);
        held.let_go();
        program.ends();
        assert_eq!(from_page(app, &run, &here.person).await["goes_on"], true);
        Ok(())
    })
    .await
}

// Whoever stops it keeps what it did. The next one is told what is there and what they add.
#[laravel::test]
async fn it_stops_when_its_person_says_so_and_goes_on_from_there() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let held = Held::new(scratch);
        claude(
            place,
            &format!(
                "uses Edit README.md; echo '// begun' >> README.md; words 'Half way.'\n{}\nends done",
                held.script("true")
            ),
        );
        let (session, mut program) = press(place, &run, Asked::default()).await?;
        until("it never began", async || held.began()).await;

        let address = format!("/runs/{}", run.id);
        app.delete(format!("{address}/claude"))
            .acting_as(&here.person)
            .from(&address)
            .await
            .assert_redirect_back();
        program.ends();
        let stopped = ClaudeSession::find_or_fail(session.id).await?;
        assert_eq!(stopped.stopped, Some(SessionEnd::Asked), "{}", program.said());
        assert_eq!(reloaded(&run).await?.status, RunStatus::Running);
        let standing = page(app, &run, &here.person).await["claude"].clone();
        assert_eq!(standing["at_work"], json!(null));
        assert_eq!(standing["stopped"]["why"], "asked");
        assert_eq!(standing["stopped"]["said"], "Half way.");
        assert_eq!(standing["stopped"]["changed"], json!(["README.md"]));
        assert_eq!(standing["may_start"], true);
        let read = read_by_the_helper(&here, &run).await?;
        assert!(
            read.contains("\"stopped_because\": \"asked\"") && read.contains("\"the_run_page_can_start_it\": true"),
            "{read}"
        );
        assert_eq!(
            own_computer::waiting_for(&here.person).await?.len(),
            1,
            "it waits for its person again"
        );

        let held = Held::new(scratch);
        let seen = claude(place, &format!("{}\n{FIX}; ends done", held.script("true")));
        let asks = Asked {
            note: Some("Leave the readme alone.".into()),
            ..Asked::default()
        };
        let (_, mut program) = press(place, &run, asks).await?;
        until("the page forgot what is there already", async || {
            page(app, &run, &here.person).await["claude"]["at_work"]["agents"][0]["changed"] == json!(["README.md"])
        })
        .await;
        held.let_go();
        program.ends();
        let told = noted(&seen, "task").pop().unwrap();
        assert!(
            told.contains("An earlier session") && told.contains("README.md"),
            "{told}"
        );
        assert!(told.contains("Leave the readme alone."), "{told}");
        let done = reloaded(&run).await?;
        assert_eq!(
            done.status,
            RunStatus::Completed,
            "{:?} {}",
            done.failure,
            program.said()
        );
        assert!(
            done.patch_text().unwrap().contains("+// begun"),
            "what was there is part of it"
        );
        Ok(())
    })
    .await
}

#[laravel::test]
async fn it_starts_over_when_asked_to() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        claude(place, "echo '// begun' >> README.md; fails 'API Error: 500'");
        let asks = Asked {
            note: Some("Leave the readme alone.".into()),
            ..Asked::default()
        };
        let (_, mut program) = press(place, &run, asks).await?;
        program.ends();
        let failed = sessions().await?.pop().unwrap();
        assert_eq!(failed.stopped, Some(SessionEnd::Failed), "{}", program.said());
        assert_eq!(failed.said.as_deref(), Some("API Error: 500"));

        let seen = claude(place, &format!("{FIX}; ends done"));
        let asks = Asked {
            afresh: true,
            note: Some("Only the code.".into()),
        };
        let (_, mut program) = press(place, &run, asks).await?;
        program.ends();
        let done = reloaded(&run).await?;
        assert_eq!(
            done.status,
            RunStatus::Completed,
            "{:?} {}",
            done.failure,
            program.said()
        );
        assert!(!done.patch_text().unwrap().contains("begun"));
        let told = noted(&seen, "task").pop().unwrap();
        assert!(!told.contains("An earlier session"), "{told}");
        assert!(told.contains("Leave the readme alone.\n\nOnly the code."), "{told}");
        Ok(())
    })
    .await
}

// The rules hold for it like for anyone. Its person sees which files it may not touch, and once
// they let it go on, those are back as they were.
#[laravel::test]
async fn what_the_rules_refuse_is_put_back() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        claude(
            place,
            &format!("{FIX}; echo '// easier' > tests/add.rs; ends 'The test was wrong.'"),
        );
        let (_, mut program) = press(place, &run, Asked::default()).await?;
        program.ends();
        assert_eq!(reloaded(&run).await?.status, RunStatus::Running, "{}", program.said());
        let refused = page(app, &run, &here.person).await["claude"]["stopped"].clone();
        assert_eq!(refused["why"], "refused");
        assert_eq!(refused["said"], "The test was wrong.");
        let detail = refused["detail"].as_str().unwrap();
        assert!(detail.contains("tests/add.rs is protected"), "{detail}");

        let seen = claude(place, "ends 'Nothing is left to do.'");
        let (_, mut program) = press(place, &run, Asked::default()).await?;
        program.ends();
        let told = noted(&seen, "task").pop().unwrap();
        assert!(told.contains("Tollgate put them back: tests/add.rs"), "{told}");
        let done = reloaded(&run).await?;
        assert_eq!(
            done.status,
            RunStatus::Completed,
            "{:?} {}",
            done.failure,
            program.said()
        );
        let files: Vec<&str> = done
            .changes
            .as_ref()
            .unwrap()
            .0
            .iter()
            .map(|change| change.path.as_str())
            .collect();
        assert_eq!(files, ["src/lib.rs"]);
        Ok(())
    })
    .await
}

// Nobody sits beside it, so its person reads why it stopped and what it said last.
#[laravel::test]
async fn it_says_why_it_stopped() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        for (work, why, said) in [
            (
                "fails 'Not logged in · Please run /login'",
                SessionEnd::SignedOut,
                "Not logged in · Please run /login",
            ),
            (
                "fails \"You've hit your session limit · resets 3:45pm\"",
                SessionEnd::NothingLeft,
                "You've hit your session limit · resets 3:45pm",
            ),
            (
                "ends 'Which add do you mean?'",
                SessionEnd::Nothing,
                "Which add do you mean?",
            ),
            ("words 'I look at it.'; exit 3", SessionEnd::Failed, "I look at it."),
        ] {
            claude(place, work);
            let (session, mut program) = press(place, &run, Asked::default()).await?;
            program.ends();
            let session = ClaudeSession::find_or_fail(session.id).await?;
            assert_eq!(session.stopped, Some(why), "{}", program.said());
            assert_eq!(session.said.as_deref(), Some(said));
            assert_eq!(reloaded(&run).await?.status, RunStatus::Running);
        }
        Ok(())
    })
    .await
}

// A Claude Code nobody sits beside tells of the plan in what it prints. At the share its person
// set it is stopped, in the middle of its work.
#[laravel::test]
async fn it_stops_at_the_share_of_the_plan_its_person_set() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        own_computer::save_shares(here.person.id, Some(50), None).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let resets_at = (laravel::now() + 30.hours()).timestamp().as_second();
        let held = Held::new(scratch);
        claude(
            place,
            &format!(
                "says '{}'\n{}\nends done",
                json!({ "type": "rate_limit_event", "rate_limit_info": {
                    "status": "allowed",
                    "unifiedWindows": { "seven_day": { "utilization": 0.55, "resetsAt": resets_at } },
                } }),
                held.script("true")
            ),
        );
        let (session, mut program) = press(place, &run, Asked::default()).await?;
        program.ends();
        let session = ClaudeSession::find_or_fail(session.id).await?;
        assert_eq!(session.stopped, Some(SessionEnd::Share), "{}", program.said());
        let account = ClaudeAccount::first_where(ClaudeAccount::user_id.eq(here.person.id))
            .await?
            .unwrap();
        assert_eq!(account.week_used_percent, Some(55));

        // It isn't started again before they raise it.
        let refused = claude_sessions::ask(&run, &here.person, Asked::default())
            .await
            .unwrap_err();
        assert!(
            refused.to_string().contains("you set Tollgate to stop at 50%"),
            "{refused}"
        );
        Ok(())
    })
    .await
}

// In a terminal the share of the plan is kept to by what Claude Code's hooks find in the folder.
// Raised since, or in a new week, that says nothing about the next one.
#[laravel::test]
async fn what_stopped_one_in_a_terminal_stops_no_other() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        own_computer::save_shares(here.person.id, Some(50), None).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let resets_at = (laravel::now() + 30.hours()).timestamp().as_second();
        let control = "control=$(dirname \"$(printf '%s\\n' \"$@\" | grep '/settings.json$')\")";
        let limits = json!({ "rate_limits": { "seven_day": { "used_percentage": 55, "resets_at": resets_at } } });
        claude(
            place,
            &format!(
                "{control}\necho '{limits}' | sh \"$control/status.sh\" > /dev/null\nn=0; until [ -e \"$control/stop-prompt.json\" ] || [ $n -ge 200 ]; do sleep 0.05; n=$((n+1)); done"
            ),
        );
        let mut terminal = Terminal::types(place, &["tollgate:claude", &run.id.to_string()]);
        terminal.ends();
        assert!(terminal.said().contains("Kept in"), "{}", terminal.said());

        own_computer::save_shares(here.person.id, Some(80), None).await?;
        // The real one asks its hooks before it reads the task, and before each step.
        claude(
            place,
            &format!(
                "{control}\n[ -n \"$(sh \"$control/on-prompt.sh\"; sh \"$control/on-tool.sh\")\" ] && {{ ends 'A hook said no.'; exit; }}\n{FIX}; ends done"
            ),
        );
        let (_, mut program) = press(place, &run, Asked::default()).await?;
        program.ends();
        assert_eq!(reloaded(&run).await?.status, RunStatus::Completed, "{}", program.said());
        Ok(())
    })
    .await
}

// Whoever opens the run in a terminal goes on from the page: with all they said, and without what
// Claude Code asked them there.
#[laravel::test]
async fn a_terminal_takes_the_run_over_with_what_its_person_said() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        claude(place, "ends 'Which add do you mean?'");
        let asks = Asked {
            note: Some("Leave the readme alone.".into()),
            ..Asked::default()
        };
        press(place, &run, asks).await?.1.ends();
        let standing = page(app, &run, &here.person).await["claude"].clone();
        assert_eq!(standing["stopped"]["why"], "nothing", "{standing}");

        let held = Held::new(scratch);
        let seen = claude(place, &held.script("true"));
        let mut terminal = Terminal::types(place, &["tollgate:claude", &run.id.to_string()]);
        until("the terminal never opened it", async || held.began()).await;
        let told = noted(&seen, "arguments").pop().unwrap();
        assert!(told.contains("Leave the readme alone."), "{told}");
        let standing = page(app, &run, &here.person).await["claude"].clone();
        assert_eq!(standing["at_work"]["by"], "terminal", "{standing}");
        held.let_go();
        terminal.ends();
        assert!(
            terminal.said().contains("Which add do you mean?"),
            "{}",
            terminal.said()
        );

        let standing = page(app, &run, &here.person).await["claude"].clone();
        assert_eq!(
            (&standing["at_work"], &standing["stopped"], &standing["in_terminal"]),
            (&json!(null), &json!(null), &json!(true))
        );
        assert_eq!(standing["notes"], json!(["Leave the readme alone."]));
        assert_eq!(from_page(app, &run, &here.person).await, json!(null));
        let read = read_by_the_helper(&here, &run).await?;
        assert!(!read.contains("Which add do you mean?"), "{read}");
        // It works by itself again once they press the button.
        claude(place, &format!("{FIX}; ends 'add adds now.'"));
        press(place, &run, Asked::default()).await?.1.ends();
        assert_eq!(from_page(app, &run, &here.person).await["said"], "add adds now.");
        Ok(())
    })
    .await
}

/// A run whose person wants to know something, and no change.
fn analyzes(ticket: &str) -> NewRun {
    NewRun {
        mode: RunMode::Analyze,
        ..asked(ticket)
    }
}

// Acceptance (V48): a run that only analyzes works with a person's own Claude Code too. It can
// read and nothing else, and what it says last is the report on the run's page.
#[laravel::test]
async fn it_only_reads_and_reports_when_that_is_all_a_run_asks_for() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        commit(&here.project, &[("CLAUDE.md", "Say it in one line.\n")]);
        let seen = claude(
            place,
            "words 'I look at add first.'; uses Read src/lib.rs; ends 'add subtracts: src/lib.rs, line 1.'",
        );
        let run = runs::submit(&here.project, &here.person, analyzes("What is wrong with add?")).await?;
        let (session, mut program) = press(place, &run, Asked::default()).await?;
        program.ends();

        let run = reloaded(&run).await?;
        assert_eq!(run.status, RunStatus::Completed, "{:?} {}", run.failure, program.said());
        assert_eq!(run.findings.as_deref(), Some("add subtracts: src/lib.rs, line 1."));
        assert!(run.changes.as_ref().unwrap().is_empty());
        assert_eq!((run.patch_text(), run.report.is_none()), (None, true));
        assert_eq!(journaled(&run, "findings").await?.len(), 1);
        assert_eq!(ClaudeSession::find_or_fail(session.id).await?.stopped, None);
        assert_eq!(folder(place), 0, "source was left on this computer");
        app.get(format!("/runs/{}", run.id))
            .acting_as(&here.person)
            .await
            .assert_inertia()
            .equals("run.findings", "add subtracts: src/lib.rs, line 1.");

        let arguments = noted(&seen, "arguments").pop().unwrap();
        assert!(arguments.contains("--print\n"), "{arguments}");
        assert!(arguments.contains("--tools=Read,Grep,Glob\n"), "{arguments}");
        for not in ["Edit", "Write", "Bash", "acceptEdits"] {
            assert!(!arguments.contains(not), "it may use {not}: {arguments}");
        }
        let told = noted(&seen, "task").pop().unwrap();
        for wanted in [
            "What is wrong with add?",
            "Your last message is the report",
            "Say it in one line.",
        ] {
            assert!(told.contains(wanted), "{told}");
        }
        // Nobody asks it for a change, so nothing is said of what one may touch.
        assert!(
            !told.contains("Tollgate runs the checks") && !told.contains("protect"),
            "{told}"
        );
        Ok(())
    })
    .await
}

// It may have a file changed all the same: by a hand of its person's, or by a Claude Code that
// isn't what it says. That is no report, and the next one starts from the source.
#[laravel::test]
async fn a_report_beside_a_change_is_not_taken() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, analyzes("What is wrong with add?")).await?;
        for (work, why) in [
            (format!("{FIX}; ends 'I fixed add.'"), SessionEnd::Refused),
            ("ends ''".to_string(), SessionEnd::Nothing),
        ] {
            claude(place, &work);
            let (session, mut program) = press(place, &run, Asked::default()).await?;
            program.ends();
            let session = ClaudeSession::find_or_fail(session.id).await?;
            assert_eq!(session.stopped, Some(why), "{}", program.said());
            let run = reloaded(&run).await?;
            assert_eq!((run.status, run.findings), (RunStatus::Running, None));
        }

        claude(place, "grep -q 'a - b' src/lib.rs && ends 'add subtracts.'");
        press(place, &run, Asked::default()).await?.1.ends();
        let run = reloaded(&run).await?;
        assert_eq!(run.status, RunStatus::Completed, "{:?}", run.failure);
        assert_eq!(run.findings.as_deref(), Some("add subtracts."));
        Ok(())
    })
    .await
}

// The command does the same: nobody has to sit beside a Claude Code that only reads.
#[laravel::test]
async fn a_terminal_brings_the_report_too() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, analyzes("What is wrong with add?")).await?;
        let types = || Terminal::types(place, &["tollgate:claude", &run.id.to_string()]);
        claude(place, "fails 'Not logged in · Please run /login'");
        let mut terminal = types();
        terminal.ends();
        assert!(terminal.said().contains("There is no report."), "{}", terminal.said());
        assert_eq!(reloaded(&run).await?.status, RunStatus::Running);

        let seen = claude(place, "ends 'add subtracts.'");
        let mut terminal = types();
        terminal.ends();
        let said = terminal.said();
        let run = reloaded(&run).await?;
        assert_eq!(run.status, RunStatus::Completed, "{:?} {said}", run.failure);
        assert_eq!(run.findings.as_deref(), Some("add subtracts."));
        assert!(
            said.contains("add subtracts.") && said.contains("The report is ready"),
            "{said}"
        );
        assert!(!said.contains("checks"), "{said}");
        assert!(
            noted(&seen, "arguments")
                .pop()
                .unwrap()
                .contains("--tools=Read,Grep,Glob\n")
        );
        Ok(())
    })
    .await
}

// What is left of one that was stopped isn't done. Whoever only presses Enter in a terminal goes on
// with it, and doesn't hand it over.
#[laravel::test]
async fn a_terminal_goes_on_with_what_is_half_done() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let held = Held::new(scratch);
        claude(
            place,
            &format!(
                "echo '// begun' >> README.md; words 'Next I fix add.'\n{}",
                held.script("true")
            ),
        );
        let (_, mut program) = press(place, &run, Asked::default()).await?;
        until("it never began", async || held.began()).await;
        claude_sessions::stop(&run, &here.person).await?.unwrap();
        program.ends();

        claude(place, FIX);
        let mut terminal = Terminal::types(place, &["tollgate:claude", &run.id.to_string()]);
        terminal.ends();
        let said = terminal.said();
        assert!(said.contains("Next I fix add."), "{said}");
        let done = reloaded(&run).await?;
        assert_eq!(done.status, RunStatus::Completed, "{:?} {said}", done.failure);
        assert!(done.patch_text().unwrap().contains("+// begun"));
        Ok(())
    })
    .await
}

// The command for a run that needs nobody any more opens nothing, so nothing about it changes.
#[laravel::test]
async fn a_terminal_that_opens_nothing_changes_nothing() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        claude(place, &format!("{FIX}; ends 'add adds now.'"));
        press(place, &run, Asked::default()).await?.1.ends();
        let mut terminal = Terminal::types(place, &["tollgate:claude", &run.id.to_string()]);
        terminal.ends();
        assert!(
            terminal.said().contains("is not waiting for Claude Code"),
            "{}",
            terminal.said()
        );
        assert_eq!(from_page(app, &run, &here.person).await["said"], "add adds now.");
        assert!(!reloaded(&run).await?.in_terminal);
        Ok(())
    })
    .await
}

// Its work was done when its person stopped it, so what it said of that is there to read. The next
// attempt waits for them: whatever would have gone on with it has ended.
#[laravel::test]
async fn stopped_during_the_checks_it_keeps_what_it_said() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let checks = Held::new(scratch);
        let rules = RuleDocument {
            checks: vec![checks.check("tests", "false")],
            ..retrying()
        };
        let here = here(scratch, rules).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        claude(place, &format!("{FIX}; ends 'add adds now.'"));
        let (session, mut program) = press(place, &run, Asked::default()).await?;
        until("the checks never began", async || checks.began()).await;
        claude_sessions::stop(&run, &here.person).await?.unwrap();
        program.ends();
        checks.let_go();
        until("nobody prepared the next attempt", async || {
            own_computer::waiting_for(&here.person).await.unwrap().len() == 1
        })
        .await;
        let stopped = ClaudeSession::find_or_fail(session.id).await?;
        assert_eq!(stopped.stopped, Some(SessionEnd::Asked), "{}", program.said());
        assert_eq!(reloaded(&run).await?.status, RunStatus::Failed);
        assert_eq!(
            from_page(app, &run, &here.person).await,
            json!({ "said": "add adds now.", "goes_on": false })
        );
        Ok(())
    })
    .await
}

// The message may take a while to be sent. Whoever reads the page meanwhile can go on already.
#[laravel::test]
async fn nobody_waits_until_a_message_is_sent() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let slow = std::net::TcpListener::bind("127.0.0.1:0")?;
        slow.set_nonblocking(true)?;
        create!(NotificationChannel {
            organization_id: here.organization.id,
            kind: ChannelKind::Webhook,
            name: "One that never answers",
            url: format!("http://{}/", slow.local_addr()?),
            secret: Some("a secret of thirty-two characters".to_string()),
            hint: "127.0.0.1",
            events: vec![NotificationEvent::RunWaitingForPerson],
        })
        .await?;
        claude(place, "ends 'Which add do you mean?'");
        let (_, mut program) = press(place, &run, Asked::default()).await?;
        let mut message = None;
        until("nobody was told", async || {
            message = slow.accept().ok();
            message.is_some()
        })
        .await;
        let standing = page(app, &run, &here.person).await["claude"].clone();
        assert_eq!(standing["at_work"], json!(null), "{standing}");
        assert_eq!(standing["stopped"]["why"], "nothing");
        drop((message, slow));
        program.ends();
        Ok(())
    })
    .await
}

// Nobody is there who would end one that hangs.
#[laravel::test]
async fn it_stops_when_it_takes_longer_than_an_agent_may() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let held = Held::new(scratch);
        claude(
            place,
            &format!("uses Edit src/lib.rs; {FIX}\n{}\nends done", held.script("true")),
        );
        fs::write(place.work.join(".env"), "TOLLGATE_AGENT_TIMEOUT_SECONDS=1\n")?;
        let (session, mut program) = press(place, &run, Asked::default()).await?;
        program.ends();
        let session = ClaudeSession::find_or_fail(session.id).await?;
        assert_eq!(session.stopped, Some(SessionEnd::TooLong), "{}", program.said());
        assert_eq!(session.changed.unwrap().0, ["src/lib.rs"], "what it did is kept");
        assert_eq!(reloaded(&run).await?.status, RunStatus::Running);
        Ok(())
    })
    .await
}

/// The plan of the team, and what each of its agents does.
fn team() -> String {
    team_that(FIX, "echo 'add adds' >> README.md")
}

/// The same team, with what the agent for the sum does, and the one for the readme.
fn team_that(sum: &str, readme: &str) -> String {
    let plan = json!({ "team": {
        "summary": "The sum and the readme.",
        "parts": [
            { "title": "The sum", "task": "Fix add.", "paths": ["src/**"], "step": 1 },
            { "title": "The readme", "task": "Say what add does.", "paths": ["README.md"], "step": 1 },
        ],
    } });
    let answer = serde_json::to_string(&plan.to_string()).unwrap();
    let ends = format!("{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":{answer}}}");
    format!(
        "case \"$*\" in\n*Edit,Write*) case \"$task\" in *'this is yours, \"The sum\"'*) {sum} ;; *) {readme} ;; esac; ends done ;;\n*) cat <<'PLAN'\n{ends}\nPLAN\n;;\nesac"
    )
}

// Acceptance (V43): the same for a team. Its plan waits for its person, who starts it on the
// page, and then the agents work at the same time.
#[laravel::test]
async fn a_team_works_by_itself_once_its_plan_is_read() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let new = NewRun {
            team: Some(Wanted { see_first: true }),
            ..asked("Fix add and say so")
        };
        let run = runs::submit(&here.project, &here.person, new).await?;
        claude(place, &team());
        let (_, mut program) = press(place, &run, Asked::default()).await?;
        program.ends();
        assert_eq!(
            reloaded(&run).await?.status,
            RunStatus::AwaitingPlan,
            "{}",
            program.said()
        );
        assert_eq!(sessions().await?.pop().unwrap().stopped, None);
        // Only a person starts a plan.
        let refused = claude_sessions::ask(&reloaded(&run).await?, &here.person, Asked::default()).await;
        assert!(refused.unwrap_err().to_string().contains("plan waits for you"));

        teams::begin(&reloaded(&run).await?, &here.person, Choice::AsPlanned).await?;
        let (_, mut program) = press(place, &run, Asked::default()).await?;
        program.ends();
        let done = reloaded(&run).await?;
        assert_eq!(
            done.status,
            RunStatus::Completed,
            "{:?} {}",
            done.failure,
            program.said()
        );
        assert_eq!(teams::parts(run.id).await?.len(), 2);
        let events = page(app, &run, &here.person).await;
        assert_eq!(events, json!(null), "it waits for nobody's Claude Code any more");
        Ok(())
    })
    .await
}

// Tollgate lays the copies of a step's agents out one after the other, and in a big repository each
// takes a while. An agent begins as soon as its own copy is there, whoever is at work already.
#[laravel::test]
async fn the_agents_of_a_step_work_at_the_same_time() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        for from_the_page in [true, false] {
            let new = NewRun {
                team: Some(Wanted { see_first: true }),
                ..asked("Fix add and say so")
            };
            let run = runs::submit(&here.project, &here.person, new).await?;
            claude(place, &team());
            press(place, &run, Asked::default()).await?.1.ends();
            teams::begin(&reloaded(&run).await?, &here.person, Choice::AsPlanned).await?;
            let late = teams::parts(run.id).await?[1].id;
            let the_second_is = async |status| {
                update!(WorkerJob::query().filter(WorkerJob::agent_run_id.eq(late)) { status: status }).await
            };
            the_second_is(JobStatus::Expired).await?;

            // Each waits for the other one.
            let here_too = format!("at-work-{}", run.id);
            let together = |does: &str| {
                format!(
                    "touch \"$seen/{here_too}.$$\"; n=0; until [ $(ls \"$seen\" | grep -c '^{here_too}') -ge 2 ]; do [ $n -ge 200 ] && fails 'Nobody else came.'; sleep 0.05; n=$((n+1)); done; {does}"
                )
            };
            let seen = claude(
                place,
                &team_that(&together(FIX), &together("echo 'add adds' >> README.md")),
            );
            let mut program = match from_the_page {
                true => press(place, &run, Asked::default()).await?.1,
                false => Terminal::types(place, &["tollgate:claude", &run.id.to_string()]),
            };
            until("nobody began", async || noted(&seen, &here_too).len() == 1).await;
            the_second_is(JobStatus::Queued).await?;
            program.ends();
            let done = reloaded(&run).await?;
            assert_eq!(done.status, RunStatus::Completed, "{:?} {}", done.failure, program.said());
        }
        Ok(())
    })
    .await
}

// What a team had done when it was stopped on the page is there for the agents that the terminal
// starts. At its person's share of the plan it starts none.
#[laravel::test]
async fn a_team_stopped_on_its_page_goes_on_in_a_terminal() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        let new = NewRun {
            team: Some(Wanted { see_first: false }),
            ..asked("Fix add and say so")
        };
        let run = runs::submit(&here.project, &here.person, new).await?;
        let held = Held::new(scratch);
        let then_waits = |does: &str| format!("{does}; touch \"$seen/begun.$$\"; {}", held.script("true"));
        let seen = claude(
            place,
            &team_that(&then_waits(FIX), &then_waits("echo 'add adds' >> README.md")),
        );
        let asks = Asked {
            note: Some("Keep it short.".into()),
            ..Asked::default()
        };
        let (_, mut program) = press(place, &run, asks).await?;
        until("they never began", async || noted(&seen, "begun").len() == 2).await;
        claude_sessions::stop(&reloaded(&run).await?, &here.person)
            .await?
            .unwrap();
        program.ends();

        let seen = claude(place, &team_that("true", "true"));
        let id = run.id.to_string();
        own_computer::save_shares(here.person.id, Some(50), None).await?;
        let now = u64::try_from(laravel::now().timestamp().as_second()).unwrap();
        let used = PlanUse::reported(Window::Week, 55.0, now + 86_400, now).unwrap();
        own_computer::heard(here.person.id, &[used]).await?;
        let mut terminal = Terminal::types(place, &["tollgate:claude", &id]);
        terminal.ends();
        assert!(terminal.said().contains("to stop at 50%"), "{}", terminal.said());
        assert_eq!(noted(&seen, "task").len(), 3, "the lead and the two before");

        own_computer::save_shares(here.person.id, None, None).await?;
        let mut terminal = Terminal::types(place, &["tollgate:claude", &id]);
        terminal.ends();
        let told = noted(&seen, "task").split_off(3);
        assert_eq!(told.len(), 2);
        for told in told {
            assert!(
                told.contains("An earlier session") && told.contains("Keep it short."),
                "{told}"
            );
        }
        let done = reloaded(&run).await?;
        assert_eq!(
            done.status,
            RunStatus::Completed,
            "{:?} {}",
            done.failure,
            terminal.said()
        );
        assert!(done.patch_text().unwrap().contains("+add adds"));
        Ok(())
    })
    .await
}

// Two of them in one folder would undo each other's work.
#[laravel::test]
async fn only_one_works_on_a_run_at_a_time() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let held = Held::new(scratch);
        // In a terminal nobody reads what it prints as messages, and it does the same.
        claude(place, &format!("{}\nends done", held.script(FIX)));
        let mut terminal = Terminal::types(place, &["tollgate:claude", &run.id.to_string()]);
        until("the terminal never opened it", async || held.began()).await;
        let standing = page(app, &run, &here.person).await["claude"].clone();
        assert_eq!(standing["at_work"]["by"], "terminal", "{standing}");
        let refused = claude_sessions::ask(&run, &here.person, Asked::default())
            .await
            .unwrap_err();
        assert!(refused.to_string().contains("in a terminal"), "{refused}");
        assert!(sessions().await?.is_empty());
        held.let_go();
        terminal.ends();

        let run = runs::submit(&here.project, &here.person, asked("Fix add again")).await?;
        let held = Held::new(scratch);
        claude(
            place,
            &format!("{}\nends done", held.script("echo '// more' >> src/lib.rs")),
        );
        let (_, mut program) = press(place, &run, Asked::default()).await?;
        until("the program never opened it", async || held.began()).await;
        let mut terminal = Terminal::types(place, &["tollgate:claude", &run.id.to_string()]);
        terminal.ends();
        assert!(terminal.said().contains("started from its page"), "{}", terminal.said());
        held.let_go();
        program.ends();
        Ok(())
    })
    .await
}

// Two tabs, pressed at the same moment. Both find nobody at work, and only then does the first
// leave its session, a second before the other.
#[laravel::test]
async fn two_presses_at_once_start_one() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let held = Held::new(scratch);
        claude(place, &format!("{}\nends done", held.script(FIX)));
        let stand_in = place.work.join("claude");
        let [first, second] = ["first", "second"].map(|press| place.work.join(press).display().to_string());
        let looks = format!(
            "#!/bin/sh\nif [ \"$1\" = --version ]; then\nif mkdir '{first}' 2>/dev/null; then n=0; until [ -e '{second}' ] || [ $n -ge 200 ]; do sleep 0.05; n=$((n+1)); done\nelif mkdir '{second}' 2>/dev/null; then sleep 1; fi\nfi"
        );
        fs::write(
            &stand_in,
            fs::read_to_string(&stand_in)?.replacen("#!/bin/sh", &looks, 1),
        )?;

        let ask = || claude_sessions::ask(&run, &here.person, Asked::default());
        let (first, second) = task::try_join!(ask(), ask())?;
        let begin =
            |session: &ClaudeSession| Terminal::types(place, &["tollgate:claude-alone", &session.id.to_string()]);
        let mut at_work = begin(&first);
        until("it never began", async || held.began()).await;
        begin(&second).ends();
        assert_eq!(sessions().await?.len(), 1, "the second has nothing to do");
        let standing = page(app, &run, &here.person).await["claude"].clone();
        assert_eq!(standing["at_work"]["by"], "page", "{standing}");

        held.let_go();
        at_work.ends();
        assert_eq!(reloaded(&run).await?.status, RunStatus::Completed, "{}", at_work.said());
        Ok(())
    })
    .await
}

// The Mac was switched off, or the program was killed. The page notices, and the run goes on.
#[laravel::test]
async fn one_that_is_gone_without_a_word_can_be_started_again() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let held = Held::new(scratch);
        claude(
            place,
            &format!("uses Edit README.md\n{}\nends done", held.script("true")),
        );
        let (gone, mut program) = press(place, &run, Asked::default()).await?;
        until("the page never said what it does", async || {
            page(app, &run, &here.person).await["claude"]["at_work"]["agents"][0]["changed"] == json!(["README.md"])
        })
        .await;
        program.send("KILL");
        program.ends();
        let standing = page(app, &run, &here.person).await["claude"].clone();
        assert_eq!(standing["stopped"]["why"], "gone", "{standing}");
        assert_eq!(standing["stopped"]["changed"], json!(["README.md"]));
        assert_eq!(own_computer::waiting_for(&here.person).await?.len(), 1);

        claude(place, &format!("{FIX}; ends done"));
        let (_, mut program) = press(place, &run, Asked::default()).await?;
        program.ends();
        assert_eq!(reloaded(&run).await?.status, RunStatus::Completed, "{}", program.said());
        assert_eq!(
            ClaudeSession::find_or_fail(gone.id).await?.stopped,
            Some(SessionEnd::Gone)
        );
        Ok(())
    })
    .await
}

// Killed alone, the program leaves its Claude Code at work, and a real one goes on to the end of
// the task. Whoever has the run next ends it first: both would write into the same files.
#[laravel::test]
async fn one_that_outlives_its_program_is_ended_before_the_next_begins() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        for by in ["page", "terminal"] {
            let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
            let old = Held::new(scratch);
            claude(
                place,
                &format!("uses Edit README.md\n{}", old.script("echo '// late' >> README.md")),
            );
            let (_, mut program) = press(place, &run, Asked::default()).await?;
            until("the page never said what it does", async || {
                old.began()
                    && page(app, &run, &here.person).await["claude"]["at_work"]["agents"][0]["changed"]
                        == json!(["README.md"])
            })
            .await;
            program.crashes();

            let new = Held::new(scratch);
            claude(
                place,
                &format!(
                    "touch '{}'; sleep 1\n{}\nends done",
                    old.0.join("go").display(),
                    new.script(FIX)
                ),
            );
            let mut next = match by {
                "page" => press(place, &run, Asked::default()).await?.1,
                _ => Terminal::types(place, &["tollgate:claude", &run.id.to_string()]),
            };
            until("the next one never began", async || new.began()).await;
            let at_work = page(app, &run, &here.person).await["claude"]["at_work"].clone();
            assert_eq!(at_work["by"], by);
            if by == "terminal" {
                assert_eq!(at_work["agents"], json!([]), "that was the one before");
            }
            new.let_go();
            next.ends();
            let done = reloaded(&run).await?;
            assert_eq!(done.status, RunStatus::Completed, "{:?} {}", done.failure, next.said());
            assert!(
                !done.patch_text().unwrap().contains("late"),
                "both of them were at work"
            );
        }
        Ok(())
    })
    .await
}

// A run that is stopped takes its Claude Code along.
#[laravel::test]
async fn it_ends_with_the_run() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let held = Held::new(scratch);
        claude(place, &format!("{}\nends done", held.script("true")));
        let (session, mut program) = press(place, &run, Asked::default()).await?;
        until("it never began", async || held.began()).await;
        let address = format!("/runs/{}", run.id);
        app.post(format!("{address}/stop"))
            .acting_as(&here.person)
            .from(&address)
            .await
            .assert_redirect_back();
        program.ends();
        assert_eq!(reloaded(&run).await?.status, RunStatus::Stopped);
        let session = ClaudeSession::find_or_fail(session.id).await?;
        assert!(session.ended_at.is_some());
        assert_eq!(session.stopped, None, "nothing is left to go on with");
        assert_eq!(folder(place), 0);
        Ok(())
    })
    .await
}

// `claude` may be a script that starts the real one, as some version managers have it. Whoever stops
// it stops both. And a run that is given up takes the one along that outlived its program.
#[laravel::test]
async fn none_works_on_once_its_person_said_stop() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        let number = place.work.join("number");
        let gone = async |what: &str| {
            let number = fs::read_to_string(&number).unwrap();
            let looks = || {
                let mut looks = Command::new("kill");
                looks.args(["-0", number.trim()]).stderr(Stdio::null());
                looks.status().unwrap().success()
            };
            let began = Instant::now();
            while looks() {
                assert!(began.elapsed() < Duration::from_secs(8), "it works on, {what}");
                task::sleep(Duration::from_millis(20)).await;
            }
        };
        for script_around in [false, true] {
            let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
            let stands_in = |held: &Held| {
                let work = format!("echo $$ > '{}'\n{}", number.display(), held.script("true"));
                claude(place, &work);
                if script_around {
                    let real = place.work.join("real");
                    fs::rename(place.work.join("claude"), &real).unwrap();
                    terminal::claude(place, &format!("'{}' \"$@\"\nexit $?", real.display()));
                }
            };

            let held = Held::new(scratch);
            stands_in(&held);
            let (_, mut program) = press(place, &run, Asked::default()).await?;
            until("it never began", async || held.began()).await;
            claude_sessions::stop(&run, &here.person).await?.unwrap();
            program.ends();
            gone("though it was stopped").await;

            let held = Held::new(scratch);
            stands_in(&held);
            let (_, mut program) = press(place, &run, Asked::default()).await?;
            until("it never went on", async || held.began()).await;
            program.crashes();
            own_computer::give_up(&run, &here.person).await?;
            gone("though its run is over").await;
            assert_eq!(folder(place), 0);
        }
        Ok(())
    })
    .await
}

fn own_app() -> Application {
    let own = unique_dir("own");
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "local")
        .with_env("CACHE_STORE", "database")
        .with_env("WORKFLOW_STORE", "database")
        .with_env("TOLLGATE_CLAUDE", own.join("claude").display().to_string())
        .with_env("TOLLGATE_OWN_COMPUTER_DIR", own.join("runs").display().to_string())
        .create()
}

/// A Claude Code that is there and is never started.
fn installed(scratch: &mut Scratch) {
    let claude = PathBuf::from(laravel::config().section::<Tollgate>().claude.clone());
    let own = scratch.keep(claude.parent().unwrap().to_path_buf());
    fs::create_dir_all(&own).unwrap();
    fs::write(&claude, "#!/bin/sh\necho '2.1.358 (Claude Code)'\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&claude, fs::Permissions::from_mode(0o755)).unwrap();
}

/// What the button says beside itself after `user` pressed it on `run`.
async fn said_to(app: &Application, run: &AgentRun, user: &User) -> String {
    let answer = app
        .post(format!("/runs/{}/claude", run.id))
        .acting_as(user)
        .header("Accept", "application/json")
        .await;
    answer.json()["errors"]["claude"][0]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

// The button starts a program with the plan of whoever this computer is. It is for one person's
// own Tollgate, for the runs they started, in a browser they signed in to.
#[laravel::test(app = own_app)]
async fn only_whoever_has_tollgate_to_themselves_may_start_it(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    installed(&mut scratch);
    let here = here(&mut scratch, rules()).await?;
    let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;

    app.post(format!("/runs/{}/claude", run.id))
        .await
        .assert_redirect_to("/login");
    let (_, token) = tokens::issue(&here.person, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns], 30).await?;
    app.post(format!("/runs/{}/claude", run.id))
        .token(&token)
        .await
        .assert_forbidden();

    let standing = page(&app, &run, &here.person).await;
    assert_eq!(standing["claude"]["may_start"], true, "{standing}");

    // Someone else has an account now, so this computer's Claude Code may be anyone's.
    let other = member(&here.organization, Role::Engineer).await?;
    let standing = page(&app, &run, &here.person).await;
    assert_eq!(standing["claude"]["may_start"], false);
    assert!(
        standing["claude"]["why_not"]
            .as_str()
            .unwrap()
            .contains("Other people have accounts")
    );
    assert!(standing["command"].is_string(), "the terminal is there for them");
    assert!(
        said_to(&app, &run, &here.person)
            .await
            .contains("Other people have accounts")
    );
    assert!(said_to(&app, &run, &other).await.contains("Only whoever started a run"));
    assert_eq!(page(&app, &run, &other).await["claude"], json!(null));
    assert!(sessions().await?.is_empty());
    assert!(journaled(&run, "own_computer.started").await?.is_empty());
    Ok(())
}

#[laravel::test(app = own_app)]
async fn it_says_why_there_is_nothing_to_start(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = here(&mut scratch, rules()).await?;
    let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;

    let standing = page(&app, &run, &here.person).await["claude"].clone();
    assert_eq!(standing["may_start"], false);
    assert!(
        standing["why_not"].as_str().unwrap().contains("Install Claude Code"),
        "{standing}"
    );
    assert!(said_to(&app, &run, &here.person).await.contains("Install Claude Code"));

    installed(&mut scratch);
    let answered = AgentRun::query().filter(AgentRun::id.eq(run.id));
    update!(answered {
        status: RunStatus::Failed
    })
    .await?;
    assert!(
        said_to(&app, &run, &here.person)
            .await
            .contains("nothing for Claude Code to do")
    );

    // One of another kind runs in a sandbox, whatever computer that is on.
    let agent = NewRun {
        agent: "command".into(),
        ..asked("Fix add")
    };
    let sandboxed = runs::submit(&here.project, &here.person, agent).await?;
    assert!(
        said_to(&app, &sandboxed, &here.person)
            .await
            .contains("nothing for Claude Code to do")
    );
    assert!(sessions().await?.is_empty());
    Ok(())
}

/// Talks to a Tollgate as a browser does, with what it was given to remember.
struct Browser {
    at: String,
    jar: PathBuf,
}

impl Browser {
    fn curl(&self, arguments: &[&str]) -> String {
        let answer = self.jar.with_extension("answer");
        let mut asks = Command::new("curl")
            .arg("--silent")
            .arg("--cookie-jar")
            .arg(&self.jar)
            .arg("--cookie")
            .arg(&self.jar)
            .args(["--write-out", "\n%{http_code} %{redirect_url}"])
            .args(arguments)
            .stdout(fs::File::create(&answer).unwrap())
            .spawn()
            .unwrap();
        // Not curl's own limit: on a Mac that runs on while the computer sleeps, and the
        // server doesn't.
        let began = Instant::now();
        while asks.try_wait().unwrap().is_none() {
            if began.elapsed() > Duration::from_secs(60) {
                asks.kill().unwrap();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        String::from_utf8_lossy(&fs::read(&answer).unwrap()).into_owned()
    }

    fn get(&self, path: &str) -> String {
        self.curl(&[&format!("{}{path}", self.at)])
    }

    /// Sends a form like a page of Tollgate does.
    fn send(&self, method: &str, path: &str, form: &Value) -> String {
        let jar = fs::read_to_string(&self.jar).unwrap();
        let token = jar
            .lines()
            .find_map(|line| line.split('\t').skip_while(|word| *word != "XSRF-TOKEN").nth(1))
            .expect("a page gives a token")
            .replace("%3D", "=");
        self.curl(&[
            "--request",
            method,
            "--header",
            &format!("X-XSRF-TOKEN: {token}"),
            "--header",
            "Content-Type: application/json",
            "--data",
            &form.to_string(),
            &format!("{}{path}", self.at),
        ])
    }
}

/// The real server, and someone who signed in to it.
struct Server {
    program: Terminal,
    browser: Browser,
}

impl Server {
    async fn of(place: &Place, person: &User) -> Server {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|free| free.local_addr())
            .unwrap()
            .port();
        let program = Terminal::types(place, &["serve", "--host", "127.0.0.1", "--port", &port.to_string()]);
        let browser = Browser {
            at: format!("http://127.0.0.1:{port}"),
            jar: place.work.join("cookies"),
        };
        // The sign-in page is drawn from files that aren't built for tests. What sends there isn't.
        until("the server never answered", async || {
            browser.get("/dashboard").contains("302 ")
        })
        .await;
        let signed_in = browser.send(
            "POST",
            "/login",
            &json!({ "email": person.email, "password": "password" }),
        );
        assert!(signed_in.contains("/dashboard"), "{signed_in} {}", program.said());
        Server { program, browser }
    }

    fn ends(&mut self) {
        self.program.send("TERM");
        self.program.ends();
    }
}

// Acceptance (V43): the real server, and the button itself. The server is gone before Claude Code
// is done, and it goes on all the same.
#[laravel::test]
async fn the_button_starts_it_apart_from_the_page() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        let held = Held::new(scratch);
        claude(place, &format!("uses Read README.md\n{}\nends done", held.script(FIX)));
        let mut server = Server::of(place, &here.person).await;
        // The New run page starts it with the run.
        let started = server.browser.send(
            "POST",
            "/runs",
            &json!({
                "project_id": here.project.id,
                "mode": "assist",
                "agent": "claude-code-local",
                "ticket": "Fix add",
                "alone": true,
            }),
        );
        let run = AgentRun::query().latest(AgentRun::id).first().await?.expect("a run");
        assert!(
            started.contains(&format!("/runs/{}", run.id)),
            "{started} {}",
            server.program.said()
        );
        until("it never began", async || held.began()).await;
        let twice = server
            .browser
            .send("POST", &format!("/runs/{}/claude", run.id), &json!({}));
        assert!(!twice.contains("500"), "{twice}");
        assert_eq!(sessions().await?.len(), 1, "it was started twice");

        server.ends();
        held.let_go();
        until("it ended with the server", async || {
            reloaded(&run).await.unwrap().status == RunStatus::Completed
        })
        .await;
        until("the session never ended", async || {
            sessions().await.unwrap()[0].ended_at.is_some()
        })
        .await;
        task::sleep(Duration::from_millis(200)).await;
        Ok(())
    })
    .await
}

// Acceptance (V49): nobody waits at the button until the code of a big project is there. Claude Code
// begins by itself once it is, and the page says so.
#[laravel::test]
async fn the_button_waits_for_no_code() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let code = Held::new(scratch);
        terminal::slow_code(place, &code);
        claude(place, &format!("{FIX}\nends done"));
        let mut server = Server::of(place, &here.person).await;
        let started = server.browser.send(
            "POST",
            "/runs",
            &json!({
                "project_id": here.project.id,
                "mode": "assist",
                "agent": "claude-code-local",
                "ticket": "Fix add",
                "alone": true,
            }),
        );
        let run = AgentRun::query().latest(AgentRun::id).first().await?.expect("a run");
        assert!(started.contains(&format!("/runs/{}", run.id)), "{started}");
        assert!(code.began(), "nothing held the code back");
        assert_eq!(run.seal_hash, None, "the page waited for the code");
        let session = &sessions().await?[0];
        assert!(session.began_at.is_none() && session.ended_at.is_none());
        let shown = app.get(format!("/runs/{}", run.id)).acting_as(&here.person).await;
        shown.assert_ok();

        code.let_go();
        until("Claude Code never came to the code", async || {
            reloaded(&run).await.unwrap().status == RunStatus::Completed
        })
        .await;
        assert_eq!(sessions().await?.len(), 1);
        server.ends();
        Ok(())
    })
    .await
}

// Acceptance (V43): a team is started from its page, twice: the lead that plans, and the plan. The
// agents go on with it as the lead was started, and nobody is asked a third time.
#[laravel::test]
async fn a_team_goes_on_once_its_plan_is_started_on_the_page() -> laravel::Result<()> {
    on_its_own(async |place, _app, scratch| {
        let here = here(scratch, rules()).await?;
        claude(place, &team());
        let mut server = Server::of(place, &here.person).await;
        server.browser.send(
            "POST",
            "/runs",
            &json!({
                "project_id": here.project.id,
                "mode": "assist",
                "agent": "claude-code-local",
                "ticket": "Fix add and say so",
                "team": true,
                "alone": true,
            }),
        );
        let run = AgentRun::query().latest(AgentRun::id).first().await?.expect("a run");
        until("the plan never came", async || {
            reloaded(&run).await.unwrap().status == RunStatus::AwaitingPlan
                && sessions().await.unwrap()[0].ended_at.is_some()
        })
        .await;
        server.browser.send(
            "POST",
            &format!("/runs/{}/team", run.id),
            &json!({ "start": "as_planned" }),
        );
        assert_eq!(sessions().await?.len(), 2, "nobody presses a button for that");
        until("the agents never went to work", async || {
            reloaded(&run).await.unwrap().status == RunStatus::Completed
        })
        .await;
        until("the session never ended", async || {
            sessions()
                .await
                .unwrap()
                .iter()
                .all(|session| session.ended_at.is_some())
        })
        .await;
        assert!(sessions().await?.iter().all(|session| session.stopped.is_none()));
        server.ends();
        Ok(())
    })
    .await
}

// The next attempt at a change that was sent back goes on the way the last one was started.
#[laravel::test(app = own_app)]
async fn a_change_that_is_sent_back_goes_on_as_it_was_started(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    installed(&mut scratch);
    for from_its_page in [true, false] {
        let mut fixture = awaiting_approval_under(&mut scratch, rules()).await?;
        update!(fixture.run {
            agent: "claude-code-local",
            in_terminal: !from_its_page,
        })
        .await?;
        // They started it from the page once, and may have gone on in a terminal after that.
        create!(ClaudeSession {
            agent_run_id: fixture.run.id,
            started_by_id: fixture.engineer.id,
            ended_at: laravel::now(),
        })
        .await?;
        let _workflow = waiting_workflow(&app, &fixture.run, &fixture.candidate).await;
        let _next = workflow::fake();
        let sent = app
            .post(format!("/runs/{}/send-back", fixture.run.id))
            .acting_as(&fixture.engineer)
            .form([("notes", "Say why.")])
            .await;
        let back = "Sent back. Attempt 2 has started with your notes.";
        // The people of this Tollgate share its computer, so here it is told why it can't.
        sent.assert_session_where("status", |status: String| match from_its_page {
            true => status.starts_with(&format!("{back} Claude Code didn’t start: Other people")),
            false => status == back,
        });
        let next = AgentRun::first_where(AgentRun::previous_run_id.eq(fixture.run.id))
            .await?
            .unwrap();
        assert_eq!(next.in_terminal, !from_its_page);
    }
    Ok(())
}

// Whoever wants to talk with it while it works gets the command for a terminal first. That holds
// until they press the button after all.
#[laravel::test(app = own_app)]
async fn whoever_chose_a_terminal_gets_its_command_first(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = here(&mut scratch, rules()).await?;
    installed(&mut scratch);
    app.post("/runs")
        .acting_as(&here.person)
        .form([
            ("project_id", here.project.id.to_string().as_str()),
            ("ticket", "Fix add"),
            ("mode", "assist"),
            ("agent", "claude-code-local"),
        ])
        .await
        .assert_session_has("status", "Run started.");
    let run = AgentRun::query().first_or_fail().await?;
    let claude = page(&app, &run, &here.person).await["claude"].clone();
    assert_eq!(
        (&claude["in_terminal"], &claude["may_start"]),
        (&json!(true), &json!(true))
    );

    claude_sessions::ask(&run, &here.person, Asked::default()).await?;
    assert!(!reloaded(&run).await?.in_terminal);
    Ok(())
}

// The New run page offers it where it works, and says why where it doesn't.
#[laravel::test(app = own_app)]
async fn a_new_run_can_start_it_at_once(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = here(&mut scratch, rules()).await?;
    let waits = async || {
        let page = app.get("/runs/create").acting_as(&here.person).await;
        page.assert_inertia().prop("claudeWaits").cloned().unwrap_or_default()
    };
    assert!(waits().await.as_str().unwrap().contains("Install Claude Code"));
    installed(&mut scratch);
    assert_eq!(waits().await, json!(null));
    member(&here.organization, Role::Engineer).await?;
    assert!(waits().await.as_str().unwrap().contains("Other people have accounts"));
    Ok(())
}

// What waits for a person is what they have to do something about.
#[laravel::test]
async fn a_run_at_work_waits_for_nobody() -> laravel::Result<()> {
    on_its_own(async |place, app, scratch| {
        let here = here(scratch, rules()).await?;
        let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        let organizations = std::collections::BTreeMap::from([(here.organization.id, here.organization.name.clone())]);
        let projects = [here.project.clone()];
        let count = async || -> laravel::Result<usize> {
            Ok(waiting::of(&here.person, &projects, &organizations)
                .await?
                .for_you
                .len())
        };
        let listed = async |waits: &[u64]| {
            let runs = app.get("/runs").acting_as(&here.person).await;
            runs.assert_inertia().equals("leftAlone", waits);
            let page = app.get(format!("/runs/{}", run.id)).acting_as(&here.person).await;
            page.assert_inertia()
                .equals("ownComputer.left_alone", !waits.is_empty())
                .prop("fromPage")
                .cloned()
        };
        assert_eq!(count().await?, 1);
        assert_eq!(listed(&[run.id]).await, Some(json!(null)));
        let held = Held::new(scratch);
        claude(place, &format!("{}\nends 'What do you mean?'", held.script("true")));
        let (_, mut program) = press(place, &run, Asked::default()).await?;
        until("it never began", async || held.began()).await;
        assert_eq!(count().await?, 0);
        assert_eq!(listed(&[]).await, Some(json!({ "said": null, "goes_on": false })));
        held.let_go();
        program.ends();
        assert_eq!(count().await?, 1, "it stopped with a question");
        // The question is where it can be answered.
        assert_eq!(listed(&[run.id]).await, Some(json!({ "said": null, "goes_on": false })));
        assert!(RunDirs::of(run.id).root.exists());
        Ok(())
    })
    .await
}

// Stopped after it had handed its change over, and before Tollgate read what it said of that. What
// is said in a terminal stays there.
#[laravel::test(app = own_app)]
async fn its_words_are_kept_when_they_come_after_its_end(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = here(&mut scratch, rules()).await?;
    for in_terminal in [false, true] {
        let mut run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
        update!(run {
            in_terminal: in_terminal
        })
        .await?;
        let session = create!(ClaudeSession {
            agent_run_id: run.id,
            started_by_id: here.person.id,
            ended_at: laravel::now(),
            stopped: SessionEnd::Asked,
        })
        .await?;
        claude_sessions::keep_words(&run, "add adds now.").await?;
        let said = ClaudeSession::find_or_fail(session.id).await?.said;
        assert_eq!(said.is_some(), !in_terminal, "{said:?}");
    }
    Ok(())
}

// Rows about a run go with it.
#[laravel::test(app = own_app)]
async fn a_session_belongs_to_its_run(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let here = here(&mut scratch, rules()).await?;
    let run = runs::submit(&here.project, &here.person, asked("Fix add")).await?;
    let first = create!(ClaudeSession {
        agent_run_id: run.id,
        started_by_id: here.person.id,
    })
    .await?;
    assert!(first.ended_at.is_none() && first.stopped.is_none() && !first.afresh);
    Ok(())
}
