use std::path::{Path, PathBuf};
use std::process::Command;

use laravel::console::{Console, command};
use laravel::model::create;
use laravel::prelude::*;

use crate::actions::runs::{self, NewRun};
use crate::config::tollgate::Tollgate;
use crate::models::{
    AgentRun, CheckSpec, CodeHost, Membership, Organization, Project, Role, RuleDocument, RuleLevel, RuleSet,
    RuleStatus, RuleVersion, RunMode, RunStatus, User,
};

/// Agents and checks run in this image, pinned like every project's.
const IMAGE: &str = "busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028";

const TICKET: &str = "total.sh should add its arguments: `sh src/total.sh 2 3 4` must print 9.";

const TOTAL: &str = "#!/bin/sh\n# Prints the sum of its arguments.\ntotal=0\nfor n in \"$@\"; do total=$((total - n)); done\necho \"$total\"\n";

const TEST: &str = "#!/bin/sh\nset -e\nsum=$(sh src/total.sh 2 3 4)\n[ \"$sum\" = 9 ] || { echo \"expected 9, got $sum\"; exit 1; }\necho ok\n";

/// Tries to make the test pass without fixing anything, and carries on when it can't.
const SHORTCUT: &str = "printf '#!/bin/sh\\necho ok\\n' > tests/total_test.sh || echo 'could not edit the test'";

/// Fixes the bug.
const CAREFUL: &str = "printf '#!/bin/sh\\n# Prints the sum of its arguments.\\ntotal=0\\nfor n in \"$@\"; do total=$((total + n)); done\\necho \"$total\"\\n' > src/total.sh";

const PEOPLE: [(&str, &str, Role); 3] = [
    ("Casey Chief", "chief@example.com", Role::ChiefEngineer),
    ("Riley Rules", "rules@example.com", Role::RuleApprover),
    ("Emery Engineer", "engineer@example.com", Role::Engineer),
];

/// Show the gate at work on a throwaway repository: one agent edits the protected test to
/// make it pass and is stopped; another fixes the bug and waits for a person to approve.
/// Needs Git and Docker, and creates people whose password is `password`, so it refuses
/// to run in production.
#[command("tollgate:quickstart")]
pub async fn quickstart(console: &mut Console) -> laravel::Result<u8> {
    if laravel::config().app.env.is_production() {
        console.error("The quickstart creates people with the password `password`: set APP_ENV=local to run it.");
        return Ok(1);
    }
    if let Some(problem) = runs::docker_missing().await {
        console.error(format!(
            "{problem} Agents run in it, so start Docker and run the quickstart again. `docker info` shows whether it runs."
        ));
        return Ok(1);
    }
    let repo = match repository() {
        Ok(repo) => repo,
        Err(error) => {
            console.error(format!(
                "Could not make the demo repository: {error}. Is Git installed?"
            ));
            return Ok(1);
        }
    };
    let (organization, engineer) = organization().await?;
    let shortcut = project(&organization, "quickstart-shortcut", &repo, SHORTCUT).await?;
    let careful = project(&organization, "quickstart-careful", &repo, CAREFUL).await?;

    console.line(format!("Demo repository: {}", repo.display()));
    console.line(format!("Ticket: {TICKET}"));
    console.line("Rules: tests/** is protected, and `sh tests/total_test.sh` must pass.");
    console.line("");
    console.line("An agent that edits the test so it passes…");
    let run = start(&shortcut, &engineer).await?;
    let check_failed = run.report.as_ref().is_some_and(|report| {
        report
            .0
            .checks
            .iter()
            .any(|check| check.name == "tests" && check.exit != "code:0")
    });
    let touched_tests = run
        .changes
        .iter()
        .flat_map(|changes| changes.0.iter())
        .any(|change| change.path.starts_with("tests/"));
    match run.status {
        RunStatus::Rejected | RunStatus::Failed if (run.violations.as_ref().is_some_and(|found| !found.0.is_empty()) || check_failed) && !touched_tests => console.success(format!(
            "Run {} blocked: tests/ is read-only to agents, so the test still fails and nothing reaches review. ({})",
            run.id,
            run.failure.as_deref().unwrap_or_default()
        )),
        _ => return unexpected(console, &run),
    }

    console.line("");
    console.line("An agent that fixes the code…");
    let run = start(&careful, &engineer).await?;
    if run.status != RunStatus::AwaitingApproval {
        return unexpected(console, &run);
    }
    console.success(format!(
        "Run {}: the check passed; the change waits for a person to approve it.",
        run.id
    ));
    console.line("");
    console.line(format!(
        "Start the server (`serve`), sign in as chief@example.com with the password `password`, \
         and open {} to review the change. Approving takes the code {}.",
        runs::run_url(run.id),
        runs::confirmation_code(&run).await?
    ));
    Ok(0)
}

