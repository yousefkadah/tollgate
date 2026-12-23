//! A Bitbucket Cloud stand-in, like [`super::azure_devops`]: the repository is a bare clone
//! served over `file://`, and the REST API is faked. The fake parses the multipart upload
//! as Bitbucket's reference describes it, keeps the files of the commit, and serves them
//! back.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use app::models::{CodeHost, Integration, Organization, Project, Provider};
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::model::create;
use serde_json::{Value, json};

use super::{IMAGE, Scratch, demo_repo, git, git_output, unique_dir};

pub const API: &str = "https://api.bitbucket.test/2.0";
pub const TOKEN: &str = "bb_test_token";
pub const DELIVERED: &str = "b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0";
pub const PULL_REQUEST: u64 = 7;
pub const PULL_URL: &str = "https://bitbucket.test/acme/demo/pull-requests/7";
const REPO: &str = "/repositories/acme/demo";

#[derive(Clone, Default)]
pub struct Bitbucket {
    pub head: String,
    /// The host serves every stored file with other bytes.
    pub corrupt_blobs: bool,
    /// The host's diffstat lists a file no one approved.
    pub extra_file: bool,
    /// The host built the commit on another parent than the base.
    pub wrong_parent: bool,
    /// The host ignores `x-attributes`, so every file is stored as a regular file.
    pub drop_attributes: bool,
    /// The diffstat's `attributes` is a list, as the reference's prose says, rather
    /// than a single string, as its schema says.
    pub attributes_as_list: bool,
    /// How the pull request ended, as `GET pullrequests/7` reports it.
    pub pull_request: Option<Value>,
}

/// One file of the uploaded commit: its bytes, or `None` once deleted, and whether it is
/// executable.
type Stored = BTreeMap<String, (Option<Vec<u8>>, bool)>;

/// A project on Bitbucket (`acme/demo`), its repository under `scratch`. Returns it with
/// the host's head commit.
pub async fn project(organization: &Organization, scratch: &mut Scratch) -> laravel::Result<(Project, String)> {
    let repo = demo_repo(scratch);
    let host = scratch.keep(unique_dir("bitbucket"));
    std::fs::create_dir_all(host.join("acme"))?;
    let bare = host.join("acme/demo.git");
    git(
        &host,
        &[
            "clone",
            "--quiet",
            "--bare",
            repo.to_str().unwrap(),
            bare.to_str().unwrap(),
        ],
    );
    git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
    let head = git_output(&repo, &["rev-parse", "HEAD"]);
    let account = create!(Integration {
        organization_id: organization.id,
        provider: Provider::Bitbucket,
        settings: json!({ "url": format!("file://{}", host.display()), "api_url": API }),
        token: TOKEN,
    })
    .await?;
    let project = create!(Project {
        organization_id: organization.id,
        name: "demo",
        code_host: CodeHost::Bitbucket,
        integration_id: Some(account.id),
        repo: "acme/demo",
        default_branch: "main",
        data_class: "internal",
        image: IMAGE,
        agent_command: vec!["true".to_string()],
    })
    .await?;
    Ok((project, head))
}

pub fn fake(host: Bitbucket) -> HttpFake {
    let files: Arc<Mutex<Option<Stored>>> = Arc::default();
    client::fake()
        .with("api.bitbucket.test/2.0/*", move |request: &Request| {
            respond(&host, &files, request)
        })
        .prevent_stray_requests()
}

