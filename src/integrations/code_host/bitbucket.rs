//! Bitbucket Cloud, through its REST API 2.0. Bitbucket Data Center has another API.
//!
//! One multipart upload to `/src` creates the delivery branch with a single commit on the
//! approved base, so a commit that fails the check is deleted again, as on GitLab. The
//! check reads the commit's parent, the paths and modes in its diffstat, and each
//! delivered file's bytes, read back and hashed: Bitbucket reports no blob IDs.

use std::collections::{BTreeMap, BTreeSet};

use laravel::http::client::Response;
use serde_json::{Value, json};
use tollgate_core::hash::git_blob_id;
use tollgate_core::request::Standing;

use super::{Proposal, Upload, check_delivered, segment};
use crate::integrations::{BranchRules, Connection, DeliveryRecord, OutcomeState, expect_success};
use crate::models::Project;

const REPOSITORY: &str = "/repositories/{workspace}/{repo}";
/// The most changed files one diffstat page lists.
const DIFFSTAT_PAGE: usize = 5000;
const RESTRICTION_PAGES: usize = 50;

pub(super) type Names<'a> = [(&'static str, &'a str); 2];

pub(super) fn names(project: &Project) -> laravel::Result<Names<'_>> {
    project
        .repo
        .split_once('/')
        .filter(|(workspace, repo)| !workspace.is_empty() && !repo.is_empty() && !repo.contains('/'))
        .map(|(workspace, repo)| [("workspace", workspace), ("repo", repo)])
        .ok_or_else(|| laravel::Error::msg(format!("`{}` is not a workspace/repository on Bitbucket", project.repo)))
}

pub(super) fn path(suffix: &str) -> String {
    format!("{REPOSITORY}{suffix}")
}

/// The delivery branch. Bitbucket's branch endpoints take the name in the URL path, and
/// its reference doesn't say how a slash there is read, so the name has none.
pub(super) fn branch(run_id: u64) -> String {
    format!("tollgate-run-{run_id}")
}

/// The commit a branch, tag or full commit ID names on the host, or an empty string.
pub(super) async fn resolve(connection: &Connection, project: &Project, reference: &str) -> laravel::Result<String> {
    let names = names(project)?;
    let provider = connection.provider;
    if reference.len() == 40 && reference.bytes().all(|b| b.is_ascii_hexdigit()) {
        let response = connection
            .api()
            .get(path("/commit/{commit}"))
            .url_parameters([names[0], names[1], ("commit", reference)])
            .await?;
        let commit: Value = expect_success(response, provider, "find that commit")?.json()?;
        return Ok(commit["hash"].as_str().unwrap_or_default().to_string());
    }
    for kind in ["branches", "tags"] {
        let response = connection
            .api()
            .get(path(&format!("/refs/{kind}/{{name}}")))
            .url_parameters([names[0], names[1], ("name", reference)])
            .await?;
        if response.status().as_u16() == 404 {
            continue;
        }
        let found: Value = expect_success(response, provider, "find that branch or tag")?.json()?;
        return Ok(found["target"]["hash"].as_str().unwrap_or_default().to_string());
    }
    Ok(String::new())
}

