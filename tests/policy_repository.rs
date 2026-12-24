//! Acceptance (V6): rules from a policy repository. A merged commit drafts a version for
//! each rule set whose file changed, and nothing is in force until one admin proposes the
//! draft and a second admin approves it in the console.

mod common;

use std::fs;
use std::path::PathBuf;

use app::actions::{policy_repository, tokens};
use app::models::{
    Integration, Organization, PolicyRepository, Provider, Role, RuleDocument, RuleDraft, RuleDraftStatus, RuleLevel,
    RuleSet, RuleStatus, RuleVersion, Scope, User,
};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::Value;

use common::{Scratch, git, git_output, member, unique_dir};

/// An organization with rules in force, a GitHub integration served over `file://`, and
/// a clone of its policy repository `acme/policy` to commit from.
struct Policy {
    organization: Organization,
    chief: User,
    approver: User,
    engineer: User,
    org_set: RuleSet,
    team_set: RuleSet,
    work: PathBuf,
}

impl Policy {
    async fn new(scratch: &mut Scratch) -> laravel::Result<Policy> {
        let organization = Organization::factory().create().await?;
        let chief = member(&organization, Role::ChiefEngineer).await?;
        let approver = member(&organization, Role::RuleApprover).await?;
        let engineer = member(&organization, Role::Engineer).await?;
        let host = scratch.keep(unique_dir("policy-host"));
        create!(Integration {
            organization_id: organization.id,
            provider: Provider::Github,
            settings: json!({ "url": format!("file://{}", host.display()), "api_url": common::github::API }),
            token: common::github::TOKEN,
        })
        .await?;

        let org_set = rule_set(&organization, RuleLevel::Org, None, "Organization rules").await?;
        in_force(&org_set, &chief, &approver, org_rules()).await?;
        let team_set = rule_set(&organization, RuleLevel::Team, Some("payments"), "Payments team").await?;
        in_force(&team_set, &chief, &approver, json!({ "protected": ["payments/**"] })).await?;

        let work = scratch.keep(unique_dir("policy-clone"));
        fs::create_dir_all(&work).unwrap();
        fs::write(work.join("README.md"), "Our rules for Tollgate\n").unwrap();
        git(&work, &["init", "--quiet", "--initial-branch=main"]);
        git(&work, &["add", "--all"]);
        git(&work, &["commit", "--quiet", "-m", "start"]);
        let bare = host.join("acme/policy.git");
        fs::create_dir_all(bare.parent().unwrap()).unwrap();
        git(&work, &["clone", "--quiet", "--bare", ".", bare.to_str().unwrap()]);
        git(&work, &["remote", "add", "host", bare.to_str().unwrap()]);

        Ok(Policy {
            organization,
            chief,
            approver,
            engineer,
            org_set,
            team_set,
            work,
        })
    }

    /// Writes (or, for `None`, removes) each file, commits, and pushes to the host's
    /// `branch`. Returns the commit.
    fn commit(&self, branch: &str, files: &[(&str, Option<&str>)]) -> String {
        for (path, content) in files {
            let path = self.work.join(path);
            match content {
                Some(content) => {
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(path, content).unwrap();
                }
                None => fs::remove_file(path).unwrap(),
            }
        }
        self.push(branch)
    }

    fn push(&self, branch: &str) -> String {
        git(&self.work, &["add", "--all"]);
        git(&self.work, &["commit", "--quiet", "-m", "Change the rules"]);
        git(
            &self.work,
            &["push", "--quiet", "host", &format!("HEAD:refs/heads/{branch}")],
        );
        git_output(&self.work, &["rev-parse", "HEAD"])
    }

    fn url(&self) -> String {
        format!("/organizations/{}/policy-repository", self.organization.id)
    }
}

async fn rule_set(
    organization: &Organization,
    level: RuleLevel,
    team: Option<&str>,
    name: &str,
) -> laravel::Result<RuleSet> {
    create!(RuleSet {
        organization_id: organization.id,
        level,
        team: team.map(str::to_string),
        name,
    })
    .await
}