fn respond(host: &Bitbucket, files: &Mutex<Option<Stored>>, request: &Request) -> FakeResponse {
    let url = request.url().trim_start_matches(API);
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    if !request.has_header("authorization", &format!("Bearer {TOKEN}")) {
        return client::response().status(401);
    }
    let method = request.method().as_str();
    let ok = |value: Value| client::response().json(value);
    let not_found = || client::response().status(404).json(json!({ "type": "error" }));
    let Some(path) = path.strip_prefix(REPO) else {
        return not_found();
    };
    let delivered = files.lock().unwrap().is_some();
    match (method, path) {
        ("GET", "/refs/branches/main") => ok(json!({ "name": "main", "target": { "hash": host.head } })),
        ("GET", branch) if branch.starts_with("/refs/branches/tollgate-run-") && delivered => {
            ok(json!({ "name": branch.trim_start_matches("/refs/branches/"), "target": { "hash": DELIVERED } }))
        }
        ("GET", "/branch-restrictions") => ok(json!({
            "pagelen": 100,
            "values": [
                { "kind": "require_approvals_to_merge", "branch_match_kind": "glob", "pattern": "main", "value": 2 },
                { "kind": "require_passing_builds_to_merge", "branch_match_kind": "glob", "pattern": "ma*", "value": 1 },
                { "kind": "require_tasks_to_be_completed", "branch_match_kind": "glob", "pattern": "*" },
                { "kind": "require_approvals_to_merge", "branch_match_kind": "glob", "pattern": "release/*", "value": 5 },
                { "kind": "push", "branch_match_kind": "glob", "pattern": "main" },
                { "kind": "require_all_comments_resolved", "branch_match_kind": "branching_model", "branch_type": "production" },
            ],
        })),
        ("POST", "/src") => {
            let Some(stored) = upload(request, host) else {
                return client::response().status(400).json(json!({ "type": "error" }));
            };
            let wanted = ["branch=tollgate-run-", "parents="];
            if !wanted
                .iter()
                .all(|field| stored.1.iter().any(|meta| meta.starts_with(field)))
                || !stored.1.contains(&format!("parents={}", host.head))
            {
                return client::response().status(400).json(json!({ "type": "error" }));
            }
            *files.lock().unwrap() = Some(stored.0);
            client::response().status(201)
        }
        ("GET", commit) if commit == format!("/commit/{DELIVERED}") => {
            let parent = if host.wrong_parent {
                "2".repeat(40)
            } else {
                host.head.clone()
            };
            ok(json!({ "hash": DELIVERED, "parents": [{ "hash": parent }] }))
        }
        ("GET", commit) if commit == format!("/commit/{}", &DELIVERED[..12]) => ok(json!({ "hash": DELIVERED })),
        ("GET", diffstat) if diffstat == format!("/diffstat/{DELIVERED}") => {
            if !query.contains("renames=false") {
                return client::response().status(400);
            }
            let stored = files.lock().unwrap().clone().unwrap_or_default();
            let attributes = |executable: bool| match (executable, host.attributes_as_list) {
                (true, true) => json!(["executable"]),
                (false, true) => json!([]),
                (true, false) => json!("executable"),
                (false, false) => Value::Null,
            };
            let mut values: Vec<Value> = stored
                .iter()
                .map(|(path, (content, executable))| match content {
                    Some(_) => json!({ "status": "modified", "old": { "path": path },
                                       "new": { "path": path, "attributes": attributes(*executable) } }),
                    None => json!({ "status": "removed", "old": { "path": path }, "new": null }),
                })
                .collect();
            if host.extra_file {
                values.push(json!({ "status": "added", "old": null, "new": { "path": "bitbucket-pipelines.yml" } }));
            }
            ok(json!({ "pagelen": 5000, "values": values }))
        }
        ("GET", file) if file.starts_with(&format!("/src/{DELIVERED}/")) => {
            let wanted = file
                .trim_start_matches(&format!("/src/{DELIVERED}/"))
                .replace("%2E", ".");
            match files
                .lock()
                .unwrap()
                .as_ref()
                .and_then(|stored| stored.get(&wanted).cloned())
            {
                Some((Some(_), _)) if host.corrupt_blobs => client::response().body("something else"),
                Some((Some(content), _)) => client::response().body(content),
                _ => not_found(),
            }
        }
        ("DELETE", branch) if branch.starts_with("/refs/branches/tollgate-run-") => client::response().status(204),
        ("POST", "/pullrequests") => client::response().status(201).json(json!({
            "id": PULL_REQUEST,
            "state": "OPEN",
            "draft": true,
            "links": { "html": { "href": PULL_URL } },
        })),
        ("GET", pull) if pull == format!("/pullrequests/{PULL_REQUEST}") => match &host.pull_request {
            Some(state) => ok(state.clone()),
            None => ok(json!({ "id": PULL_REQUEST, "state": "OPEN" })),
        },
        ("POST", status) if status.ends_with("/statuses/build") => client::response().status(201).json(json!({})),
        _ => not_found(),
    }
}

/// The files of a multipart upload to `/src`, and its other fields as `name=value`.
fn upload(request: &Request, host: &Bitbucket) -> Option<(Stored, Vec<String>)> {
    let boundary = request
        .header("content-type")?
        .strip_prefix("multipart/form-data; boundary=")?
        .to_string();
    let body = request.body();
    let delimiter = format!("--{boundary}");
    let mut stored = Stored::new();
    let mut meta = Vec::new();
    let mut deleted = Vec::new();
    for part in split(body, delimiter.as_bytes()).into_iter().skip(1) {
        if part.starts_with(b"--") {
            break;
        }
        let part = part.strip_prefix(b"\r\n")?.strip_suffix(b"\r\n")?;
        let end = part.windows(4).position(|window| window == b"\r\n\r\n")?;
        let headers = String::from_utf8(part[..end].to_vec()).ok()?;
        let content = part[end + 4..].to_vec();
        let disposition = headers
            .lines()
            .find_map(|line| line.strip_prefix("Content-Disposition: form-data; "))?;
        let name = parameter(disposition, "name")?;
        if parameter(disposition, "filename").is_some() {
            let executable =
                !host.drop_attributes && parameter(disposition, "x-attributes").as_deref() == Some("executable");
            stored.insert(name.trim_start_matches('/').to_string(), (Some(content), executable));
        } else if name == "files" {
            deleted.push(String::from_utf8(content).ok()?.trim_start_matches('/').to_string());
        } else {
            meta.push(format!("{name}={}", String::from_utf8(content).ok()?));
        }
    }
    for path in deleted {
        stored.entry(path).or_insert((None, false));
    }
    Some((stored, meta))
}

fn split<'a>(body: &'a [u8], delimiter: &[u8]) -> Vec<&'a [u8]> {
    let mut parts = Vec::new();
    let mut rest = body;
    while let Some(at) = rest.windows(delimiter.len()).position(|window| window == delimiter) {
        parts.push(&rest[..at]);
        rest = &rest[at + delimiter.len()..];
    }
    parts.push(rest);
    parts
}

fn parameter(disposition: &str, name: &str) -> Option<String> {
    disposition.split("; ").find_map(|pair| {
        let value = pair.strip_prefix(name)?.strip_prefix('=')?;
        Some(value.trim_matches('"').to_string())
    })
}
