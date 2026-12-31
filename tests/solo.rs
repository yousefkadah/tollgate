//! Acceptance: one person who holds every role can set Tollgate up, add their projects and
//! change their own rules without anyone else, and every change they approve themselves is
//! recorded as that. The moment someone else belongs to the organization, a rule change
//! needs two people again.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use app::actions::{journal, own_computer, projects, rules, runs};
use app::config::tollgate::Tollgate;
use app::http::handlers::setups;
use app::models::{
    AgentRun, Approval, CodeHost, Integration, Membership, Organization, OrganizationEvent, Project, Provider, Role,
    RuleDocument, RuleLevel, RuleSet, RuleStatus, RuleVersion, RunMode, RunStatus, User,
};
use laravel::model::{create, update};
use laravel::process;
use laravel::testing::prelude::*;
use laravel::url;
use serde_json::Value;

use common::{IMAGE, Scratch, demo_repo, docker_ready, member, unique_dir};

fn app_with_sso() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_SSO_AUTHORIZE_URL", "https://idp.acme.test/authorize")
        .with_env("TOLLGATE_SSO_TOKEN_URL", "https://idp.acme.test/token")
        .with_env("TOLLGATE_SSO_USERINFO_URL", "https://idp.acme.test/userinfo")
        .with_env("TOLLGATE_SSO_ORGANIZATION", "acme")
        .with_env("SSO_CLIENT_ID", "tollgate")
        .with_env("SSO_CLIENT_SECRET", "not-a-real-secret")
        .create()
}

/// Checks run in Docker, and Claude Code is a stand-in that makes the demo's fix.
fn docker_app() -> Application {
    let own = unique_dir("own");
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_CLAUDE", own.join("claude").display().to_string())
        .with_env("TOLLGATE_OWN_COMPUTER_DIR", own.join("runs").display().to_string())
        .create()
}

async fn alone(role: Role) -> laravel::Result<(Organization, User)> {
    let organization = Organization::factory().create().await?;
    let person = member(&organization, role).await?;
    Ok((organization, person))
}

async fn proposed(organization: &Organization, by: &User) -> laravel::Result<RuleVersion> {
    let set = create!(RuleSet {
        organization_id: organization.id,
        level: RuleLevel::Org,
        name: "Organization rules",
    })
    .await?;
    again(&set, by).await
}

async fn again(set: &RuleSet, by: &User) -> laravel::Result<RuleVersion> {
    let document = RuleDocument {
        protected: vec!["tests/**".into()],
        ..RuleDocument::default()
    };
    rules::propose(set, by, document, false).await
}

async fn reloaded(version: &RuleVersion) -> laravel::Result<RuleVersion> {
    RuleVersion::find_or_fail(version.id).await
}

/// The last thing the organization's own journal says of `kind`.
async fn journaled(organization_id: u64, kind: &str) -> laravel::Result<Value> {
    let event = OrganizationEvent::query()
        .filter(OrganizationEvent::organization_id.eq(organization_id) & OrganizationEvent::kind.eq(kind))
        .order_by(OrganizationEvent::seq.desc())
        .first()
        .await?
        .unwrap();
    Ok(serde_json::from_str(&event.payload)?)
}