async fn in_force(set: &RuleSet, proposer: &User, approver: &User, rules: Value) -> laravel::Result<RuleVersion> {
    let document: RuleDocument = serde_json::from_value(rules)?;
    let fingerprint = document.fingerprint();
    create!(RuleVersion {
        rule_set_id: set.id,
        number: 1,
        document,
        fingerprint,
        status: RuleStatus::Active,
        proposed_by_id: proposer.id,
        approved_by_id: approver.id,
        activated_at: laravel::now(),
    })
    .await
}

fn org_rules() -> Value {
    json!({
        "writable": ["src/**", "tests/**"],
        "protected": ["tests/**"],
        "checks": [{ "name": "tests", "command": ["cargo", "test"] }]
    })
}

/// A rule file as the console downloads it.
fn file(set: &RuleSet, rules: Value) -> String {
    serde_json::to_string_pretty(&json!({ "rule_set": set.id, "name": set.name, "rules": rules })).unwrap()
}

fn document(rules: Value) -> RuleDocument {
    serde_json::from_value(rules).unwrap()
}

async fn drafts_of(set: &RuleSet) -> laravel::Result<Vec<RuleDraft>> {
    RuleDraft::query()
        .filter(RuleDraft::rule_set_id.eq(set.id))
        .order_by(RuleDraft::id.asc())
        .get()
        .await
}

