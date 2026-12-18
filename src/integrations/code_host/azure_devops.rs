//! Azure DevOps (Azure Repos), through its REST API, version 7.1.
//!
//! A push creates the delivery branch together with its commit, as on GitLab, so a commit
//! that fails the check is deleted again. The check reads the commit's parent, the paths
//! it changes, and each delivered file's Git blob ID. The API can neither set a file's
//! mode nor show it, so a change to an executable file is refused before anything is
//! sent.

use std::collections::BTreeMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client::Response;
use serde_json::{Value, json};

use super::{Proposal, Upload, check_delivered};
use crate::integrations::{BranchRules, Connection, DeliveryRecord, OutcomeState, expect_success};
use crate::models::Project;
use crate::support::artifacts::StoredChangeKind;

const REPOSITORY: &str = "/{project}/_apis/git/repositories/{repo}";
const NO_COMMIT: &str = "0000000000000000000000000000000000000000";
/// Azure DevOps is known to refuse longer pull request descriptions. Its reference
/// doesn't say, so the body is cut to fit either way.
const DESCRIPTION_LIMIT: usize = 4000;
/// Policy types are fixed IDs; their display names are for people.
const MINIMUM_APPROVERS: &str = "fa4e907d-c16b-4a4c-9dfa-4906e5d171dd";
const REQUIRED_REVIEWERS: &str = "fd2167ab-b0be-447a-8ec8-39368250530e";
const PAGE: usize = 1000;

type Names<'a> = [(&'static str, &'a str); 2];

/// The Azure DevOps project and repository a Tollgate project names as `project/repository`.
fn names(project: &Project) -> laravel::Result<Names<'_>> {
    project
        .repo
        .split_once('/')
        .filter(|(name, repo)| !name.is_empty() && !repo.is_empty() && !repo.contains('/'))
        .map(|(name, repo)| [("project", name), ("repo", repo)])
        .ok_or_else(|| {
            laravel::Error::msg(format!(
                "`{}` is not a project/repository on Azure DevOps",
                project.repo
            ))
        })
}

/// Where Azure Repos serves the repository, which is also its page in the browser.
pub(super) fn remote_url(connection: &Connection, project: &Project) -> String {
    let (name, repo) = project.repo.split_once('/').unwrap_or((project.repo.as_str(), ""));
    format!("{}/{}/_git/{}", connection.web_url, segment(name), segment(repo))
}

