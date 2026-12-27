//! Acceptance (V37): once a change for a folder is approved, the run's page looks in that folder
//! and says what is left: put it on a branch, commit it, push it, merge it. It gives one step at
//! a time, ticks off what is done by itself, and never says it waits for someone who is done.
//!
//! Acceptance (V39): `tollgate:take-home` goes all of that way in one command. It asks before each
//! step, runs what the page shows, does nothing where nobody answers, and ends with the folder
//! back on the branch the work goes on from.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use app::actions::helper::look::{self, Look};
use app::actions::runs;
use app::actions::take_home::Way;
use app::models::{AgentRun, Approval, CodeHost, Organization, Project, Role, RuleDocument, RunMode, RunStatus, User};
use laravel::console::Signal;
use laravel::model::{create, update};
use laravel::task;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

use common::{Scratch, demo_repo, git, git_output, member, unique_dir};

/// A person's folder and the change to it that they approved.
struct Approved {
    organization: Organization,
    person: User,
    project: Project,
    run: AgentRun,
    repo: PathBuf,
    /// Where Git reads a code host's address as a folder of the test.
    host: Option<PathBuf>,
}

impl Approved {
    async fn new(scratch: &mut Scratch, task: &str) -> laravel::Result<Approved> {
        let mut approved = Approved::not_yet(scratch, task).await?;
        approve(&approved.run, &approved.person).await?;
        approved.run = AgentRun::find_or_fail(approved.run.id).await?;
        Ok(approved)
    }

