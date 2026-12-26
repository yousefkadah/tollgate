//! Acceptance (V37): once a change for a folder is approved, the run's page looks in that folder
//! and says what is left: put it on a branch, commit it, push it, merge it. It gives one step at
//! a time, ticks off what is done by itself, and never says it waits for someone who is done.

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use app::actions::helper::look::{self, Look};
use app::actions::runs;
use app::models::{AgentRun, Approval, CodeHost, Organization, Project, Role, RuleDocument, RunMode, RunStatus, User};
use laravel::model::{create, update};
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
        let organization = Organization::factory().create().await?;
        let person = member(&organization, Role::Engineer).await?;
        let repo = demo_repo(scratch);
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
        let approval = create!(Approval {
            agent_run_id: run.id,
            approver_id: person.id,
            candidate_hash: runs::propose_candidate(run.id).await?,
            created_at: laravel::now(),
        })
        .await?;
        assert!(runs::deliver(run.id, approval.id).await?);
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
}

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