/// `text` as one URL path segment: project and repository names may have spaces.
fn segment(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn path(suffix: &str) -> String {
    format!("{REPOSITORY}{suffix}")
}

/// The commit a branch, tag or full commit ID names on the host, or an empty string.
pub(super) async fn resolve(connection: &Connection, project: &Project, reference: &str) -> laravel::Result<String> {
    let names = names(project)?;
    let provider = connection.provider;
    if reference.len() == 40 && reference.bytes().all(|b| b.is_ascii_hexdigit()) {
        let response = connection
            .api()
            .get(path("/commits/{commit}"))
            .url_parameters([names[0], names[1], ("commit", reference)])
            .await?;
        let commit: Value = expect_success(response, provider, "find that commit")?.json()?;
        return Ok(commit["commitId"].as_str().unwrap_or_default().to_string());
    }
    // The filter matches by prefix, so only a ref with exactly this name will do.
    for (kind, peel) in [("heads", "false"), ("tags", "true")] {
        let filter = format!("{kind}/{reference}");
        let response = connection
            .api()
            .get(path("/refs"))
            .url_parameters(names)
            .query([("filter", filter.as_str()), ("peelTags", peel)])
            .await?;
        let refs: Value = expect_success(response, provider, "find that branch or tag")?.json()?;
        let wanted = format!("refs/{filter}");
        if let Some(found) = refs["value"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|found| found["name"].as_str() == Some(wanted.as_str()))
        {
            let commit = found["peeledObjectId"].as_str().or(found["objectId"].as_str());
            return Ok(commit.unwrap_or_default().to_string());
        }
    }
    Ok(String::new())
}

/// The branch's enforced policies: the reviewer count, required reviewers (Azure's answer
/// to code owners), and every other blocking policy, such as a build, as a required check.
pub(super) async fn branch_rules(
    connection: &Connection,
    project: &Project,
    rules: &mut BranchRules,
) -> laravel::Result<()> {
    let names = names(project)?;
    let response = connection.api().get(REPOSITORY).url_parameters(names).await?;
    if !response.successful() {
        rules.note = Some(format!("Azure DevOps returned HTTP {}", response.status().as_u16()));
        return Ok(());
    }
    let repository: Value = response.json()?;
    let id = repository["id"].as_str().unwrap_or_default().to_string();
    let branch = format!("refs/heads/{}", rules.branch);
    let response = connection
        .api()
        .get("/{project}/_apis/git/policy/configurations")
        .url_parameters([names[0]])
        .query([("repositoryId", id.as_str()), ("refName", branch.as_str())])
        .await?;
    if !response.successful() {
        rules.note = Some(format!("Azure DevOps returned HTTP {}", response.status().as_u16()));
        return Ok(());
    }
    rules.readable = true;
    let policies: Value = response.json()?;
    for policy in policies["value"].as_array().into_iter().flatten() {
        let enforced = policy["isEnabled"].as_bool() == Some(true)
            && policy["isBlocking"].as_bool() == Some(true)
            && policy["isDeleted"].as_bool() != Some(true);
        if !enforced {
            continue;
        }
        // Settings arrive as an object, or as that object's JSON text.
        let settings = match &policy["settings"] {
            Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
            settings => settings.clone(),
        };
        match policy["type"]["id"].as_str() {
            Some(MINIMUM_APPROVERS) => {
                rules.required_approvals = rules.required_approvals.max(settings["minimumApproverCount"].as_u64());
            }
            Some(REQUIRED_REVIEWERS) => rules.code_owner_review = true,
            _ => {
                let name = settings["displayName"]
                    .as_str()
                    .or(policy["type"]["displayName"].as_str())
                    .unwrap_or("an unnamed policy")
                    .to_string();
                if !rules.required_checks.contains(&name) {
                    rules.required_checks.push(name);
                }
            }
        }
    }
    Ok(())
}

/// Pushes the approved change as one commit on a new branch, checks it, and opens a draft
/// pull request.
pub(super) async fn deliver(
    connection: &Connection,
    project: &Project,
    proposal: &Proposal<'_>,
    uploads: &[Upload],
    branch: &str,
) -> laravel::Result<DeliveryRecord> {
    let names = names(project)?;
    let provider = connection.provider;
    if let Some(upload) = uploads
        .iter()
        .find(|upload| upload.content.is_some() && (upload.executable || upload.was_executable))
    {
        return Err(laravel::Error::msg(format!(
            "Azure DevOps's API can neither set nor show a file's mode, so Tollgate won't deliver {}, \
             an executable file",
            upload.path
        )));
    }

    let changes: Vec<Value> = uploads
        .iter()
        .map(|upload| {
            let item = json!({ "path": format!("/{}", upload.path) });
            match &upload.content {
                Some(content) => json!({
                    "changeType": if upload.kind == StoredChangeKind::Added { "add" } else { "edit" },
                    "item": item,
                    "newContent": { "content": STANDARD.encode(content), "contentType": "base64encoded" },
                }),
                None => json!({ "changeType": "delete", "item": item }),
            }
        })
        .collect();
    let ref_name = format!("refs/heads/{branch}");
    // Naming the base as the old object creates the branch with the commit on top of it.
    let response = connection
        .api()
        .post(path("/pushes"))
        .url_parameters(names)
        .json(json!({
            "refUpdates": [{ "name": ref_name, "oldObjectId": proposal.base_commit }],
            "commits": [{
                "comment": format!("{}\n\nDelivered by Tollgate run {}.", proposal.title, proposal.run_id),
                "changes": changes,
            }],
        }))
        .await?;
    let push: Value = expect_success(response, provider, "push the commit")?.json()?;
    let commit = push["commits"][0]["commitId"]
        .as_str()
        .or(push["refUpdates"][0]["newObjectId"].as_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(laravel::Error::msg("Azure DevOps reported no commit for the push"));
    }

    if let Err(error) = verify(connection, names, proposal, uploads, &commit).await {
        let _ = connection
            .api()
            .post(path("/refs"))
            .url_parameters(names)
            .json(json!([{ "name": ref_name, "oldObjectId": commit, "newObjectId": NO_COMMIT }]))
            .await;
        return Err(error);
    }

    let response = connection
        .api()
        .post(path("/pullrequests"))
        .url_parameters(names)
        .json(json!({
            "sourceRefName": ref_name,
            "targetRefName": format!("refs/heads/{}", project.default_branch),
            "title": proposal.title,
            "description": description(proposal.body),
            "isDraft": true,
        }))
        .await?;
    let request: Value = expect_success(response, provider, "open the draft pull request")?.json()?;
    let number = request["pullRequestId"]
        .as_u64()
        .ok_or_else(|| laravel::Error::msg("Azure DevOps opened a pull request without an ID"))?;

    Ok(DeliveryRecord {
        provider,
        branch: branch.to_string(),
        commit,
        url: format!("{}/pullrequest/{number}", remote_url(connection, project)),
        number: Some(number),
    })
}

/// The host's view of the commit must be exactly the approved change, on the approved base.
async fn verify(
    connection: &Connection,
    names: Names<'_>,
    proposal: &Proposal<'_>,
    uploads: &[Upload],
    commit: &str,
) -> laravel::Result<()> {
    let provider = connection.provider;
    let at_commit = [names[0], names[1], ("commit", commit)];
    let response = connection
        .api()
        .get(path("/commits/{commit}"))
        .url_parameters(at_commit)
        .await?;
    let shown: Value = expect_success(response, provider, "show the delivered commit")?.json()?;
    let parents: Vec<&str> = shown["parents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if parents.len() != 1 || !parents[0].eq_ignore_ascii_case(proposal.base_commit) {
        return Err(laravel::Error::msg(format!(
            "Azure DevOps built the delivered commit on {parents:?}, not on the approved base {}",
            proposal.base_commit
        )));
    }

    let mut reported: BTreeMap<String, (bool, Option<String>)> = BTreeMap::new();
    for page in 0.. {
        let (top, skip) = (PAGE.to_string(), (page * PAGE).to_string());
        let response = connection
            .api()
            .get(path("/commits/{commit}/changes"))
            .url_parameters(at_commit)
            .query([("top", top.as_str()), ("skip", skip.as_str())])
            .await?;
        let listed: Value = expect_success(response, provider, "list the commit's changes")?.json()?;
        let changes = listed["changes"].as_array().cloned().unwrap_or_default();
        for change in &changes {
            let item = &change["item"];
            // Folders are listed alongside their files; anything else counts.
            if item["isFolder"].as_bool() == Some(true) || item["gitObjectType"].as_str() == Some("tree") {
                continue;
            }
            let deleted = change["changeType"]
                .as_str()
                .is_some_and(|kinds| kinds.split(',').any(|kind| kind.trim() == "delete"));
            let path = item["path"].as_str().unwrap_or_default().trim_start_matches('/');
            reported.insert(path.to_string(), (deleted, None));
        }
        if changes.len() < PAGE {
            break;
        }
    }

    for upload in uploads.iter().filter(|upload| upload.content.is_some()) {
        let file = format!("/{}", upload.path);
        let response = connection
            .api()
            .get(path("/items"))
            .url_parameters(names)
            .query([
                ("path", file.as_str()),
                ("versionDescriptor.version", commit),
                ("versionDescriptor.versionType", "commit"),
                ("$format", "json"),
                ("includeContent", "false"),
            ])
            .await?;
        let shown: Value = expect_success(response, provider, "show a delivered file")?.json()?;
        // The reference's samples wrap the item in a list; its schema doesn't.
        let item = shown["value"].get(0).unwrap_or(&shown);
        if let Some(entry) = reported.get_mut(&upload.path) {
            entry.1 = match item["gitObjectType"].as_str() {
                Some("blob") => item["objectId"].as_str().map(str::to_ascii_lowercase),
                _ => None,
            };
        }
    }
    let count = reported.len();
    check_delivered(provider, uploads, |path| reported.get(path).cloned(), count)
}

/// The pull request's state, when it closed, and the source commit it last merged.
pub(super) async fn pull_request(
    connection: &Connection,
    project: &Project,
    number: &str,
) -> laravel::Result<(Option<OutcomeState>, Value, Value)> {
    let names = names(project)?;
    let response = connection
        .api()
        .get(path("/pullrequests/{number}"))
        .url_parameters([names[0], names[1], ("number", number)])
        .await?;
    let pull: Value = expect_success(response, connection.provider, "show the delivered request")?.json()?;
    let state = match pull["status"].as_str() {
        Some("completed") => Some(OutcomeState::Merged),
        Some("abandoned") => Some(OutcomeState::Closed),
        _ => None,
    };
    Ok((
        state,
        pull["closedDate"].clone(),
        pull["lastMergeSourceCommit"]["commitId"].clone(),
    ))
}

/// Sets Tollgate's status on the delivered commit.
pub(super) async fn report_status(
    connection: &Connection,
    project: &Project,
    commit: &str,
    description: &str,
    target_url: &str,
) -> laravel::Result<Response> {
    let names = names(project)?;
    Ok(connection
        .api()
        .post(path("/commits/{commit}/statuses"))
        .url_parameters([names[0], names[1], ("commit", commit)])
        .json(json!({
            "state": "succeeded",
            "description": description,
            "targetUrl": target_url,
            "context": { "name": "tollgate", "genre": "tollgate" },
        }))
        .await?)
}

fn description(body: &str) -> String {
    if body.chars().count() <= DESCRIPTION_LIMIT {
        return body.to_string();
    }
    let mut short: String = body.chars().take(DESCRIPTION_LIMIT - 1).collect();
    short.push('…');
    short
}

#[cfg(test)]
mod tests {
    use super::{description, segment};

    #[test]
    fn names_with_spaces_are_one_path_segment_each() {
        assert_eq!(segment("Fabrikam Fiber"), "Fabrikam%20Fiber");
        assert_eq!(segment("a/b?c#d"), "a%2Fb%3Fc%23d");
        assert_eq!(segment("web-app_1.0"), "web-app_1.0");
    }

    #[test]
    fn long_descriptions_are_cut_to_what_azure_devops_accepts() {
        assert_eq!(description("short"), "short");
        let long = "é".repeat(5000);
        let cut = description(&long);
        assert_eq!(cut.chars().count(), 4000);
        assert!(cut.ends_with('…'));
    }
}
