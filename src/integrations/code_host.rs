//! Reading from and delivering to GitHub, GitLab, Azure DevOps and Bitbucket.
//!
//! Delivery never pushes the agent's Git history. It writes the approved file contents
//! through the host's API as one new commit on a new branch, then checks with the host
//! that the commit differs from the base by exactly the approved paths, each with exactly
//! the approved bytes (by Git blob ID), before opening a pull or merge request.

pub mod answers;
mod azure_devops;
mod bitbucket;
pub mod browse;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use tollgate_core::hash::git_blob_id;
use tollgate_core::request::Standing;

use super::{BranchRules, Connection, DeliveryRecord, Outcome, OutcomeState, expect_success};
use crate::models::{Project, Provider};
use crate::support::artifacts::{StoredChange, StoredChangeKind};

/// The full commit ID that `reference` (a branch, tag or commit) names on the host.
pub async fn resolve(connection: &Connection, project: &Project, reference: &str) -> laravel::Result<String> {
    let commit = match connection.provider {
        Provider::Github => {
            let (owner, name) = owner_and_name(project)?;
            let response = connection
                .api()
                .get("/repos/{owner}/{repo}/commits/{ref}")
                .url_parameters([("owner", owner), ("repo", name), ("ref", reference)])
                .await?;
            let commit: Value = expect_success(response, connection.provider, "find that branch or commit")?.json()?;
            commit["sha"].as_str().unwrap_or_default().to_string()
        }
        Provider::Gitlab => {
            let response = connection
                .api()
                .get("/projects/{project}/repository/commits/{ref}")
                .url_parameters([("project", project.repo.as_str()), ("ref", reference)])
                .await?;
            let commit: Value = expect_success(response, connection.provider, "find that branch or commit")?.json()?;
            commit["id"].as_str().unwrap_or_default().to_string()
        }
        Provider::AzureDevops => azure_devops::resolve(connection, project, reference).await?,
        Provider::Bitbucket => bitbucket::resolve(connection, project, reference).await?,
        _ => return Err(laravel::Error::msg("not a code host")),
    };
    if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(laravel::Error::msg(format!(
            "{} returned no commit for `{reference}`",
            connection.provider.label()
        )));
    }
    Ok(commit.to_ascii_lowercase())
}

/// The clone URL for a project.
pub fn remote_url(connection: &Connection, project: &Project) -> String {
    repository_url(connection, &project.repo)
}

/// The clone URL for the repository the code host names `repo`, such as `acme/policy`.
pub fn repository_url(connection: &Connection, repo: &str) -> String {
    match connection.provider {
        Provider::AzureDevops => azure_devops::remote_url(connection, repo),
        _ => format!("{}/{repo}.git", connection.web_url),
    }
}

/// Whether GitHub refused because the owner's plan doesn't have the feature, which only its
/// message tells apart from a missing permission.
fn not_on_this_plan(body: &Value) -> bool {
    body["message"]
        .as_str()
        .is_some_and(|message| message.starts_with("Upgrade to GitHub "))
}