#[laravel::test(app = common::app_with_local_remotes)]
async fn a_merged_commit_drafts_rules_that_two_admins_still_put_in_force(app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let policy = Policy::new(&mut scratch).await?;
    let (_, token) = tokens::issue(&policy.chief, "ci", vec![Scope::SubmitRuns, Scope::ReadRuns], 30).await?;
    let form = [
        ("code_host", "github"),
        ("repo", "acme/policy"),
        ("branch", "main"),
        ("directory", "tollgate"),
    ];

    // Only a chief engineer, in a browser, links a policy repository.
    app.post(policy.url())
        .acting_as(&policy.engineer)
        .form(form)
        .await
        .assert_forbidden();
    app.post(policy.url())
        .acting_as(&policy.approver)
        .form(form)
        .await
        .assert_forbidden();
    app.post(policy.url()).token(&token).form(form).await.assert_forbidden();
    // A code host the organization hasn't connected, or a name that isn't one, is refused.
    for bad in [
        [
            ("code_host", "gitlab"),
            ("repo", "acme/policy"),
            ("branch", "main"),
            ("directory", "tollgate"),
        ],
        [
            ("code_host", "github"),
            ("repo", "acme"),
            ("branch", "main"),
            ("directory", "tollgate"),
        ],
        [
            ("code_host", "github"),
            ("repo", "acme/policy?ref=other"),
            ("branch", "main"),
            ("directory", "tollgate"),
        ],
        [
            ("code_host", "github"),
            ("repo", "acme/policy"),
            ("branch", "-main"),
            ("directory", "tollgate"),
        ],
        [
            ("code_host", "github"),
            ("repo", "acme/policy"),
            ("branch", "main"),
            ("directory", "../rules"),
        ],
    ] {
        let response = app.post(policy.url()).acting_as(&policy.chief).form(bad).await;
        assert!(
            response.status().is_client_error() || response.status().is_redirection(),
            "{bad:?}: {}",
            response.status()
        );
    }
    assert_eq!(PolicyRepository::query().count().await?, 0);
    app.post(policy.url())
        .acting_as(&policy.chief)
        .form(form)
        .await
        .assert_redirect();
    assert_eq!(PolicyRepository::query().count().await?, 1);

    // The organization's file says what is already in force; the team's file changes it.
    let team_rules = json!({ "protected": ["payments/**", "ledger/**"] });
    let first = policy.commit(
        "main",
        &[
            ("tollgate/org.json", Some(&file(&policy.org_set, org_rules()))),
            (
                "tollgate/payments.json",
                Some(&file(&policy.team_set, team_rules.clone())),
            ),
            ("tollgate/README.md", Some("How we change rules\n")),
        ],
    );
    // A branch under review, as an open pull request would be, is never read.
    git(&policy.work, &["checkout", "--quiet", "-b", "loosen"]);
    policy.commit(
        "loosen",
        &[("tollgate/org.json", Some(&file(&policy.org_set, json!({}))))],
    );
    git(&policy.work, &["checkout", "--quiet", "main"]);

    let versions = RuleVersion::query().count().await?;
    assert!(policy_repository::check_all().await?.is_empty());
    assert!(drafts_of(&policy.org_set).await?.is_empty());
    let drafts = drafts_of(&policy.team_set).await?;
    assert_eq!(drafts.len(), 1);
    let draft = &drafts[0];
    assert_eq!(draft.source_commit, first);
    assert_eq!(draft.path, "tollgate/payments.json");
    assert_eq!(draft.status, RuleDraftStatus::Open);
    assert_eq!(draft.document, document(team_rules.clone()));
    assert_eq!(RuleVersion::query().count().await?, versions, "a draft changes no rule");
    let linked = PolicyRepository::query().first().await?.unwrap();
    assert_eq!(linked.last_commit.as_deref(), Some(first.as_str()));
    assert!(linked.problems.is_empty(), "{:?}", linked.problems);

    // Reading the same commit again drafts nothing more, and checking now needs a chief engineer.
    app.post(format!("{}/checks", policy.url()))
        .acting_as(&policy.engineer)
        .await
        .assert_forbidden();
    app.post(format!("{}/checks", policy.url()))
        .acting_as(&policy.chief)
        .await
        .assert_redirect();
    assert_eq!(RuleDraft::query().count().await?, 1);

    // The draft shows how it differs from the version in force.
    let response = app
        .get(format!("/rule-drafts/{}", draft.id))
        .acting_as(&policy.chief)
        .await;
    response.assert_ok();
    let page = response.assert_inertia();
    assert_eq!(page.prop("draft.source_commit"), Some(&json!(first)));
    assert_eq!(page.prop("canPropose"), Some(&json!(true)));
    assert!(
        page.prop("changes")
            .and_then(Value::as_array)
            .is_some_and(|lines| lines.iter().any(|line| line.to_string().contains("ledger/**")))
    );

    // Only someone who proposes rules, in a browser, proposes a draft.
    let proposal = format!("/rule-drafts/{}/proposal", draft.id);
    app.post(&proposal).acting_as(&policy.engineer).await.assert_forbidden();
    app.post(&proposal).acting_as(&policy.approver).await.assert_forbidden();
    app.post(&proposal).token(&token).await.assert_forbidden();
    assert_eq!(RuleVersion::query().count().await?, versions);
    app.post(&proposal).acting_as(&policy.chief).await.assert_redirect();
    let proposed = RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(policy.team_set.id) & RuleVersion::status.eq(RuleStatus::Pending))
        .first()
        .await?
        .unwrap();
    assert_eq!(proposed.document, document(team_rules.clone()));
    assert_eq!(proposed.policy_commit.as_deref(), Some(first.as_str()));
    assert_eq!(proposed.proposed_by_id, policy.chief.id);
    let draft = RuleDraft::find_or_fail(draft.id).await?;
    assert_eq!(draft.status, RuleDraftStatus::Proposed);
    assert_eq!(draft.rule_version_id, Some(proposed.id));
    app.post(&proposal).acting_as(&policy.chief).await.assert_status(409);

    // Whoever proposed it can't approve it, and neither can a token; a second admin can.
    let approval = format!("/rule-versions/{}/approval", proposed.id);
    app.post(&approval).acting_as(&policy.chief).await.assert_forbidden();
    app.post(&approval).token(&token).await.assert_forbidden();
    app.post(&approval).acting_as(&policy.approver).await.assert_redirect();
    let active = RuleVersion::find_or_fail(proposed.id).await?;
    assert_eq!(active.status, RuleStatus::Active);
    assert_eq!(active.approved_by_id, Some(policy.approver.id));
    assert_eq!(active.policy_commit.as_deref(), Some(first.as_str()));

    // Files that don't parse, have a field Tollgate doesn't know, name a rule set that
    // doesn't exist or belongs to another organization, or are a link draft nothing and
    // are reported. The organization's changed file drafts a version.
    let stranger = rule_set(
        &Organization::factory().create().await?,
        RuleLevel::Org,
        None,
        "Organization rules",
    )
    .await?;
    let tighter = json!({
        "writable": ["src/**", "tests/**"],
        "protected": ["tests/**", "deploy/**"],
        "checks": [{ "name": "tests", "command": ["cargo", "test"] }]
    });
    std::os::unix::fs::symlink("../README.md", policy.work.join("tollgate/link.json")).unwrap();
    let second = policy.commit(
        "main",
        &[
            ("tollgate/org.json", Some(&file(&policy.org_set, tighter.clone()))),
            ("tollgate/broken.json", Some("{ \"rule_set\": ")),
            (
                "tollgate/unknown.json",
                Some(&file(&policy.team_set, json!({ "protect": ["tests/**"] }))),
            ),
            (
                "tollgate/ghost.json",
                Some(&json!({ "rule_set": 999_999, "name": "Ghost", "rules": {} }).to_string()),
            ),
            ("tollgate/stranger.json", Some(&file(&stranger, json!({})))),
        ],
    );
    assert!(policy_repository::check_all().await?.is_empty());
    let org_drafts = drafts_of(&policy.org_set).await?;
    assert_eq!(org_drafts.len(), 1);
    assert_eq!(org_drafts[0].source_commit, second);
    assert_eq!(org_drafts[0].document, document(tighter));
    assert_eq!(
        drafts_of(&policy.team_set).await?.len(),
        1,
        "the team's file didn't change"
    );
    assert!(drafts_of(&stranger).await?.is_empty());
    let linked = PolicyRepository::query().first().await?.unwrap();
    assert_eq!(linked.last_commit.as_deref(), Some(second.as_str()));
    let reported: Vec<&str> = linked.problems.iter().map(|problem| problem.path.as_str()).collect();
    assert_eq!(
        reported,
        [
            "tollgate/broken.json",
            "tollgate/ghost.json",
            "tollgate/link.json",
            "tollgate/stranger.json",
            "tollgate/unknown.json",
        ]
    );
    assert!(linked.problems.iter().all(|problem| !problem.reason.is_empty()));
    assert_eq!(RuleVersion::query().count().await?, versions + 1);

    // A later change to the same file replaces the draft that wasn't proposed.
    let third = policy.commit(
        "main",
        &[("tollgate/org.json", Some(&file(&policy.org_set, org_rules())))],
    );
    assert!(policy_repository::check_all().await?.is_empty());
    let org_drafts = drafts_of(&policy.org_set).await?;
    assert_eq!(
        org_drafts.iter().map(|d| d.status).collect::<Vec<_>>(),
        [RuleDraftStatus::Superseded]
    );
    assert_eq!(
        org_drafts[0].source_commit, second,
        "back to what is in force: nothing to draft"
    );
    let _ = third;

    // The rule sets page shows the repository, what it reported and what waits; each
    // rule set says whether it matches its file.
    let response = app.get("/rule-sets").acting_as(&policy.chief).await;
    response.assert_ok();
    let page = response.assert_inertia();
    assert_eq!(
        page.prop("policyRepositories.0.repository.repo"),
        Some(&json!("acme/policy"))
    );
    assert_eq!(page.prop("policyRepositories.0.canManage"), Some(&json!(true)));
    page.has_count("policyRepositories.0.repository.problems", 5);
    let response = app
        .get(format!("/rule-sets/{}", policy.team_set.id))
        .acting_as(&policy.engineer)
        .await;
    response.assert_ok();
    assert_eq!(response.assert_inertia().prop("policy.matches"), Some(&json!(true)));

    // Any version downloads as the file the repository keeps, for members only.
    let response = app
        .get(format!("/rule-versions/{}/file", active.id))
        .acting_as(&policy.engineer)
        .await;
    let downloaded: Value = serde_json::from_str(&response.assert_ok().text())?;
    assert_eq!(downloaded["rule_set"], json!(policy.team_set.id));
    assert_eq!(downloaded["name"], json!("Payments team"));
    assert_eq!(
        serde_json::from_value::<RuleDocument>(downloaded["rules"].clone())?,
        document(team_rules)
    );
    let outsider = member(&Organization::factory().create().await?, Role::ChiefEngineer).await?;
    app.get(format!("/rule-versions/{}/file", active.id))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    // Unlinking stops the reading; what was drafted and proposed stays.
    app.delete(policy.url())
        .acting_as(&policy.chief)
        .await
        .assert_redirect();
    assert_eq!(PolicyRepository::query().count().await?, 0);
    assert_eq!(RuleDraft::query().count().await?, 2);
    Ok(())
}