/// The branch restrictions that must be met before merging: approvals, passing builds,
/// and every other `require_*` restriction whose pattern covers the branch.
pub(super) async fn branch_rules(
    connection: &Connection,
    project: &Project,
    rules: &mut BranchRules,
) -> laravel::Result<()> {
    let names = names(project)?;
    let mut by_type = 0;
    for page in 1..=RESTRICTION_PAGES {
        let page = page.to_string();
        let response = connection
            .api()
            .get(path("/branch-restrictions"))
            .url_parameters(names)
            .query([("pagelen", "100"), ("page", page.as_str())])
            .await?;
        if !response.successful() {
            rules.readable = false;
            rules.note = Some(format!("Bitbucket returned HTTP {}", response.status().as_u16()));
            return Ok(());
        }
        rules.readable = true;
        let listed: Value = response.json()?;
        for restriction in listed["values"].as_array().into_iter().flatten() {
            let Some(kind) = restriction["kind"]
                .as_str()
                .and_then(|kind| kind.strip_prefix("require_"))
            else {
                continue;
            };
            match restriction["branch_match_kind"].as_str() {
                Some("glob") if glob(restriction["pattern"].as_str().unwrap_or_default(), &rules.branch) => {}
                Some("glob") => continue,
                _ => {
                    by_type += 1;
                    continue;
                }
            }
            let value = restriction["value"].as_u64();
            let check = match kind {
                "approvals_to_merge" => {
                    rules.required_approvals = rules.required_approvals.max(value);
                    continue;
                }
                "passing_builds_to_merge" => {
                    let count = value.unwrap_or(1);
                    format!("{count} passing build{}", if count == 1 { "" } else { "s" })
                }
                _ => {
                    let text = kind.replace('_', " ");
                    value.map_or(text.clone(), |value| format!("{value} {text}"))
                }
            };
            if !rules.required_checks.contains(&check) {
                rules.required_checks.push(check);
            }
        }
        if listed["next"].as_str().is_none() {
            break;
        }
    }
    if by_type > 0 {
        rules.note = Some(format!(
            "{by_type} restriction{} set by branch type, which Tollgate doesn't map to branches, not shown",
            if by_type == 1 { "" } else { "s" }
        ));
    }
    Ok(())
}

