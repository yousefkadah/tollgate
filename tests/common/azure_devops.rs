//! An Azure DevOps stand-in, like [`super::github`]: the repository is a bare clone
//! served over `file://` where Azure Repos serves it, and the REST API is faked. The fake
//! keeps the files of the push it was sent and reports their blob IDs back.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use app::models::{CodeHost, Integration, Organization, Project, Provider};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::model::create;
use serde_json::{Value, json};
use tollgate_core::hash::git_blob_id;

use super::{IMAGE, Scratch, demo_repo, git, git_output, unique_dir};

/// The organization's API, which is also where its repositories live.
pub const API: &str = "https://dev.azure.test/contoso";
pub const TOKEN: &str = "azdo_test_token";
pub const DELIVERED: &str = "a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0";
pub const PULL_REQUEST: u64 = 12;
const REPO: &str = "/acme/_apis/git/repositories/demo";
const MINIMUM_APPROVERS: &str = "fa4e907d-c16b-4a4c-9dfa-4906e5d171dd";
const REQUIRED_REVIEWERS: &str = "fd2167ab-b0be-447a-8ec8-39368250530e";
const BUILD: &str = "0609b952-1397-4640-95ec-e00a01b2c241";

#[derive(Clone, Default)]
pub struct AzureDevops {
    pub head: String,
    /// The host answers every stored file with another file's blob ID.
    pub corrupt_blobs: bool,
    /// The host's list of changes has a file no one approved.
    pub extra_file: bool,
    /// The host built the commit on another parent than the base.
    pub wrong_parent: bool,
    /// How the pull request ended, as `GET pullrequests/12` reports it.
    pub pull_request: Option<Value>,
}

/// A project on Azure DevOps (`acme/demo`, in organization `contoso`), its repository
/// under `scratch`. Returns it with the host's head commit and the repository's web URL.
pub async fn project(organization: &Organization, scratch: &mut Scratch) -> laravel::Result<(Project, String, String)> {
    let repo = demo_repo(scratch);
    let host = scratch.keep(unique_dir("azure"));
    let head = host_repository(&repo, &host);
    let account = create!(Integration {
        organization_id: organization.id,
        provider: Provider::AzureDevops,
        settings: json!({ "url": format!("file://{}", host.display()), "api_url": API }),
        token: TOKEN,
    })
    .await?;
    let project = create!(Project {
        organization_id: organization.id,
        name: "demo",
        code_host: CodeHost::AzureDevops,
        integration_id: Some(account.id),
        repo: "acme/demo",
        default_branch: "main",
        data_class: "internal",
        image: IMAGE,
        agent_command: vec!["true".to_string()],
    })
    .await?;
    Ok((project, head, format!("file://{}/acme/_git/demo", host.display())))
}

/// The host's copy of the repository, where Azure Repos serves `acme/demo`.
fn host_repository(source: &Path, host: &Path) -> String {
    let bare = host.join("acme/_git/demo");
    std::fs::create_dir_all(bare.parent().unwrap()).unwrap();
    git(
        host,
        &[
            "clone",
            "--quiet",
            "--bare",
            source.to_str().unwrap(),
            bare.to_str().unwrap(),
        ],
    );
    git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
    git_output(source, &["rev-parse", "HEAD"])
}

pub fn fake(host: AzureDevops) -> HttpFake {
    let files: Arc<Mutex<BTreeMap<String, Option<String>>>> = Arc::default();
    client::fake()
        .with("dev.azure.test/contoso/*", move |request: &Request| {
            respond(&host, &files, request)
        })
        .prevent_stray_requests()
}

/// The `Authorization` header every request must carry: Basic, with an empty user name.
pub fn authorization() -> String {
    format!("Basic {}", STANDARD.encode(format!(":{TOKEN}")))
}