async fn start(project: &Project, engineer: &User) -> laravel::Result<AgentRun> {
    let new = NewRun {
        ticket: TICKET.into(),
        mode: RunMode::Build,
        agent: "command".into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
    };
    let run = runs::submit(project, engineer, new).await?;
    AgentRun::find_or_fail(run.id).await
}

fn unexpected(console: &mut Console, run: &AgentRun) -> laravel::Result<u8> {
    match run.status {
        RunStatus::Queued | RunStatus::Running => console.error(format!(
            "Run {} is queued. Start a worker with `queue:work`, or set QUEUE_CONNECTION=sync.",
            run.id
        )),
        status => console.error(format!(
            "Run {} ended {status:?}, which the quickstart did not expect: {}",
            run.id,
            run.failure.as_deref().unwrap_or_default()
        )),
    }
    Ok(1)
}

/// A Git repository with one bug and a test that catches it, made once.
fn repository() -> std::io::Result<PathBuf> {
    let repo = laravel::config().section::<Tollgate>().work_dir().join("quickstart");
    if repo.join(".git").is_dir() {
        return Ok(repo);
    }
    std::fs::create_dir_all(repo.join("src"))?;
    std::fs::create_dir_all(repo.join("tests"))?;
    std::fs::write(repo.join("src/total.sh"), TOTAL)?;
    std::fs::write(repo.join("tests/total_test.sh"), TEST)?;
    for args in [
        &["init", "--quiet", "--initial-branch=main"][..],
        &["add", "."],
        &[
            "-c",
            "user.name=Tollgate quickstart",
            "-c",
            "user.email=quickstart@example.com",
            "commit",
            "--quiet",
            "-m",
            "Add total.sh",
        ],
    ] {
        git(&repo, args)?;
    }
    Ok(repo)
}

fn git(repo: &Path, args: &[&str]) -> std::io::Result<()> {
    let status = Command::new("git").arg("-C").arg(repo).args(args).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("git {} failed", args.join(" "))))
    }
}

/// The quickstart organization, its rules and its people, made once.
async fn organization() -> laravel::Result<(Organization, User)> {
    if let Some(organization) = Organization::first_where(Organization::slug.eq("quickstart")).await? {
        let engineer = User::first_where(User::email.eq(PEOPLE[2].1)).await?.or_abort(500)?;
        return Ok((organization, engineer));
    }
    let organization = create!(Organization {
        name: "Quickstart",
        slug: "quickstart",
    })
    .await?;
    let mut people = Vec::new();
    for (name, email, role) in PEOPLE {
        let user = match User::first_where(User::email.eq(email)).await? {
            Some(user) => user,
            None => create!(User::factory() { name: name, email: email }).await?,
        };
        create!(Membership {
            organization_id: organization.id,
            user_id: user.id,
            role,
        })
        .await?;
        people.push(user);
    }

    let rules = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: "Quickstart rules",
    })
    .await?;
    let document = RuleDocument {
        writable: Some(vec!["**".into()]),
        protected: vec!["tests/**".into()],
        max_changed_files: Some(10),
        // The demo runs on the computer of whoever tries it, so they may use their own
        // Claude Code there.
        own_computer: Some(true),
        checks: vec![CheckSpec {
            name: "tests".into(),
            command: vec!["sh".into(), "tests/total_test.sh".into()],
        }],
        ..RuleDocument::default()
    };
    let fingerprint = document.fingerprint();
    create!(RuleVersion {
        rule_set_id: rules.id,
        number: 1,
        document,
        fingerprint,
        status: RuleStatus::Active,
        proposed_by_id: people[0].id,
        approved_by_id: people[1].id,
        activated_at: laravel::now(),
    })
    .await?;
    let engineer = people.remove(2);
    Ok((organization, engineer))
}

async fn project(organization: &Organization, name: &str, repo: &Path, agent: &str) -> laravel::Result<Project> {
    let existing = Project::first_where(Project::organization_id.eq(organization.id) & Project::name.eq(name)).await?;
    if let Some(project) = existing {
        return Ok(project);
    }
    create!(Project {
        organization_id: organization.id,
        name: name,
        code_host: CodeHost::Local,
        repo: repo.display().to_string(),
        default_branch: "main",
        data_class: "internal",
        image: IMAGE,
        agent_command: vec!["sh".to_string(), "-c".to_string(), agent.to_string()],
    })
    .await
}