#[laravel::test(app = common::app)]
async fn someone_alone_approves_their_own_rule_change_and_it_says_so(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone(Role::ChiefEngineer).await?;
    let version = proposed(&organization, &person).await?;

    let page = app
        .get(format!("/rule-versions/{}", version.id))
        .acting_as(&person)
        .await;
    page.assert_ok()
        .assert_inertia()
        .equals("canApprove", true)
        .equals("alone", true);

    app.post(format!("/rule-versions/{}/approval", version.id))
        .acting_as(&person)
        .await
        .assert_redirect();
    let version = reloaded(&version).await?;
    assert_eq!(version.status, RuleStatus::Active);
    assert_eq!(version.approved_by_id, Some(person.id));
    assert!(version.self_approved);

    let record = journaled(organization.id, "rule_version.approved").await?;
    assert_eq!(record["self_approved"], json!(true));
    assert_eq!(record["by"]["id"], json!(person.id));
    journal::verify_organization(organization.id).await?;

    let page = app
        .get(format!("/rule-versions/{}", version.id))
        .acting_as(&person)
        .await;
    page.assert_inertia()
        .equals("approval.by", person.name.clone())
        .equals("approval.self_approved", true);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn two_people_are_needed_again_as_soon_as_someone_joins(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone(Role::ChiefEngineer).await?;
    // Proposed while alone, but approved only after someone joined, whatever their role.
    let version = proposed(&organization, &person).await?;
    member(&organization, Role::Viewer).await?;

    app.get(format!("/rule-versions/{}", version.id))
        .acting_as(&person)
        .await
        .assert_inertia()
        .equals("canApprove", false)
        .equals("alone", false);
    app.post(format!("/rule-versions/{}/approval", version.id))
        .acting_as(&person)
        .await
        .assert_forbidden();
    assert!(rules::activate(reloaded(&version).await?, &person).await.is_err());
    assert_eq!(reloaded(&version).await?.status, RuleStatus::Pending);

    let approver = member(&organization, Role::RuleApprover).await?;
    app.post(format!("/rule-versions/{}/approval", version.id))
        .acting_as(&approver)
        .await
        .assert_redirect();
    let version = reloaded(&version).await?;
    assert_eq!(version.status, RuleStatus::Active);
    assert!(!version.self_approved);
    let record = journaled(organization.id, "rule_version.approved").await?;
    assert_eq!(record["self_approved"], json!(false));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn the_database_keeps_the_mark_of_a_self_approval_true(_app: Application) -> laravel::Result<()> {
    let (organization, person) = alone(Role::ChiefEngineer).await?;
    let other = member(&organization, Role::RuleApprover).await?;
    let version = proposed(&organization, &person).await?;

    // An own approval not marked as one, and another's marked as one.
    let mut unmarked = reloaded(&version).await?;
    assert!(
        update!(unmarked {
            approved_by_id: person.id
        })
        .await
        .is_err()
    );
    let mut mismarked = reloaded(&version).await?;
    let refused = update!(mismarked {
        approved_by_id: other.id,
        self_approved: true,
    })
    .await;
    assert!(refused.is_err());
    Ok(())
}

#[laravel::test(app = common::app)]
async fn being_alone_grants_no_role(app: Application) -> laravel::Result<()> {
    let (organization, engineer) = alone(Role::Engineer).await?;
    let version = proposed(&organization, &engineer).await?;
    app.post(format!("/rule-versions/{}/approval", version.id))
        .acting_as(&engineer)
        .await
        .assert_forbidden();
    app.get(format!("/organizations/{}/projects/create", organization.id))
        .acting_as(&engineer)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = app_with_sso)]
async fn one_member_left_behind_single_sign_on_is_not_one_person(app: Application) -> laravel::Result<()> {
    let organization = create!(Organization {
        name: "Acme",
        slug: "acme",
    })
    .await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let version = proposed(&organization, &chief).await?;
    app.post(format!("/rule-versions/{}/approval", version.id))
        .acting_as(&chief)
        .await
        .assert_forbidden();
    app.get(format!("/organizations/{}/projects/create", organization.id))
        .acting_as(&chief)
        .await
        .assert_forbidden();

    // Another organization on the same Tollgate that nobody joins that way.
    let (own, person) = alone(Role::ChiefEngineer).await?;
    let version = proposed(&own, &person).await?;
    app.post(format!("/rule-versions/{}/approval", version.id))
        .acting_as(&person)
        .await
        .assert_redirect();
    Ok(())
}

fn details() -> Vec<(&'static str, &'static str)> {
    vec![
        ("name", "Sam Solo"),
        ("email", "Sam@Example.com"),
        ("password", "correct horse battery"),
        ("password_confirmation", "correct horse battery"),
        ("organization", "Sam's projects"),
        ("own_computer", "1"),
    ]
}

/// The link `tollgate:setup` prints, from the path on.
fn link() -> laravel::Result<String> {
    let link = url::temporary_signed_route(setups::create, 60.minutes(), ())?;
    Ok(link[link.find("/setup").unwrap()..].to_string())
}

#[laravel::test(app = common::app)]
async fn one_person_sets_tollgate_up_with_the_link_from_their_terminal(app: Application) -> laravel::Result<()> {
    app.get("/login").await.assert_inertia().equals("fresh", true);
    app.command("tollgate:setup")
        .await
        .assert_successful()
        .assert_output_contains("/setup?");

    let link = link()?;
    app.get(&link)
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/Setup");
    let response = app.post(&link).form(details()).await;
    let organization = Organization::query().first().await?.unwrap();
    response.assert_redirect_to(format!("/organizations/{}/projects/create", organization.id));

    let person = User::query().first().await?.unwrap();
    assert_eq!(person.email, "sam@example.com");
    app.get("/runs").acting_as(&person).await.assert_ok();
    assert_eq!(
        Membership::role_of(organization.id, person.id).await?,
        Some(Role::ChiefEngineer)
    );
    assert_eq!(organization.name, "Sam's projects");

    // Rules to start from, in force and marked as their own.
    let version = RuleVersion::query().first().await?.unwrap();
    assert_eq!(version.status, RuleStatus::Active);
    assert!(version.self_approved);
    assert_eq!(version.document.requester_may_approve, Some(true));
    assert_eq!(version.document.own_computer, Some(true));
    journal::verify_organization(organization.id).await?;

    // The password works, and the link doesn't any more.
    app.post("/login")
        .form([("email", "sam@example.com"), ("password", "correct horse battery")])
        .await
        .assert_authenticated_as(&person);
    app.get("/login").await.assert_inertia().equals("fresh", false);
    app.get(&link).await.assert_redirect_to("/login");
    app.post(&link).form(details()).await.assert_redirect_to("/login");
    assert_eq!(User::query().count().await?, 1);
    app.command("tollgate:setup")
        .await
        .assert_successful()
        .assert_output_missing("/setup?")
        .assert_error_output_contains("already has an account");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn nobody_sets_tollgate_up_without_the_link(app: Application) -> laravel::Result<()> {
    app.get("/setup").await.assert_forbidden();
    app.post("/setup").form(details()).await.assert_forbidden();
    let link = link()?;
    app.post(link.replace("signature=", "signature=0"))
        .form(details())
        .await
        .assert_forbidden();

    // A slip in the form sets nothing up.
    let mut slip = details();
    slip[3].1 = "correct horse batter";
    app.post(&link)
        .from(&link)
        .form(slip)
        .await
        .assert_redirect_back_with_errors(&["password"]);
    assert_eq!(User::query().count().await?, 0);
    assert_eq!(Organization::query().count().await?, 0);
    Ok(())
}

const NODE: &str = "node:24-bookworm-slim";

fn digest(c: &str) -> String {
    format!("sha256:{}", c.repeat(64))
}

fn a_project(folder: &str) -> Vec<(&str, &str)> {
    vec![
        ("host", "local"),
        ("repo", folder),
        ("name", "adder"),
        ("branch", "main"),
        ("check", "grep -q 'a + b' src/lib.rs"),
        ("protected", "tests/**\n.github/**\n"),
        ("image", NODE),
    ]
}

#[laravel::test(app = common::app)]
async fn a_folder_becomes_a_project_with_its_own_rules(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (organization, person) = alone(Role::ChiefEngineer).await?;
    let repo = demo_repo(&mut scratch);
    fs::write(repo.join("package.json"), "{}").unwrap();
    common::git(&repo, &["add", "--all"]);
    common::git(&repo, &["commit", "--quiet", "-m", "node"]);
    let folder = fs::canonicalize(&repo)?.display().to_string();

    // Looking at the folder fills the form in, and says how to build an image that has the
    // project's packages, which the sandbox can't fetch.
    let image = format!("{}-checks", repo.file_name().unwrap().to_str().unwrap().slug());
    let page = app
        .get(format!(
            "/organizations/{}/projects/create?folder={}/src",
            organization.id,
            repo.display()
        ))
        .acting_as(&person)
        .await;
    page.assert_ok()
        .assert_inertia()
        .component("Projects/Create")
        .equals("found.repo", folder.clone())
        .equals("found.branch", "main")
        .equals("found.stack", "node")
        .equals("found.check", "npm test")
        .equals("found.image", NODE)
        .equals("found.build.image", image.clone())
        .equals(
            "found.build.command",
            format!(
                "docker build -t {image} -f - {folder} <<'EOF'\nFROM {NODE}\nWORKDIR /\nCOPY package.json ./\n\
                 RUN npm install\nEOF"
            ),
        )
        .equals("found.protected", json!([".github/**", "tests/**"]));

    let docker = process::fake()
        .with(
            "docker image inspect *",
            process::result().error_output("No such image").exit_code(1),
        )
        .with(
            "docker buildx imagetools inspect *",
            format!("Name:      docker.io/library/{NODE}\nDigest:    {}\n", digest("a")),
        )
        .prevent_stray_processes();
    let response = app
        .post(format!("/organizations/{}/projects", organization.id))
        .acting_as(&person)
        .form(a_project(&folder))
        .await;
    // From the second on, there is another project to link it to.
    let mut second = a_project(&folder);
    second[2] = ("name", "second");
    app.post(format!("/organizations/{}/projects", organization.id))
        .acting_as(&person)
        .form(second)
        .await
        .assert_redirect_to("/projects");
    drop(docker);
    let project = Project::query().order_by(Project::id.asc()).first().await?.unwrap();
    response.assert_redirect_to(format!("/runs/create?project_id={}", project.id));
    assert_eq!(project.repo, folder);
    assert_eq!(project.code_host, CodeHost::Local);
    assert_eq!(project.image, format!("{NODE}@{}", digest("a")));

    // Its own rule set, in force: the check, and what no agent may touch.
    let set = RuleSet::first_where(RuleSet::project_id.eq(project.id)).await?.unwrap();
    assert_eq!(set.level, RuleLevel::Repo);
    let in_force = rules::combine(&rules::in_force(&project).await?)?;
    assert!(!in_force.checks.is_empty());
    let version = RuleVersion::first_where(RuleVersion::rule_set_id.eq(set.id))
        .await?
        .unwrap();
    assert!(version.self_approved);
    assert_eq!(version.document.protected, ["tests/**", ".github/**"]);
    assert_eq!(
        version.document.checks[0].command,
        ["sh", "-c", "grep -q 'a + b' src/lib.rs"]
    );
    let record = journaled(organization.id, "project.added").await?;
    assert_eq!(record["project"]["image"], json!(project.image));
    assert_eq!(record["by"]["id"], json!(person.id));
    journal::verify_organization(organization.id).await?;
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_slip_is_explained_beside_its_field_and_adds_nothing(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (organization, person) = alone(Role::ChiefEngineer).await?;
    let repo = demo_repo(&mut scratch);
    let folder = repo.display().to_string();
    let plain = scratch.keep(unique_dir("plain"));
    fs::create_dir_all(&plain).unwrap();

    let page = app
        .get(format!(
            "/organizations/{}/projects/create?folder={}",
            organization.id,
            plain.display()
        ))
        .acting_as(&person)
        .await;
    let problem = page.assert_ok().assert_inertia().prop("unread").cloned().unwrap();
    assert!(problem.as_str().unwrap().contains("Git"), "{problem}");

    let _docker = process::fake()
        .with(
            "docker *",
            process::result().error_output("no such manifest").exit_code(1),
        )
        .prevent_stray_processes();
    let pinned = IMAGE;
    let elsewhere = plain.display().to_string();
    for (field, name, value) in [
        ("image", "image", NODE),
        ("image", "image", "--privileged@sha256:0"),
        ("image", "image", "node@sha256:abc"),
        ("repo", "repo", elsewhere.as_str()),
        ("repo", "repo", "/nowhere/at/all"),
        ("branch", "branch", "no-such-branch"),
        ("branch", "branch", "--upload-pack=x"),
        ("check", "check", "   "),
        ("protected", "protected", "../outside/**"),
    ] {
        let mut form = a_project(&folder);
        for (key, given) in &mut form {
            if *key == "image" {
                *given = pinned;
            }
            if *key == name {
                *given = value;
            }
        }
        let page = format!("/organizations/{}/projects/create", organization.id);
        app.post(format!("/organizations/{}/projects", organization.id))
            .from(&page)
            .acting_as(&person)
            .form(form)
            .await
            .assert_redirect_back_with_errors(&[field]);
    }
    assert_eq!(Project::query().count().await?, 0);
    assert_eq!(RuleSet::query().count().await?, 0);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_image_built_here_is_pinned_without_asking_a_registry(_app: Application) -> laravel::Result<()> {
    let docker = process::fake()
        .with(
            "docker image inspect *",
            format!("[\"other@{}\",\"my-checks@{}\"]\n", digest("b"), digest("c")),
        )
        .prevent_stray_processes();
    assert_eq!(
        projects::pin("my-checks:latest").await?,
        Ok(format!("my-checks:latest@{}", digest("c")))
    );
    docker.assert_not_ran("docker buildx *");
    // Already pinned: nothing to look up.
    assert_eq!(projects::pin(IMAGE).await?, Ok(IMAGE.to_string()));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn only_someone_alone_adds_projects_from_the_console(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let (organization, person) = alone(Role::ChiefEngineer).await?;
    let repo = demo_repo(&mut scratch);
    let folder = repo.display().to_string();
    let form = || {
        let mut form = a_project(&folder);
        form[6].1 = IMAGE;
        form
    };
    let page = format!("/organizations/{}/projects/create", organization.id);
    let store = format!("/organizations/{}/projects", organization.id);

    // Someone else has an account on this Tollgate: its folders may be theirs.
    let (elsewhere, stranger) = alone(Role::ChiefEngineer).await?;
    app.get(&page)
        .acting_as(&person)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("folders", false);
    let looked = app.get(format!("{page}?folder={folder}")).acting_as(&person).await;
    assert_eq!(looked.assert_inertia().prop("found"), Some(&Value::Null));
    app.post(&store)
        .acting_as(&person)
        .form(form())
        .await
        .assert_forbidden();

    // A code host they connected is still theirs to use; one they didn't is not there.
    let mut hosted = form();
    hosted[0].1 = "github";
    hosted[1].1 = "sam/adder";
    app.post(&store)
        .from(&page)
        .acting_as(&person)
        .form(hosted.clone())
        .await
        .assert_redirect_back_with_errors(&["host"]);
    create!(Integration {
        organization_id: organization.id,
        provider: Provider::Github,
        settings: json!({}),
        token: "not-a-real-token".to_string(),
    })
    .await?;
    app.post(&store).acting_as(&person).form(hosted).await.assert_redirect();
    assert_eq!(Project::query().count().await?, 1);

    // Nobody adds one to an organization that isn't theirs, and nobody at all does from
    // the console once someone else belongs to it.
    app.post(format!("/organizations/{}/projects", elsewhere.id))
        .acting_as(&person)
        .form(form())
        .await
        .assert_not_found();
    create!(Membership {
        organization_id: organization.id,
        user_id: stranger.id,
        role: Role::Viewer,
    })
    .await?;
    app.get(&page).acting_as(&person).await.assert_forbidden();
    app.post(&store)
        .acting_as(&person)
        .form(form())
        .await
        .assert_forbidden();
    assert_eq!(Project::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_api_token_does_none_of_this(app: Application) -> laravel::Result<()> {
    let (organization, person) = alone(Role::ChiefEngineer).await?;
    let version = proposed(&organization, &person).await?;
    let (_, token) = app::actions::tokens::issue(&person, "cli", vec![app::models::Scope::SubmitRuns], 30).await?;
    for path in [
        format!("/rule-versions/{}/approval", version.id),
        format!("/organizations/{}/projects", organization.id),
    ] {
        app.post(path)
            .header("authorization", format!("Bearer {token}"))
            .acting_as(&person)
            .await
            .assert_forbidden();
    }
    assert_eq!(reloaded(&version).await?.status, RuleStatus::Pending);
    Ok(())
}

/// Puts a stand-in for Claude Code where the app looks for it.
fn claude(scratch: &mut Scratch) {
    let program = PathBuf::from(laravel::config().section::<Tollgate>().claude.clone());
    let folder = scratch.keep(program.parent().unwrap().to_path_buf());
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        &program,
        "#!/bin/sh\n[ \"$1\" = --version ] && { echo '2.1.353 (Claude Code)'; exit 0; }\n\
         printf 'pub fn add(a: i32, b: i32) -> i32 { a + b }\\n' > src/lib.rs\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
}

fn branches(repo: &Path) -> String {
    common::git_output(repo, &["branch", "--list", "--all"])
}

#[laravel::test(app = docker_app)]
async fn one_person_goes_from_nothing_to_a_delivered_change(app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    claude(&mut scratch);
    let repo = demo_repo(&mut scratch);
    let folder = repo.display().to_string();

    app.post(&link()?).form(details()).await.assert_redirect();
    let person = User::query().first().await?.unwrap();
    let organization = Organization::query().first().await?.unwrap();
    let mut form = a_project(&folder);
    form[6].1 = IMAGE;
    app.post(format!("/organizations/{}/projects", organization.id))
        .acting_as(&person)
        .form(form)
        .await
        .assert_redirect();

    let project = Project::query().order_by(Project::id.asc()).first().await?.unwrap();
    app.post("/runs")
        .acting_as(&person)
        .form([
            ("project_id", project.id.to_string().as_str()),
            ("ticket", "Fix add"),
            ("mode", "build"),
            ("agent", "claude-code-local"),
        ])
        .await
        .assert_redirect();
    let run = AgentRun::query().first().await?.unwrap();
    app.command("tollgate:claude").await.assert_successful();

    let run = AgentRun::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::AwaitingApproval, "{:?}", run.failure);
    let code = runs::confirmation_code(&run).await?;
    app.post(format!("/runs/{}/approval", run.id))
        .acting_as(&person)
        .form([("code", code.as_str())])
        .await
        .assert_redirect();
    let run = common::after_delivery(&run).await?;
    assert_eq!(run.status, RunStatus::Delivered, "{:?}", run.failure);
    assert!(own_computer::waiting().await?.is_empty());

    // Tollgate leaves the repository alone, and gives its owner the command that puts the
    // approved change on a branch there.
    assert_eq!(branches(&repo), "* main");
    let page = app.get(format!("/runs/{}", run.id)).acting_as(&person).await;
    let home = page.assert_inertia().load_deferred_props().await;
    let command = home.prop("home.next.command").cloned().unwrap();
    // Nothing tells Tollgate about a merge here, so the run ends with the delivery.
    let steps = page.assert_inertia().prop("steps").cloned().unwrap();
    let last = steps.as_array().unwrap().last().unwrap();
    assert_eq!((&last["key"], &last["state"]), (&json!("delivered"), &json!("done")));
    let taken = std::process::Command::new("sh")
        .args(["-c", command.as_str().unwrap()])
        .output()?;
    assert!(taken.status.success(), "{}", String::from_utf8_lossy(&taken.stderr));
    assert!(branches(&repo).contains(&format!("* tollgate/run-{}", run.id)));
    assert_eq!(
        common::git_output(&repo, &["diff", "--cached", "--name-only"]),
        "src/lib.rs"
    );
    assert!(fs::read_to_string(repo.join("src/lib.rs")).unwrap().contains("a + b"));

    // It names folders on this computer, so nobody else who may see the run sees it.
    let viewer = member(&organization, Role::Viewer).await?;
    let page = app.get(format!("/runs/{}", run.id)).acting_as(&viewer).await;
    let home = page.assert_inertia().load_deferred_props().await;
    assert_eq!(home.prop("home.next"), Some(&Value::Null));
    Ok(())
}

// Where the disk ignores letter case, as on macOS, Git takes a file's new name for one that is
// already there. The command has to work there too.
#[laravel::test(app = common::app)]
async fn the_command_takes_home_files_that_only_changed_their_name(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let organization = Organization::factory().create().await?;
    let repo = demo_repo(&mut scratch);
    for folder in ["Docs/deep", "src/parts"] {
        fs::create_dir_all(repo.join(folder)).unwrap();
    }
    for file in ["Docs/b.md", "Docs/deep/a.md", "src/It's [Old].rs", "src/parts/one.rs"] {
        fs::write(repo.join(file), format!("{file}\n")).unwrap();
    }
    common::git(&repo, &["add", "--all"]);
    common::git(&repo, &["commit", "--quiet", "-m", "more"]);
    let project = common::project(&organization, &repo, &["true"]).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    let version = common::active_rules(&organization, common::org_rules()).await?;
    let run = create!(AgentRun {
        project_id: project.id,
        requested_by_id: engineer.id,
        ticket: "Tidy the names",
        mode: RunMode::Build,
        status: RunStatus::Queued,
        rule_version_ids: vec![version.id],
        agent: "command",
        base_ref: "main",
    })
    .await?;
    let run = common::verify_work(run.id, |tree| {
        fs::rename(tree.join("Docs"), tree.join("docs")).unwrap();
        fs::rename(tree.join("src/It's [Old].rs"), tree.join("src/it's [old].rs")).unwrap();
        fs::remove_dir_all(tree.join("src/parts")).unwrap();
        fs::write(tree.join("src/parts"), "one file now\n").unwrap();
    })
    .await?;
    let approval = create!(Approval {
        agent_run_id: run.id,
        approver_id: engineer.id,
        candidate_hash: runs::propose_candidate(run.id).await?,
        created_at: laravel::now(),
    })
    .await?;
    assert!(runs::deliver(run.id, approval.id).await?);

    let run = AgentRun::find_or_fail(run.id).await?;
    let page = app.get(format!("/runs/{}", run.id)).acting_as(&engineer).await;
    let page = page.assert_inertia();
    let home = page.load_deferred_props().await;
    let command = home
        .prop("home.next.command")
        .and_then(Value::as_str)
        .unwrap()
        .to_string();
    let taken = std::process::Command::new("sh").args(["-c", &command]).output()?;
    assert!(
        taken.status.success(),
        "{command}: {}",
        String::from_utf8_lossy(&taken.stderr)
    );
    let files = ".github/CODEOWNERS\nREADME.md\ndocs/b.md\ndocs/deep/a.md\nsrc/it's [old].rs\nsrc/lib.rs\nsrc/parts\ntests/add.rs";
    assert_eq!(common::git_output(&repo, &["ls-files"]), files);
    assert_eq!(common::git_output(&repo, &["ls-files", "--others", "--modified"]), "");
    let home = page.load_deferred_props().await;
    assert_eq!(home.prop("home.steps.0.state"), Some(&json!("done")));
    assert_eq!(home.prop("home.unlike"), Some(&json!([])));
    let names = |folder: &str| {
        let mut names: Vec<_> = fs::read_dir(repo.join(folder))
            .unwrap()
            .map(|item| item.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names("src"), ["it's [old].rs", "lib.rs", "parts"]);
    assert!(names("").contains(&"docs".to_string()));
    Ok(())
}