    /// The same, before they approved it.
    async fn not_yet(scratch: &mut Scratch, task: &str) -> laravel::Result<Approved> {
        let organization = Organization::factory().create().await?;
        let person = member(&organization, Role::Engineer).await?;
        let repo = demo_repo(scratch);
        // What Tollgate runs in the folder commits as whoever set Git up there.
        for (name, value) in [
            ("user.name", "Sam"),
            ("user.email", "sam@example.com"),
            ("commit.gpgSign", "false"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            git(&repo, &["config", name, value]);
        }
        let project = common::project(&organization, &repo, &["true"]).await?;
        let rules = RuleDocument {
            own_computer: Some(true),
            ..common::org_rules()
        };
        let version = common::active_rules(&organization, rules).await?;
        let run = create!(AgentRun {
            project_id: project.id,
            requested_by_id: person.id,
            ticket: task,
            mode: RunMode::Build,
            status: RunStatus::Queued,
            rule_version_ids: vec![version.id],
            agent: "command",
            base_ref: "main",
        })
        .await?;
        let run = common::verify_fix(run.id).await?;
        runs::propose_candidate(run.id).await?;
        Ok(Approved {
            organization,
            person,
            project,
            run: AgentRun::find_or_fail(run.id).await?,
            repo,
            host: None,
        })
    }

    /// The same, in a folder that was cloned from `address`.
    async fn cloned_from(scratch: &mut Scratch, address: &str) -> laravel::Result<Approved> {
        let mut approved = Approved::new(scratch, "Fix add").await?;
        let host = scratch.keep(unique_dir("host"));
        let clone = ["clone", "--quiet", "--bare", ".", host.to_str().unwrap()];
        git(&approved.repo, &clone);
        git(&approved.repo, &["remote", "add", "origin", address]);
        approved.host = Some(host);
        approved.sh("git fetch --quiet origin");
        Ok(approved)
    }

    /// Runs `command` as its owner does in a terminal.
    fn sh(&self, command: &str) {
        let mut sh = Command::new("sh");
        sh.current_dir(&self.repo)
            .args(["-c", command])
            .env("GIT_CONFIG_GLOBAL", "/dev/null");
        for role in ["AUTHOR", "COMMITTER"] {
            sh.env(format!("GIT_{role}_NAME"), "Sam")
                .env(format!("GIT_{role}_EMAIL"), "sam@example.com");
        }
        if let Some(host) = &self.host {
            let address = git_output(&self.repo, &["config", "--get", "remote.origin.url"]);
            sh.env("GIT_CONFIG_COUNT", "1")
                .env("GIT_CONFIG_KEY_0", format!("url.{}.insteadOf", host.display()))
                .env("GIT_CONFIG_VALUE_0", address);
        }
        let done = sh.output().unwrap();
        assert!(
            done.status.success(),
            "{command}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
    }

    /// What is left, as the run's page shows it to `user`.
    async fn left_for(&self, app: &Application, user: &User) -> Value {
        let page = app.get(format!("/runs/{}", self.run.id)).acting_as(user).await;
        let page = page.assert_inertia();
        page.missing("home").deferred("default", &["home"]);
        page.load_deferred_props().await.prop("home").cloned().unwrap()
    }

    async fn left(&self, app: &Application) -> Value {
        self.left_for(app, &self.person).await
    }

    fn branch(&self) -> String {
        format!("tollgate/run-{}", self.run.id)
    }

    fn take_home(&self) -> String {
        format!("tollgate:take-home {}", self.run.id)
    }

    /// The first question of `tollgate:take-home`.
    fn first(&self) -> String {
        format!("Put the change in your folder, on the branch {}?", self.branch())
    }

    fn last(&self, target: &str) -> String {
        format!(
            "Take the folder back to {target} and remove the branch {}?",
            self.branch()
        )
    }

    fn head(&self) -> String {
        git_output(&self.repo, &["branch", "--show-current"])
    }
}

/// `person` approves the change of `run`, and Tollgate hands it out.
async fn approve(run: &AgentRun, person: &User) -> laravel::Result<()> {
    let approval = create!(Approval {
        agent_run_id: run.id,
        approver_id: person.id,
        candidate_hash: run.candidate_hash.clone().expect("a change that waits for approval"),
        created_at: laravel::now(),
    })
    .await?;
    assert!(runs::deliver(run.id, approval.id).await?);
    Ok(())
}

const WORDS: &str = "What does the change do? This is its line in the project's history.";

/// Each step and how far it is, such as `folder done, committed current, merged waiting`.
fn steps(home: &Value) -> String {
    let steps = home["steps"].as_array().unwrap().iter();
    let steps = steps.map(|step| format!("{} {}", step["key"].as_str().unwrap(), step["state"].as_str().unwrap()));
    steps.collect::<Vec<_>>().join(", ")
}

fn command(home: &Value) -> &str {
    home["next"]["command"].as_str().unwrap()
}

#[laravel::test(app = common::app)]
async fn the_page_goes_along_from_the_approval_to_the_merge(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add, it's wrong").await?;

    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder current, committed waiting, merged waiting");
    assert_eq!((&home["target"], &home["remote"]), (&json!("main"), &Value::Null));
    // Only looking changes nothing.
    assert_eq!(git_output(&approved.repo, &["branch", "--list"]), "* main");

    approved.sh(command(&home));
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed current, merged waiting");
    assert_eq!(home["branch"], json!(approved.branch()));
    assert_eq!(home["unlike"], json!([]));

    approved.sh(command(&home));
    assert_eq!(
        git_output(&approved.repo, &["log", "-1", "--format=%s"]),
        "Fix add, it's wrong"
    );
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed done, merged current");

    approved.sh(command(&home));
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed done, merged done");
    assert_eq!(home["next"], Value::Null);
    let source = fs::read_to_string(approved.repo.join("src/lib.rs"))?;
    assert!(source.contains("a + b"));

    // It stays that way when the branch is tidied up and the work goes on.
    git(&approved.repo, &["branch", "--quiet", "-d", &approved.branch()]);
    fs::write(approved.repo.join("src/lib.rs"), "pub fn other() {}\n")?;
    git(&approved.repo, &["commit", "--quiet", "--all", "-m", "go on"]);
    assert_eq!(
        steps(&approved.left(&app).await),
        "folder done, committed done, merged done"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn in_a_team_it_is_pushed_and_merged_on_the_code_host(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let address = "https://sam:secret-token@github.com/acme/api.git";
    let approved = Approved::cloned_from(&mut scratch, address).await?;
    let branch = approved.branch();

    let home = approved.left(&app).await;
    assert_eq!(
        steps(&home),
        "folder current, committed waiting, pushed waiting, merged waiting"
    );
    approved.sh(command(&home));
    approved.sh(command(&approved.left(&app).await));
    let home = approved.left(&app).await;
    assert_eq!(
        steps(&home),
        "folder done, committed done, pushed current, merged waiting"
    );
    assert_eq!((&home["remote"], &home["host"]), (&json!("origin"), &json!("github")));

    approved.sh(command(&home));
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed done, pushed done, merged current");
    // The rest is on the code host, so there is a page to open and no command to run.
    assert_eq!(home["next"]["command"], Value::Null);
    assert_eq!(home["next"]["open"]["host"], json!("github"));
    assert_eq!(
        home["next"]["open"]["url"],
        json!(format!("https://github.com/acme/api/compare/main...{branch}?expand=1"))
    );
    assert!(!home.to_string().contains("secret-token"));

    // Someone merges it there. The folder hears of it when its owner fetches.
    let host = approved.host.clone().unwrap();
    git(
        &host,
        &["update-ref", "refs/heads/main", &format!("refs/heads/{branch}")],
    );
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed done, pushed done, merged current");
    approved.sh(home["next"]["fetch"].as_str().unwrap());
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed done, pushed done, merged done");
    assert_eq!(home["next"], Value::Null);
    Ok(())
}

// Someone who works alone may skip the request, and then `main` is what is to be pushed.
#[laravel::test(app = common::app)]
async fn alone_it_can_be_merged_in_the_folder_and_pushed_then(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::cloned_from(&mut scratch, "git@git.example.com:sam/api.git").await?;
    approved.sh(command(&approved.left(&app).await));
    approved.sh(command(&approved.left(&app).await));
    let home = approved.left(&app).await;
    approved.sh(home["next"]["merge"].as_str().unwrap());

    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed done, merged done, pushed current");
    approved.sh(command(&home));
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed done, pushed done, merged done");
    let host = approved.host.as_ref().unwrap();
    assert_eq!(
        git_output(host, &["rev-parse", "main"]),
        git_output(&approved.repo, &["rev-parse", "main"])
    );
    Ok(())
}

// A server Tollgate doesn't know has no page to link to. It still says what to do there.
#[laravel::test(app = common::app)]
async fn an_unknown_code_host_gets_no_link(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::cloned_from(&mut scratch, "git@git.example.com:sam/api.git").await?;
    for _ in 0..3 {
        approved.sh(command(&approved.left(&app).await));
    }
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed done, pushed done, merged current");
    assert_eq!(home["next"]["open"], Value::Null);
    assert!(home["next"]["fetch"].is_string() && home["next"]["merge"].is_string());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn what_isnt_as_approved_is_named(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add").await?;
    approved.sh(command(&approved.left(&app).await));
    fs::write(approved.repo.join("src/extra.rs"), "nobody read this\n")?;
    git(&approved.repo, &["add", "--all"]);
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed current, merged waiting");
    assert_eq!(home["unlike"], json!(["src/extra.rs"]));
    Ok(())
}

// The change can lie in the folder's files without Git being told: a plain `git apply` does that,
// and so does taking everything back out of the index. Putting it there again would fail.
#[laravel::test(app = common::app)]
async fn a_change_nobody_staged_is_found_and_committed_as_approved(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add").await?;
    approved.sh(command(&approved.left(&app).await));
    git(&approved.repo, &["reset", "--quiet"]);

    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed current, merged waiting");
    assert_eq!((&home["unstaged"], &home["unlike"]), (&json!(true), &json!([])));
    // It commits what was approved, whatever else is in the folder, and leaves that there.
    fs::write(approved.repo.join("notes.txt"), "mine\n")?;
    approved.sh(command(&home));
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed done, merged current");
    assert_eq!((&home["unstaged"], &home["unlike"]), (&json!(false), &json!([])));
    assert_eq!(git_output(&approved.repo, &["status", "--short"]), "?? notes.txt");

    // The one command does the same.
    let approved = Approved::new(&mut scratch, "Fix add").await?;
    approved.sh(command(&approved.left(&app).await));
    git(&approved.repo, &["reset", "--quiet"]);
    app.command(&approved.take_home())
        .expects_question(WORDS, "Make add add")
        .expects_confirmation("Merge it into main?", true)
        .expects_confirmation(
            format!("Remove the branch {}? Its change is in main.", approved.branch()),
            true,
        )
        .await
        .assert_successful()
        .assert_error_output_contains("not all of it is staged");
    assert_eq!(git_output(&approved.repo, &["status", "--short"]), "");
    Ok(())
}

// The branch is there and the change isn't: the patch didn't go on, or was put away again.
#[laravel::test(app = common::app)]
async fn a_branch_without_the_change_gets_it_again(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add").await?;
    approved.sh(command(&approved.left(&app).await));
    git(&approved.repo, &["reset", "--quiet", "--hard"]);
    git(&approved.repo, &["switch", "--quiet", "main"]);
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder current, committed waiting, merged waiting");
    approved.sh(command(&home));
    assert_eq!(
        steps(&approved.left(&app).await),
        "folder done, committed current, merged waiting"
    );
    Ok(())
}

// Commands name folders on this computer, and the code host's page may be nobody else's
// business. How far the change is matters to whoever approved it, too.
#[laravel::test(app = common::app)]
async fn others_see_how_far_it_is_and_nothing_to_run(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::cloned_from(&mut scratch, "git@github.com:acme/api.git").await?;
    let viewer = member(&approved.organization, Role::Viewer).await?;
    for expected in [
        "folder current, committed waiting, pushed waiting, merged waiting",
        "folder done, committed current, pushed waiting, merged waiting",
        "folder done, committed done, pushed current, merged waiting",
        "folder done, committed done, pushed done, merged current",
    ] {
        let theirs = approved.left_for(&app, &viewer).await;
        assert_eq!(steps(&theirs), expected);
        assert_eq!(theirs["next"], Value::Null);
        assert_eq!((&theirs["whole"], &theirs["back"]), (&Value::Null, &Value::Null));
        assert!(!theirs.to_string().contains(approved.repo.to_str().unwrap()));
        let mine = approved.left(&app).await;
        if let Some(command) = mine["next"]["command"].as_str() {
            approved.sh(command);
        }
    }

    let gone = approved.repo.with_extension("moved");
    scratch.keep(gone.clone());
    fs::rename(&approved.repo, &gone)?;
    let theirs = approved.left_for(&app, &viewer).await;
    assert_eq!(theirs, Value::Null);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_folder_it_cannot_read_still_gets_the_command(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add").await?;
    let gone = approved.repo.with_extension("moved");
    scratch.keep(gone.clone());
    fs::rename(&approved.repo, &gone)?;
    let home = approved.left(&app).await;
    assert_eq!(home["steps"], json!([]));
    assert!(home["unread"].as_str().unwrap().contains("No such file"));
    assert!(command(&home).contains("git switch -c"));
    Ok(())
}

// The task is a stranger's text when it came from a ticket, and it becomes part of a command.
#[laravel::test(app = common::app)]
async fn a_task_cannot_write_the_command(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let task = "Fix '$(touch sprung)' `touch sprung`; touch sprung\u{202e} && \"touch\" sprung\nand more";
    let approved = Approved::new(&mut scratch, task).await?;
    approved.sh(command(&approved.left(&app).await));
    approved.sh(command(&approved.left(&app).await));
    assert!(!approved.repo.join("sprung").exists());
    let subject = git_output(&approved.repo, &["log", "-1", "--format=%s"]);
    assert_eq!(
        subject,
        "Fix '$(touch sprung)' `touch sprung`; touch sprung && \"touch\" sprung"
    );

    let long = Approved::new(&mut scratch, &"word ".repeat(60)).await?;
    long.sh(command(&long.left(&app).await));
    long.sh(command(&long.left(&app).await));
    let subject = git_output(&long.repo, &["log", "-1", "--format=%s"]);
    assert!(subject.len() <= 72 && subject.ends_with("word"), "{subject}");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_a_delivered_change_for_a_folder_has_steps_left(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let mut approved = Approved::new(&mut scratch, "Fix add").await?;
    let page = format!("/runs/{}", approved.run.id);
    let shown = async |approved: &Approved| {
        let page = app.get(&page).acting_as(&approved.person).await;
        page.assert_inertia().prop("home").cloned()
    };
    update!(approved.run {
        status: RunStatus::Rejected
    })
    .await?;
    assert_eq!(shown(&approved).await, Some(Value::Null));
    update!(approved.run {
        status: RunStatus::Delivered
    })
    .await?;
    update!(approved.project {
        code_host: CodeHost::Github
    })
    .await?;
    assert_eq!(shown(&approved).await, Some(Value::Null));
    Ok(())
}

// What Ask AI reads of a run says the same as its page. The command holds the task's own words,
// and what Tollgate tells as its own never does.
#[laravel::test(app = common::app)]
async fn their_claude_code_knows_what_is_left(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add").await?;
    approved.sh(command(&approved.left(&app).await));
    fs::write(approved.repo.join("src/extra.rs"), "nobody read this\n")?;
    git(&approved.repo, &["add", "--all"]);
    let read = look::at(Look::Run(approved.run.id), &approved.organization, &approved.person).await?;
    let read = read.expect("the run is read");
    let facts: Value = serde_json::Deserializer::from_str(&read).into_iter().next().unwrap()?;
    let left = &facts["left_after_approval"];
    assert_eq!(steps(left), "folder done, committed current, merged waiting");
    assert_eq!(left["files_not_as_approved"], json!(1));
    assert!(read.contains("| src/extra.rs"));
    assert!(!facts.to_string().contains("git -C"));
    Ok(())
}

// Run 8, the second of a real project, took five commands in five trips between the browser and
// the terminal. One was run too early, and the folder stayed on the run's branch.
#[laravel::test(app = common::app)]
async fn one_command_takes_the_change_all_the_way(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add, it's wrong").await?;
    // The page offers it beside the command for the next step alone.
    let whole = approved.left(&app).await["whole"].as_str().unwrap().to_string();
    assert!(whole.ends_with(&approved.take_home()), "{whole}");

    app.command(&approved.take_home())
        .expects_confirmation(approved.first(), true)
        .expects_question(WORDS, "Make add add, it's $(touch sprung)")
        .expects_confirmation("Merge it into main?", true)
        // The merge left the folder on main already.
        .expects_confirmation(
            format!("Remove the branch {}? Its change is in main.", approved.branch()),
            true,
        )
        .await
        .assert_successful()
        // It says what it runs.
        .assert_output_contains("git switch -c")
        .assert_output_contains("commit -m 'Make add add, it")
        .assert_error_output_contains("Nothing is left to do.");
    assert_eq!(git_output(&approved.repo, &["branch", "--list"]), "* main");
    assert_eq!(
        git_output(&approved.repo, &["log", "-1", "--format=%s by %an"]),
        "Make add add, it's $(touch sprung) by Sam"
    );
    assert!(fs::read_to_string(approved.repo.join("src/lib.rs"))?.contains("a + b"));
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed done, merged done");
    assert_eq!((&home["whole"], &home["back"]), (&Value::Null, &Value::Null));

    // Once more has nothing to ask.
    app.command(&approved.take_home())
        .await
        .assert_successful()
        .assert_error_output_contains("Nothing is left to do.");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn it_goes_on_where_it_was_left_and_after_the_merge(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add").await?;
    let host = scratch.keep(unique_dir("host"));
    git(
        &approved.repo,
        &["clone", "--quiet", "--bare", ".", host.to_str().unwrap()],
    );
    git(&approved.repo, &["remote", "add", "origin", host.to_str().unwrap()]);
    git(&approved.repo, &["fetch", "--quiet", "origin"]);
    let branch = approved.branch();

    app.command(&approved.take_home())
        .expects_confirmation(approved.first(), true)
        .expects_question(WORDS, "Fix add")
        .expects_choice("What next?", Way::Later)
        .await
        .assert_successful();
    assert_eq!(
        steps(&approved.left(&app).await),
        "folder done, committed done, pushed current, merged waiting"
    );

    app.command(&approved.take_home())
        .expects_choice("What next?", Way::Push)
        .expects_choice("What next?", Way::Later)
        .await
        .assert_successful();
    assert_eq!(
        git_output(&host, &["rev-parse", &branch]),
        git_output(&approved.repo, &["rev-parse", "HEAD"])
    );

    // It asks the code host only when its person says so, and says what it heard.
    app.command(&approved.take_home())
        .expects_choice("What next?", Way::Look)
        .await
        .assert_successful()
        .assert_error_output_contains("It isn't merged yet");

    // Someone merges it there, and other work after it.
    let other = scratch.keep(unique_dir("other"));
    git(
        &approved.repo,
        &["clone", "--quiet", host.to_str().unwrap(), other.to_str().unwrap()],
    );
    git(&other, &["merge", "--quiet", "--ff-only", &format!("origin/{branch}")]);
    fs::write(other.join("NEWS.md"), "newer\n")?;
    git(&other, &["add", "--all"]);
    git(&other, &["commit", "--quiet", "-m", "newer"]);
    git(&other, &["push", "--quiet", "origin", "main"]);

    app.command(&approved.take_home())
        .expects_choice("What next?", Way::Look)
        .expects_confirmation(approved.last("main"), false)
        .await
        .assert_successful();
    // The page says so as well, with the command for it.
    let home = approved.left(&app).await;
    assert_eq!(steps(&home), "folder done, committed done, pushed done, merged done");
    assert_eq!(approved.head(), branch);
    let back = home["back"].as_str().expect("the folder is still on the run's branch");
    assert!(
        back.contains("git switch main") && back.contains("pull --ff-only"),
        "{back}"
    );

    app.command(&approved.take_home())
        .expects_confirmation(approved.last("main"), true)
        .await
        .assert_successful();
    assert_eq!(git_output(&approved.repo, &["branch", "--list"]), "* main");
    // The next run starts from the newest code.
    assert!(approved.repo.join("NEWS.md").exists());
    assert_eq!(approved.left(&app).await["back"], Value::Null);
    Ok(())
}

// Someone who works alone needs no request, and pushes the branch it went to.
#[laravel::test(app = common::app)]
async fn it_merges_in_the_folder_first_and_pushes_that(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add").await?;
    let host = scratch.keep(unique_dir("host"));
    let host = host.to_str().unwrap();
    git(&approved.repo, &["clone", "--quiet", "--bare", ".", host]);
    git(&approved.repo, &["remote", "add", "origin", host]);
    git(&approved.repo, &["fetch", "--quiet", "origin"]);
    app.command(&approved.take_home())
        .expects_confirmation(approved.first(), true)
        .expects_question(WORDS, "Fix add")
        .expects_choice("What next?", Way::MergeHere)
        .expects_confirmation("Push main to origin?", true)
        .expects_confirmation(
            format!("Remove the branch {}? Its change is in main.", approved.branch()),
            true,
        )
        .await
        .assert_successful()
        .assert_error_output_contains("Nothing is left to do.");
    assert_eq!(
        git_output(std::path::Path::new(host), &["log", "-1", "--format=%s", "main"]),
        "Fix add"
    );
    assert_eq!(git_output(&approved.repo, &["branch", "--list"]), "* main");
    Ok(())
}

// What opens is a form, so it says that there is no request yet, and stays for what comes next.
#[laravel::test(app = common::app)]
async fn it_takes_its_person_to_the_form(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::cloned_from(&mut scratch, "git@github.com:acme/api.git").await?;
    for _ in 0..3 {
        approved.sh(command(&approved.left(&app).await));
    }
    app.command(&approved.take_home())
        .expects_choice("What next?", Way::Open)
        .expects_choice("What next?", Way::Later)
        .await
        .assert_successful()
        .assert_error_output_contains(&format!(
            "Create the pull request here: https://github.com/acme/api/compare/main...{}?expand=1",
            approved.branch()
        ));
    Ok(())
}

// `--no-interaction`, a script, or an agent that runs it: nobody said yes to anything.
#[laravel::test(app = common::app)]
async fn it_does_nothing_when_nobody_answers(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add").await?;
    app.command(&approved.take_home())
        .await
        .assert_successful()
        .assert_error_output_contains("Nothing was changed.");
    assert_eq!(git_output(&approved.repo, &["branch", "--list"]), "* main");

    // Halfway it is the same.
    approved.sh(command(&approved.left(&app).await));
    app.command(&approved.take_home()).await.assert_successful();
    assert_eq!(
        steps(&approved.left(&app).await),
        "folder done, committed current, merged waiting"
    );
    app.command(&approved.take_home())
        .expects_question(WORDS, "Fix add")
        .expects_confirmation("Merge it into main?", false)
        .await
        .assert_successful();
    app.command(&approved.take_home()).await.assert_successful();
    assert_eq!(
        steps(&approved.left(&app).await),
        "folder done, committed done, merged current"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn it_asks_before_it_takes_on_what_nobody_approved(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add").await?;
    approved.sh(command(&approved.left(&app).await));
    fs::write(approved.repo.join("src/extra.rs"), "nobody read this\n")?;
    git(&approved.repo, &["add", "--all"]);
    app.command(&approved.take_home())
        .expects_confirmation("Go on with them as they are?", false)
        .await
        .assert_successful()
        .assert_error_output_contains("src/extra.rs");
    assert_eq!(
        steps(&approved.left(&app).await),
        "folder done, committed current, merged waiting"
    );
    Ok(())
}

// A commit runs the repository's own hooks, as it does for whoever types it. They are programs
// of the repository, and Tollgate's keys are none of their business.
#[laravel::test(app = common::app)]
async fn a_hook_runs_without_tollgates_secrets_and_may_refuse(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::new(&mut scratch, "Fix add").await?;
    let hook = approved.repo.join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap())?;
    fs::write(&hook, "#!/bin/sh\nenv > .git/seen\necho 'not today' >&2\nexit 1\n")?;
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755))?;

    app.command(&approved.take_home())
        .expects_confirmation(approved.first(), true)
        .expects_question(WORDS, "Fix add")
        .await
        .assert_failed()
        .assert_output_contains("not today")
        .assert_error_output_contains("Git stopped");
    let seen = fs::read_to_string(approved.repo.join(".git/seen"))?;
    assert!(seen.contains("PATH="));
    for secret in ["APP_KEY=", "DATABASE_URL=", "TOLLGATE_"] {
        assert!(!seen.contains(secret), "the hook saw {secret}");
    }
    assert_eq!(
        steps(&approved.left(&app).await),
        "folder done, committed current, merged waiting"
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn it_waits_for_the_approval(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let approved = Approved::not_yet(&mut scratch, "Fix add").await?;
    let command = app
        .command(&approved.take_home())
        .expects_confirmation(approved.first(), false);
    let (told, given) = task::join!(command, async {
        task::sleep(Duration::from_millis(300)).await;
        approve(&approved.run, &approved.person).await
    });
    given?;
    told.assert_successful().assert_error_output_contains("approve it");

    // Whoever leaves with Ctrl+C is told how to go on, and nothing was approved by that.
    let later = Approved::not_yet(&mut scratch, "Fix add").await?;
    app.command(&later.take_home())
        .sends_signal(Signal::Interrupt)
        .await
        .assert_successful()
        .assert_error_output_contains(&later.take_home());
    assert_eq!(
        AgentRun::find_or_fail(later.run.id).await?.status,
        RunStatus::AwaitingApproval
    );

    // A change that was declined goes nowhere.
    let mut run = AgentRun::find_or_fail(later.run.id).await?;
    update!(run {
        status: RunStatus::Declined
    })
    .await?;
    app.command(&later.take_home())
        .await
        .assert_failed()
        .assert_error_output_contains("declined");
    assert_eq!(git_output(&later.repo, &["branch", "--list"]), "* main");
    app.command("tollgate:take-home 4242").await.assert_failed();
    Ok(())
}