fn respond(host: &AzureDevops, files: &Mutex<BTreeMap<String, Option<String>>>, request: &Request) -> FakeResponse {
    let (path, query) = request
        .url()
        .trim_start_matches(API)
        .split_once('?')
        .unwrap_or((request.url().trim_start_matches(API), ""));
    if !query.split('&').any(|pair| pair == "api-version=7.1") || !request.has_header("authorization", &authorization())
    {
        return client::response().status(401);
    }
    let post = request.method().as_str() == "POST";
    let ok = |value: Value| client::response().json(value);
    let created = |value: Value| client::response().status(201).json(value);
    let list = |value: Vec<Value>| ok(json!({ "count": value.len(), "value": value }));

    if path == "/acme/_apis/git/policy/configurations" {
        let policy = |enabled: bool, blocking: bool, id: &str, name: &str, settings: Value| {
            json!({ "isEnabled": enabled, "isBlocking": blocking, "isDeleted": false,
                    "type": { "id": id, "displayName": name }, "settings": settings })
        };
        return list(vec![
            policy(
                true,
                true,
                MINIMUM_APPROVERS,
                "Minimum approval count",
                json!({ "minimumApproverCount": 2 }),
            ),
            policy(
                true,
                true,
                BUILD,
                "Build",
                json!({ "buildDefinitionId": 5, "displayName": "ci" }),
            ),
            policy(
                true,
                true,
                REQUIRED_REVIEWERS,
                "Required reviewers",
                json!({ "requiredReviewerIds": [] }),
            ),
            policy(
                true,
                true,
                "11111111-2222-3333-4444-555555555555",
                "Comment requirements",
                json!({}),
            ),
            policy(
                false,
                true,
                BUILD,
                "Build",
                json!({ "buildDefinitionId": 6, "displayName": "disabled" }),
            ),
            policy(
                true,
                false,
                BUILD,
                "Build",
                json!({ "buildDefinitionId": 7, "displayName": "optional" }),
            ),
        ]);
    }
    let Some(path) = path.strip_prefix(REPO) else {
        return client::response().status(404);
    };
    match (post, path) {
        (false, "") => ok(json!({ "id": "5f1c-repo", "name": "demo" })),
        (false, "/refs") if query.contains("filter=heads%2Fmain") => list(vec![
            json!({ "name": "refs/heads/main", "objectId": host.head }),
            json!({ "name": "refs/heads/main-old", "objectId": "1".repeat(40) }),
        ]),
        (false, "/refs") => list(vec![]),
        (true, "/pushes") => {
            let mut stored = files.lock().unwrap();
            for change in request.data()["commits"][0]["changes"].as_array().into_iter().flatten() {
                let path = change["item"]["path"].as_str().unwrap_or_default().to_string();
                let blob = change["newContent"]["content"]
                    .as_str()
                    .map(|content| match host.corrupt_blobs {
                        true => git_blob_id(b"something else"),
                        false => git_blob_id(&STANDARD.decode(content).unwrap()),
                    });
                stored.insert(path, blob);
            }
            created(json!({
                "commits": [{ "commitId": DELIVERED, "parents": [] }],
                "refUpdates": [{ "name": request.data()["refUpdates"][0]["name"], "newObjectId": DELIVERED }],
            }))
        }
        (false, commit) if commit == format!("/commits/{DELIVERED}") => {
            let parent = if host.wrong_parent {
                "2".repeat(40)
            } else {
                host.head.clone()
            };
            ok(json!({ "commitId": DELIVERED, "parents": [parent] }))
        }
        (false, changes) if changes == format!("/commits/{DELIVERED}/changes") => {
            let mut changes: Vec<Value> = files
                .lock()
                .unwrap()
                .iter()
                .map(|(path, blob)| {
                    json!({
                        "item": { "gitObjectType": "blob", "path": path },
                        "changeType": if blob.is_some() { "edit" } else { "delete" },
                    })
                })
                .collect();
            changes.push(
                json!({ "item": { "gitObjectType": "tree", "path": "/src", "isFolder": true }, "changeType": "edit" }),
            );
            if host.extra_file {
                changes.push(
                    json!({ "item": { "gitObjectType": "blob", "path": "/azure-pipelines.yml" }, "changeType": "add" }),
                );
            }
            ok(json!({ "changeCounts": {}, "changes": changes }))
        }
        (false, "/items") => {
            let wanted = query
                .split('&')
                .find_map(|pair| pair.strip_prefix("path="))
                .unwrap_or_default()
                .replace("%2F", "/");
            if !query.split('&').any(|pair| pair == "%24format=json") {
                return client::response().status(406);
            }
            // As the reference's sample shows it, wrapped in a list.
            match files.lock().unwrap().get(&wanted) {
                Some(Some(blob)) => list(vec![
                    json!({ "objectId": blob, "gitObjectType": "blob", "path": wanted }),
                ]),
                _ => client::response().status(404),
            }
        }
        (true, "/refs") => ok(json!({ "count": 1, "value": [{ "success": true, "updateStatus": "succeeded" }] })),
        (true, "/pullrequests") => created(json!({ "pullRequestId": PULL_REQUEST, "status": "active" })),
        (false, pull) if pull == format!("/pullrequests/{PULL_REQUEST}") => match &host.pull_request {
            Some(state) => ok(state.clone()),
            None => ok(json!({ "pullRequestId": PULL_REQUEST, "status": "active" })),
        },
        (true, status) if status.ends_with("/statuses") => created(json!({ "state": "succeeded" })),
        _ => client::response().status(404).json(json!({ "message": "Not Found" })),
    }
}