/// Whether a Bitbucket branch pattern, where `*` stands for any characters, covers `branch`.
fn glob(pattern: &str, branch: &str) -> bool {
    let (pattern, branch) = (pattern.as_bytes(), branch.as_bytes());
    let (mut p, mut b) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while b < branch.len() {
        if p < pattern.len() && pattern[p] == b'*' {
            star = Some((p, b));
            p += 1;
        } else if p < pattern.len() && pattern[p] == branch[b] {
            p += 1;
            b += 1;
        } else if let Some((at, matched)) = star {
            p = at + 1;
            b = matched + 1;
            star = Some((at, matched + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|&c| c == b'*')
}

/// Uploads the approved change as one commit on a new branch, checks it, and opens a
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
        .find(|upload| upload.path.chars().any(|c| c.is_control() || c == '"' || c == '\\'))
    {
        return Err(laravel::Error::msg(format!(
            "Bitbucket's upload can't name {:?} exactly, so Tollgate won't deliver it",
            upload.path
        )));
    }

    let (content_type, body) = multipart(proposal, uploads, branch);
    let response = connection
        .api()
        .post(path("/src"))
        .url_parameters(names)
        .body(body, content_type)
        .await?;
    expect_success(response, provider, "upload the commit")?;

    let checked = async {
        // The upload's answer names no commit, so the new branch does.
        let response = connection
            .api()
            .get(path("/refs/branches/{name}"))
            .url_parameters([names[0], names[1], ("name", branch)])
            .await?;
        let created: Value = expect_success(response, provider, "find the delivery branch")?.json()?;
        let commit = created["target"]["hash"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if commit.len() != 40 || !commit.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(laravel::Error::msg("Bitbucket reported no commit for the upload"));
        }
        verify(connection, names, proposal, uploads, &commit).await?;
        Ok(commit)
    }
    .await;
    let commit = match checked {
        Ok(commit) => commit,
        Err(error) => {
            // An open request keeps its branch, and the run says what went wrong.
            if proposal.onto.is_none() {
                let _ = connection
                    .api()
                    .delete(path("/refs/branches/{name}"))
                    .url_parameters([names[0], names[1], ("name", branch)])
                    .await;
            }
            return Err(error);
        }
    };
    if let Some(onto) = proposal.onto {
        return Ok(onto.at(commit));
    }

    let response = connection
        .api()
        .post(path("/pullrequests"))
        .url_parameters(names)
        .json(json!({
            "title": proposal.title,
            "description": proposal.body,
            "source": { "branch": { "name": branch } },
            "destination": { "branch": { "name": project.default_branch } },
            "draft": !proposal.ready,
            "close_source_branch": true,
        }))
        .await?;
    let pull: Value = expect_success(response, provider, "open the pull request")?.json()?;

    Ok(DeliveryRecord {
        provider,
        branch: branch.to_string(),
        commit,
        url: pull["links"]["html"]["href"].as_str().unwrap_or_default().to_string(),
        number: pull["id"].as_u64(),
        ready: proposal.ready,
    })
}

/// The upload as `multipart/form-data`: the commit's fields, then one file field per
/// written file, named by its path from the root, and `files` for each deleted one.
fn multipart(proposal: &Proposal<'_>, uploads: &[Upload], branch: &str) -> (String, Vec<u8>) {
    let message = format!("{}\n\nDelivered by Tollgate run {}.", proposal.title, proposal.run_id);
    let boundary = loop {
        let boundary = format!("tollgate-{}", laravel::str::random(32));
        let clashes = |bytes: &[u8]| {
            bytes
                .windows(boundary.len())
                .any(|window| window == boundary.as_bytes())
        };
        if !clashes(message.as_bytes())
            && !uploads
                .iter()
                .any(|upload| upload.content.as_deref().is_some_and(clashes))
        {
            break boundary;
        }
    };
    let mut body = Vec::new();
    let mut part = |disposition: String, content: &[u8]| {
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; {disposition}\r\n").as_bytes());
        if disposition.contains("filename=") {
            body.extend_from_slice(b"Content-Type: application/octet-stream\r\n");
        }
        body.extend_from_slice(b"\r\n");
        body.extend_from_slice(content);
        body.extend_from_slice(b"\r\n");
    };
    part("name=\"message\"".into(), message.as_bytes());
    part("name=\"branch\"".into(), branch.as_bytes());
    part("name=\"parents\"".into(), proposal.base_commit.as_bytes());
    for upload in uploads {
        match &upload.content {
            Some(content) => {
                let file_name = upload.path.rsplit('/').next().unwrap_or(&upload.path);
                let attributes = if upload.executable {
                    "; x-attributes=\"executable\""
                } else {
                    ""
                };
                part(
                    format!("name=\"/{}\"; filename=\"{file_name}\"{attributes}", upload.path),
                    content,
                );
            }
            None => part("name=\"files\"".into(), format!("/{}", upload.path).as_bytes()),
        }
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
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
        .get(path("/commit/{commit}"))
        .url_parameters(at_commit)
        .await?;
    let shown: Value = expect_success(response, provider, "show the delivered commit")?.json()?;
    let parents: Vec<&str> = shown["parents"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|parent| parent["hash"].as_str())
        .collect();
    if parents.len() != 1 || !parents[0].eq_ignore_ascii_case(proposal.base_commit) {
        return Err(laravel::Error::msg(format!(
            "Bitbucket built the delivered commit on {parents:?}, not on the approved base {}",
            proposal.base_commit
        )));
    }

    let page = DIFFSTAT_PAGE.to_string();
    let response = connection
        .api()
        .get(path("/diffstat/{commit}"))
        .url_parameters(at_commit)
        .query([("renames", "false"), ("pagelen", page.as_str())])
        .await?;
    let diffstat: Value = expect_success(response, provider, "list the commit's changes")?.json()?;
    if diffstat["next"].is_string() {
        return Err(laravel::Error::msg(format!(
            "Bitbucket lists more than {DIFFSTAT_PAGE} changed files, more than were approved"
        )));
    }
    let mut reported: BTreeMap<String, (bool, Option<String>)> = BTreeMap::new();
    let mut attributes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for change in diffstat["values"].as_array().into_iter().flatten() {
        for (side, deleted) in [("old", true), ("new", false)] {
            let Some(file) = change[side]["path"].as_str() else {
                continue;
            };
            // A file that exists after the commit is changed, not deleted.
            if deleted && change["new"]["path"].as_str() == Some(file) {
                continue;
            }
            reported.insert(file.to_string(), (deleted, None));
            if !deleted {
                attributes.insert(file.to_string(), attribute_set(&change[side]["attributes"]));
            }
        }
    }

    for upload in uploads.iter().filter(|upload| upload.content.is_some()) {
        let Some(entry) = reported.get_mut(&upload.path) else {
            continue;
        };
        let encoded: Vec<String> = upload.path.split('/').map(segment).collect();
        let response = connection
            .api()
            .get(path("/src/{commit}/{+path}"))
            .url_parameters([names[0], names[1], ("commit", commit), ("path", &encoded.join("/"))])
            .accept("*/*")
            .await?;
        let served = expect_success(response, provider, "read a delivered file")?;
        entry.1 = Some(git_blob_id(served.bytes()));
    }
    let count = reported.len();
    check_delivered(provider, uploads, |path| reported.get(path).cloned(), count)?;

    for upload in uploads.iter().filter(|upload| upload.content.is_some()) {
        let found = attributes.get(&upload.path).cloned().unwrap_or_default();
        let unsupported = ["link", "lfs", "subrepository"]
            .iter()
            .any(|kind| found.contains(*kind));
        if unsupported || found.contains("executable") != upload.executable {
            return Err(laravel::Error::msg(format!(
                "Bitbucket stored {} with another mode than was approved",
                upload.path
            )));
        }
    }
    Ok(())
}

/// A diffstat file's attributes: one string in the reference's schema, a list in its
/// prose and examples.
fn attribute_set(attributes: &Value) -> BTreeSet<String> {
    match attributes {
        Value::String(one) => BTreeSet::from([one.clone()]),
        Value::Array(many) => many.iter().filter_map(Value::as_str).map(String::from).collect(),
        _ => BTreeSet::new(),
    }
}

/// The pull request's state, when it closed, and the full source commit it ended at.
pub(super) async fn pull_request(
    connection: &Connection,
    project: &Project,
    number: &str,
) -> laravel::Result<(Option<OutcomeState>, Value, Value)> {
    let names = names(project)?;
    let provider = connection.provider;
    let response = connection
        .api()
        .get(path("/pullrequests/{number}"))
        .url_parameters([names[0], names[1], ("number", number)])
        .await?;
    let pull: Value = expect_success(response, provider, "show the delivered request")?.json()?;
    let state = match pull["state"].as_str() {
        Some("MERGED") => Some(OutcomeState::Merged),
        Some("DECLINED" | "SUPERSEDED") => Some(OutcomeState::Closed),
        _ => None,
    };
    let mut head = pull["source"]["commit"]["hash"].clone();
    // Bitbucket may give a pull request's commits by short hash; the host knows the full one.
    if let Some(short) = head.as_str().filter(|hash| state.is_some() && hash.len() < 40) {
        let response = connection
            .api()
            .get(path("/commit/{commit}"))
            .url_parameters([names[0], names[1], ("commit", short)])
            .await?;
        let commit: Value = expect_success(response, provider, "show the request's head")?.json()?;
        head = commit["hash"].clone();
    }
    Ok((state, pull["closed_on"].clone(), head))
}

/// Sets Tollgate's build status on the delivered commit.
pub(super) async fn report_status(
    connection: &Connection,
    project: &Project,
    commit: &str,
    standing: Standing,
    description: &str,
    target_url: &str,
) -> laravel::Result<Response> {
    let names = names(project)?;
    Ok(connection
        .api()
        .post(path("/commit/{commit}/statuses/build"))
        .url_parameters([names[0], names[1], ("commit", commit)])
        .json(json!({
            "key": "tollgate",
            "state": match standing { Standing::Passed => "SUCCESSFUL", Standing::Waiting => "INPROGRESS", Standing::Failed => "FAILED" },
            "name": "Tollgate",
            "description": description,
            "url": target_url,
        }))
        .await?)
}

#[cfg(test)]
mod tests {
    use super::glob;

    #[test]
    fn branch_patterns_match_as_bitbucket_reads_them() {
        for (pattern, branch) in [
            ("main", "main"),
            ("ma*", "main"),
            ("*", "release/1.0"),
            ("release/*", "release/1.0"),
            ("*-run-*", "tollgate-run-4"),
        ] {
            assert!(glob(pattern, branch), "{pattern} {branch}");
        }
        for (pattern, branch) in [("main", "main2"), ("release/*", "main"), ("m*x", "main"), ("", "main")] {
            assert!(!glob(pattern, branch), "{pattern} {branch}");
        }
    }
}