/// What the target branch requires before merging. Unreadable rules are reported, not
/// fatal: the host enforces them on the pull request either way.
pub async fn branch_rules(connection: &Connection, project: &Project) -> laravel::Result<BranchRules> {
    let branch = project.default_branch.clone();
    let mut rules = BranchRules {
        branch: branch.clone(),
        ..BranchRules::default()
    };
    match connection.provider {
        Provider::Github => {
            let (owner, name) = owner_and_name(project)?;
            let response = connection
                .api()
                .get("/repos/{owner}/{repo}/rules/branches/{branch}")
                .url_parameters([("owner", owner), ("repo", name), ("branch", branch.as_str())])
                .await?;
            if !response.successful() {
                let status = response.status().as_u16();
                // Nothing is hidden here: such a repository can't have any rules.
                rules.readable = status == 403 && not_on_this_plan(&response.json().unwrap_or_default());
                rules.note = Some(if rules.readable {
                    "GitHub has branch rules for private repositories only on a paid plan".to_string()
                } else {
                    format!("GitHub returned HTTP {status}")
                });
                return Ok(rules);
            }
            rules.readable = true;
            let list: Vec<Value> = response.json()?;
            for rule in &list {
                match rule["type"].as_str() {
                    Some("pull_request") => {
                        let parameters = &rule["parameters"];
                        let count = parameters["required_approving_review_count"].as_u64();
                        rules.required_approvals = rules.required_approvals.max(count);
                        rules.code_owner_review |= parameters["require_code_owner_review"].as_bool().unwrap_or(false);
                    }
                    Some("required_status_checks") => {
                        for check in rule["parameters"]["required_status_checks"]
                            .as_array()
                            .into_iter()
                            .flatten()
                        {
                            if let Some(context) = check["context"].as_str()
                                && !rules.required_checks.iter().any(|c| c == context)
                            {
                                rules.required_checks.push(context.to_string());
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        Provider::Gitlab => {
            let response = connection
                .api()
                .get("/projects/{project}/protected_branches/{branch}")
                .url_parameters([("project", project.repo.as_str()), ("branch", branch.as_str())])
                .await?;
            if !response.successful() {
                rules.note = Some(format!("GitLab returned HTTP {}", response.status().as_u16()));
                return Ok(rules);
            }
            rules.readable = true;
            let protected: Value = response.json()?;
            rules.code_owner_review = protected["code_owner_approval_required"].as_bool().unwrap_or(false);
        }
        Provider::AzureDevops => azure_devops::branch_rules(connection, project, &mut rules).await?,
        Provider::Bitbucket => bitbucket::branch_rules(connection, project, &mut rules).await?,
        _ => {}
    }
    Ok(rules)
}

/// One file of the approved change, read from the patched copy of the seal.
struct Upload {
    path: String,
    content: Option<Vec<u8>>,
    executable: bool,
    /// The file was executable before the change.
    was_executable: bool,
    blob: Option<String>,
    kind: StoredChangeKind,
}

/// The files to send for `changes`, the deleted ones first: GitLab carries out a commit's
/// actions one by one, and a file can take the place of a folder.
fn uploads(changes: &[StoredChange], patched: &Path) -> laravel::Result<Vec<Upload>> {
    let mut uploads = changes
        .iter()
        .map(|change| {
            let content = match change.kind {
                StoredChangeKind::Deleted => None,
                _ => {
                    let entry = change
                        .after
                        .as_ref()
                        .ok_or_else(|| laravel::Error::msg("a change has no content"))?;
                    if entry.kind == "link" {
                        return Err(laravel::Error::msg(format!(
                            "{} is a symlink; Tollgate does not deliver symlinks",
                            change.path
                        )));
                    }
                    Some(fs::read(patched.join(&change.path))?)
                }
            };
            Ok(Upload {
                blob: content.as_deref().map(git_blob_id),
                executable: change.after.as_ref().is_some_and(|entry| entry.kind == "exec"),
                was_executable: change.before.as_ref().is_some_and(|entry| entry.kind == "exec"),
                path: change.path.clone(),
                content,
                kind: change.kind,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    uploads.sort_by_key(|upload| upload.content.is_some());
    Ok(uploads)
}

/// What has to change for a branch that holds `delivered` to hold `approved` instead, both
/// changes to the same source. A file only the earlier one touched goes back to what it was,
/// which the approved tree has.
fn difference(delivered: &[StoredChange], approved: &[StoredChange]) -> Vec<StoredChange> {
    let by_path = |changes: &[StoredChange]| -> BTreeMap<String, StoredChange> {
        changes
            .iter()
            .map(|change| (change.path.clone(), change.clone()))
            .collect()
    };
    let (delivered, approved) = (by_path(delivered), by_path(approved));
    let paths: BTreeSet<&String> = delivered.keys().chain(approved.keys()).collect();
    paths
        .into_iter()
        .filter_map(|path| {
            let (was, will) = (delivered.get(path), approved.get(path));
            let before = was.map_or_else(|| will.and_then(|c| c.before.clone()), |c| c.after.clone());
            let after = will.map_or_else(|| was.and_then(|c| c.before.clone()), |c| c.after.clone());
            let kind = match (&before, &after) {
                (before, after) if before == after => return None,
                (None, _) => StoredChangeKind::Added,
                (_, None) => StoredChangeKind::Deleted,
                _ => StoredChangeKind::Modified,
            };
            Some(StoredChange {
                path: path.clone(),
                kind,
                before,
                after,
            })
        })
        .collect()
}

/// The request a delivery opens.
#[derive(Clone, Copy)]
pub struct Proposal<'a> {
    pub run_id: u64,
    /// The commit the change is made on: the run's base, or what an open request holds.
    pub base_commit: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    /// Whether the request opens ready for review, not as a draft.
    pub ready: bool,
    /// The open request the change goes to, instead of opening one.
    pub onto: Option<&'a DeliveryRecord>,
}

/// An earlier delivery of the same change, still open, that an approved one replaces.
pub struct Earlier<'a> {
    pub delivery: &'a DeliveryRecord,
    pub changes: &'a [StoredChange],
}

/// Adds one commit to the request `earlier` opened, after which its branch holds exactly the
/// approved change. Refused once the request ended or holds commits Tollgate didn't deliver.
/// The commit is checked against the one before it, which was checked the same way.
pub async fn update(
    connection: &Connection,
    project: &Project,
    proposal: &Proposal<'_>,
    earlier: &Earlier<'_>,
    changes: &[StoredChange],
    patched: &Path,
) -> laravel::Result<DeliveryRecord> {
    let delivery = earlier.delivery;
    let request = Box::pin(state(connection, project, delivery)).await?;
    if request.ended.is_some() {
        return Err(laravel::Error::msg(format!(
            "the pull request was merged or closed meanwhile: {}",
            delivery.url
        )));
    }
    if !request.is_at(&delivery.commit) {
        return Err(laravel::Error::msg(format!(
            "someone added commits to the pull request, which this change would write over: {}",
            delivery.url
        )));
    }
    let changes = difference(earlier.changes, changes);
    if changes.is_empty() {
        return Ok(delivery.clone());
    }
    let proposal = Proposal {
        base_commit: &delivery.commit,
        onto: Some(delivery),
        ..*proposal
    };
    Box::pin(deliver(connection, project, &proposal, &changes, patched)).await
}

/// Commits the approved change to a new branch, checks the host stored exactly it, and
/// opens a pull request (GitHub, Azure DevOps, Bitbucket) or merge request (GitLab).
pub async fn deliver(
    connection: &Connection,
    project: &Project,
    proposal: &Proposal<'_>,
    changes: &[StoredChange],
    patched: &Path,
) -> laravel::Result<DeliveryRecord> {
    let uploads = uploads(changes, patched)?;
    let branch = match connection.provider {
        _ if proposal.onto.is_some() => proposal.onto.map(|onto| onto.branch.clone()).unwrap_or_default(),
        Provider::Bitbucket => bitbucket::branch(proposal.run_id),
        _ => format!("tollgate/run-{}", proposal.run_id),
    };
    match connection.provider {
        Provider::Github => deliver_to_github(connection, project, proposal, &uploads, &branch).await,
        Provider::Gitlab => deliver_to_gitlab(connection, project, proposal, &uploads, &branch).await,
        Provider::AzureDevops => azure_devops::deliver(connection, project, proposal, &uploads, &branch).await,
        Provider::Bitbucket => bitbucket::deliver(connection, project, proposal, &uploads, &branch).await,
        _ => Err(laravel::Error::msg("not a code host")),
    }
}

async fn deliver_to_github(
    connection: &Connection,
    project: &Project,
    proposal: &Proposal<'_>,
    uploads: &[Upload],
    branch: &str,
) -> laravel::Result<DeliveryRecord> {
    let (owner, name) = owner_and_name(project)?;
    let repo = [("owner", owner), ("repo", name)];
    let api = connection.api();
    let provider = connection.provider;

    let mut tree = Vec::new();
    for upload in uploads {
        let mode = if upload.executable { "100755" } else { "100644" };
        match (&upload.content, &upload.blob) {
            (Some(content), Some(expected)) => {
                let response = api
                    .post("/repos/{owner}/{repo}/git/blobs")
                    .url_parameters(repo)
                    .json(json!({ "content": STANDARD.encode(content), "encoding": "base64" }))
                    .await?;
                let blob: Value = expect_success(response, provider, "store a file")?.json()?;
                if blob["sha"].as_str() != Some(expected.as_str()) {
                    return Err(stored_wrong_bytes(provider, &upload.path));
                }
                tree.push(json!({ "path": upload.path, "mode": mode, "type": "blob", "sha": expected }));
            }
            _ => tree.push(json!({ "path": upload.path, "mode": "100644", "type": "blob", "sha": Value::Null })),
        }
    }

    let response = api
        .get("/repos/{owner}/{repo}/git/commits/{sha}")
        .url_parameters([("owner", owner), ("repo", name), ("sha", proposal.base_commit)])
        .await?;
    let base: Value = expect_success(response, provider, "show the base commit")?.json()?;
    let base_tree = base["tree"]["sha"].as_str().unwrap_or_default().to_string();

    let response = api
        .post("/repos/{owner}/{repo}/git/trees")
        .url_parameters(repo)
        .json(json!({ "base_tree": base_tree, "tree": tree }))
        .await?;
    let new_tree: Value = expect_success(response, provider, "build the tree")?.json()?;

    let response = api
        .post("/repos/{owner}/{repo}/git/commits")
        .url_parameters(repo)
        .json(json!({
            "message": format!("{}\n\nDelivered by Tollgate run {}.", proposal.title, proposal.run_id),
            "tree": new_tree["sha"],
            "parents": [proposal.base_commit],
        }))
        .await?;
    let commit: Value = expect_success(response, provider, "create the commit")?.json()?;
    let commit_sha = commit["sha"].as_str().unwrap_or_default().to_string();

    let response = api
        .get("/repos/{owner}/{repo}/compare/{range}")
        .url_parameters([
            ("owner", owner),
            ("repo", name),
            ("range", &format!("{}...{commit_sha}", proposal.base_commit)),
        ])
        .await?;
    let compare: Value = expect_success(response, provider, "compare the commit with its base")?.json()?;
    let mut reported: BTreeMap<String, (bool, Option<String>)> = BTreeMap::new();
    for file in compare["files"].as_array().into_iter().flatten() {
        let status = file["status"].as_str().unwrap_or_default();
        if status == "renamed" {
            let gone = file["previous_filename"].as_str().unwrap_or_default();
            reported.entry(gone.to_string()).or_insert((true, None));
        }
        let path = file["filename"].as_str().unwrap_or_default().to_string();
        let blob = file["sha"].as_str().map(String::from);
        reported.insert(path, (status == "removed", blob));
    }
    check_delivered(provider, uploads, |path| reported.get(path).cloned(), reported.len())?;

    if let Some(onto) = proposal.onto {
        // Not forced, so GitHub refuses if the branch moved.
        let response = api
            .patch("/repos/{owner}/{repo}/git/refs/heads/{+branch}")
            .url_parameters([("owner", owner), ("repo", name), ("branch", branch)])
            .json(json!({ "sha": commit_sha, "force": false }))
            .await?;
        expect_success(response, provider, "update the branch")?;
        return Ok(onto.at(commit_sha));
    }
    let response = api
        .post("/repos/{owner}/{repo}/git/refs")
        .url_parameters(repo)
        .json(json!({ "ref": format!("refs/heads/{branch}"), "sha": commit_sha }))
        .await?;
    expect_success(response, provider, "create the branch")?;

    let response = api
        .post("/repos/{owner}/{repo}/pulls")
        .url_parameters(repo)
        .json(json!({
            "title": proposal.title,
            "head": branch,
            "base": project.default_branch,
            "body": proposal.body,
            "draft": !proposal.ready,
        }))
        .await?;
    let pull: Value = expect_success(response, provider, "open the pull request")?.json()?;

    Ok(DeliveryRecord {
        provider,
        branch: branch.to_string(),
        commit: commit_sha,
        url: pull["html_url"].as_str().unwrap_or_default().to_string(),
        number: pull["number"].as_u64(),
        ready: proposal.ready,
    })
}

async fn deliver_to_gitlab(
    connection: &Connection,
    project: &Project,
    proposal: &Proposal<'_>,
    uploads: &[Upload],
    branch: &str,
) -> laravel::Result<DeliveryRecord> {
    let id = [("project", project.repo.as_str())];
    let api = connection.api();
    let provider = connection.provider;

    let actions: Vec<Value> = uploads
        .iter()
        .map(|upload| match &upload.content {
            Some(content) => json!({
                "action": if upload.kind == StoredChangeKind::Added { "create" } else { "update" },
                "file_path": upload.path,
                "content": STANDARD.encode(content),
                "encoding": "base64",
                "execute_filemode": upload.executable,
            }),
            None => json!({ "action": "delete", "file_path": upload.path }),
        })
        .collect();
    let mut commit = json!({
        "branch": branch,
        "commit_message": format!("{}\n\nDelivered by Tollgate run {}.", proposal.title, proposal.run_id),
        "actions": actions,
    });
    if proposal.onto.is_none() {
        commit["start_sha"] = json!(proposal.base_commit);
    }
    let response = api
        .post("/projects/{project}/repository/commits")
        .url_parameters(id)
        .json(commit)
        .await?;
    let commit: Value = expect_success(response, provider, "create the commit")?.json()?;
    let commit_sha = commit["id"].as_str().unwrap_or_default().to_string();

    // GitLab creates the branch with the commit, so a commit that fails the check is
    // removed again rather than left for someone to open a merge request from.
    if let Err(error) = verify_on_gitlab(connection, project, proposal, uploads, &commit_sha).await {
        // An open request keeps its branch, and the run says what went wrong.
        if proposal.onto.is_none() {
            let _ = api
                .delete("/projects/{project}/repository/branches/{branch}")
                .url_parameters([("project", project.repo.as_str()), ("branch", branch)])
                .await;
        }
        return Err(error);
    }
    if let Some(onto) = proposal.onto {
        return Ok(onto.at(commit_sha));
    }

    let response = api
        .post("/projects/{project}/merge_requests")
        .url_parameters(id)
        .json(json!({
            "source_branch": branch,
            "target_branch": project.default_branch,
            "title": if proposal.ready { proposal.title.to_string() } else { format!("Draft: {}", proposal.title) },
            "description": proposal.body,
            "remove_source_branch": true,
        }))
        .await?;
    let request: Value = expect_success(response, provider, "open the merge request")?.json()?;

    Ok(DeliveryRecord {
        provider,
        branch: branch.to_string(),
        commit: commit_sha,
        url: request["web_url"].as_str().unwrap_or_default().to_string(),
        number: request["iid"].as_u64(),
        ready: proposal.ready,
    })
}

async fn verify_on_gitlab(
    connection: &Connection,
    project: &Project,
    proposal: &Proposal<'_>,
    uploads: &[Upload],
    commit_sha: &str,
) -> laravel::Result<()> {
    let id = [("project", project.repo.as_str())];
    let api = connection.api();
    let provider = connection.provider;
    let response = api
        .get("/projects/{project}/repository/compare")
        .url_parameters(id)
        .query([("from", proposal.base_commit), ("to", commit_sha), ("straight", "true")])
        .await?;
    let compare: Value = expect_success(response, provider, "compare the commit with its base")?.json()?;
    let mut reported: BTreeMap<String, (bool, Option<String>)> = BTreeMap::new();
    for diff in compare["diffs"].as_array().into_iter().flatten() {
        if diff["renamed_file"].as_bool() == Some(true) {
            let gone = diff["old_path"].as_str().unwrap_or_default();
            reported.entry(gone.to_string()).or_insert((true, None));
        }
        let deleted = diff["deleted_file"].as_bool().unwrap_or(false);
        let path = if deleted { &diff["old_path"] } else { &diff["new_path"] };
        reported.insert(path.as_str().unwrap_or_default().to_string(), (deleted, None));
    }
    for upload in uploads.iter().filter(|upload| upload.content.is_some()) {
        let response = api
            .get("/projects/{project}/repository/files/{path}")
            .url_parameters([("project", project.repo.as_str()), ("path", upload.path.as_str())])
            .query([("ref", commit_sha)])
            .await?;
        let file: Value = expect_success(response, provider, "show a delivered file")?.json()?;
        if let Some(entry) = reported.get_mut(&upload.path) {
            entry.1 = file["blob_id"].as_str().map(String::from);
        }
    }
    let count = reported.len();
    check_delivered(provider, uploads, |path| reported.get(path).cloned(), count)
}

/// The host's view of the commit must be exactly the approved change: the same paths,
/// deletions where approved, and each file's blob ID equal to the approved bytes'. A host may
/// list a file that moved once; `reported` has both its paths.
fn check_delivered(
    provider: Provider,
    uploads: &[Upload],
    reported: impl Fn(&str) -> Option<(bool, Option<String>)>,
    reported_count: usize,
) -> laravel::Result<()> {
    if reported_count != uploads.len() {
        return Err(laravel::Error::msg(format!(
            "{} reports {reported_count} changed files, but {} were approved",
            provider.label(),
            uploads.len()
        )));
    }
    for upload in uploads {
        let Some((deleted, blob)) = reported(&upload.path) else {
            return Err(laravel::Error::msg(format!(
                "{} does not show {} as changed",
                provider.label(),
                upload.path
            )));
        };
        let matches = match &upload.blob {
            None => deleted,
            Some(expected) => !deleted && blob.as_deref() == Some(expected.as_str()),
        };
        if !matches {
            return Err(stored_wrong_bytes(provider, &upload.path));
        }
    }
    Ok(())
}

fn stored_wrong_bytes(provider: Provider, path: &str) -> laravel::Error {
    laravel::Error::msg(format!(
        "{} stored something other than the approved content for {path}",
        provider.label()
    ))
}

/// A delivered pull or merge request as its host shows it now.
pub struct RequestState {
    /// What became of it, once it ended.
    pub ended: Option<Outcome>,
    /// The commit it ends at. Bitbucket may give a short one.
    pub head: Option<String>,
}

impl RequestState {
    /// Whether the request ends at `commit`.
    pub fn is_at(&self, commit: &str) -> bool {
        self.head
            .as_deref()
            .is_some_and(|head| head.len() >= 12 && commit.to_ascii_lowercase().starts_with(head))
    }
}

/// What became of a delivered pull or merge request: `None` while it is still open.
pub async fn outcome(
    connection: &Connection,
    project: &Project,
    delivery: &DeliveryRecord,
) -> laravel::Result<Option<Outcome>> {
    Ok(state(connection, project, delivery).await?.ended)
}

/// How a delivered pull or merge request stands.
pub async fn state(
    connection: &Connection,
    project: &Project,
    delivery: &DeliveryRecord,
) -> laravel::Result<RequestState> {
    let Some(number) = delivery.number.map(|number| number.to_string()) else {
        return Ok(RequestState {
            ended: None,
            head: None,
        });
    };
    let what = "show the delivered request";
    let (state, merged_at, closed_at, head) = match connection.provider {
        Provider::Github => {
            let (owner, name) = owner_and_name(project)?;
            let response = connection
                .api()
                .get("/repos/{owner}/{repo}/pulls/{number}")
                .url_parameters([("owner", owner), ("repo", name), ("number", number.as_str())])
                .await?;
            let pull: Value = expect_success(response, connection.provider, what)?.json()?;
            let state = match (pull["merged_at"].is_string(), pull["state"].as_str()) {
                (true, _) => Some(OutcomeState::Merged),
                (false, Some("closed")) => Some(OutcomeState::Closed),
                _ => None,
            };
            (
                state,
                pull["merged_at"].clone(),
                pull["closed_at"].clone(),
                pull["head"]["sha"].clone(),
            )
        }
        Provider::Gitlab => {
            let response = connection
                .api()
                .get("/projects/{project}/merge_requests/{iid}")
                .url_parameters([("project", project.repo.as_str()), ("iid", number.as_str())])
                .await?;
            let request: Value = expect_success(response, connection.provider, what)?.json()?;
            let state = match request["state"].as_str() {
                Some("merged") => Some(OutcomeState::Merged),
                Some("closed") => Some(OutcomeState::Closed),
                _ => None,
            };
            (
                state,
                request["merged_at"].clone(),
                request["closed_at"].clone(),
                request["sha"].clone(),
            )
        }
        Provider::AzureDevops => {
            let (state, closed_at, head) = azure_devops::pull_request(connection, project, &number).await?;
            (state, closed_at.clone(), closed_at, head)
        }
        Provider::Bitbucket => {
            let (state, closed_at, head) = bitbucket::pull_request(connection, project, &number).await?;
            (state, closed_at.clone(), closed_at, head)
        }
        _ => return Err(laravel::Error::msg("not a code host")),
    };
    let head = head.as_str().map(str::to_ascii_lowercase);
    let Some(state) = state else {
        return Ok(RequestState { ended: None, head });
    };
    let at = match state {
        OutcomeState::Merged => merged_at,
        _ => closed_at,
    };
    let at = at.as_str().and_then(|at| at.parse().ok()).ok_or_else(|| {
        laravel::Error::msg(format!(
            "{} gave no time for the request's {}",
            connection.provider.label(),
            match state {
                OutcomeState::Merged => "merge",
                _ => "closing",
            }
        ))
    })?;
    Ok(RequestState {
        ended: Some(Outcome {
            state,
            at,
            head: head.clone(),
        }),
        head,
    })
}

/// Sets Tollgate's commit status on the delivered commit: passed, unless checks the rules
/// name haven't.
pub async fn report_status(
    connection: &Connection,
    project: &Project,
    commit: &str,
    standing: Standing,
    description: &str,
    target_url: &str,
) -> laravel::Result<()> {
    let response = match connection.provider {
        Provider::Github => {
            let (owner, name) = owner_and_name(project)?;
            connection
                .api()
                .post("/repos/{owner}/{repo}/statuses/{sha}")
                .url_parameters([("owner", owner), ("repo", name), ("sha", commit)])
                .json(json!({ "state": match standing {
                    Standing::Passed => "success",
                    Standing::Waiting => "pending",
                    Standing::Failed => "failure",
                }, "context": "tollgate", "description": description, "target_url": target_url }))
                .await?
        }
        Provider::Gitlab => {
            connection
                .api()
                .post("/projects/{project}/statuses/{sha}")
                .url_parameters([("project", project.repo.as_str()), ("sha", commit)])
                .json(json!({ "state": match standing {
                    Standing::Passed => "success",
                    Standing::Waiting => "pending",
                    Standing::Failed => "failed",
                }, "name": "tollgate", "description": description, "target_url": target_url }))
                .await?
        }
        Provider::AzureDevops => {
            azure_devops::report_status(connection, project, commit, standing, description, target_url).await?
        }
        Provider::Bitbucket => {
            bitbucket::report_status(connection, project, commit, standing, description, target_url).await?
        }
        _ => return Ok(()),
    };
    expect_success(response, connection.provider, "set the commit status")?;
    Ok(())
}

/// `text` as one URL path segment, for names that may have spaces or slashes.
fn segment(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn owner_and_name(project: &Project) -> laravel::Result<(&str, &str)> {
    project
        .repo
        .split_once('/')
        .filter(|(owner, name)| !owner.is_empty() && !name.is_empty() && !name.contains('/'))
        .ok_or_else(|| laravel::Error::msg(format!("`{}` is not an owner/name GitHub repository", project.repo)))
}

#[cfg(test)]
mod tests {
    use super::{difference, segment};
    use crate::support::artifacts::{StoredChange, StoredChangeKind, StoredEntry};

    fn change(path: &str, before: Option<&str>, after: Option<&str>) -> StoredChange {
        let entry = |digest: &str| StoredEntry {
            kind: "file".into(),
            digest: digest.into(),
            size: 1,
        };
        StoredChange {
            path: path.into(),
            kind: match (before, after) {
                (None, _) => StoredChangeKind::Added,
                (_, None) => StoredChangeKind::Deleted,
                _ => StoredChangeKind::Modified,
            },
            before: before.map(entry),
            after: after.map(entry),
        }
    }

    #[test]
    fn an_update_is_what_turns_the_delivered_change_into_the_approved_one() {
        let delivered = [
            change("added", None, Some("1")),
            change("edited", Some("0"), Some("1")),
            change("edited-again", Some("0"), Some("1")),
            change("removed", Some("0"), None),
            change("same", Some("0"), Some("1")),
        ];
        let approved = [
            change("edited-again", Some("0"), Some("2")),
            change("new", None, Some("1")),
            change("same", Some("0"), Some("1")),
        ];
        assert_eq!(
            difference(&delivered, &approved),
            [
                change("added", Some("1"), None),
                change("edited", Some("1"), Some("0")),
                change("edited-again", Some("1"), Some("2")),
                change("new", None, Some("1")),
                change("removed", None, Some("0")),
            ]
        );
        assert_eq!(difference(&delivered, &delivered), []);
    }

    #[test]
    fn names_with_spaces_are_one_path_segment_each() {
        assert_eq!(segment("Fabrikam Fiber"), "Fabrikam%20Fiber");
        assert_eq!(segment("a/b?c#d"), "a%2Fb%3Fc%23d");
        assert_eq!(segment("web-app_1.0"), "web-app_1.0");
    }
}
