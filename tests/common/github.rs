//! A GitHub stand-in: the repository is a bare clone served over `file://`, and the
//! REST API is faked. The fake keeps what it was sent, so its comparison of the new
//! commit with its base reflects the tree Tollgate actually built.

use std::path::Path;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use serde_json::{Value, json};
use tollgate_core::hash::git_blob_id;

pub const API: &str = "https://api.github.test";
pub const TOKEN: &str = "ghs_test_token";
pub const DELIVERED: &str = "d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0d0";
/// The commit made on top of [`DELIVERED`].
pub const UPDATED: &str = "d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1d1";
pub const PULL_URL: &str = "https://github.test/acme/demo/pull/5";

#[derive(Clone, Default)]
pub struct Github {
    pub head: String,
    /// The issue `acme/demo#7`.
    pub issue_body: String,
    /// The host answers every stored blob with another file's ID.
    pub corrupt_blobs: bool,
    /// The host's comparison lists a file no one approved.
    pub extra_file: bool,
    /// The host's comparison lists the second of these paths as moved from the first, as it
    /// does when their contents are alike.
    pub moved: Option<(&'static str, &'static str)>,
    /// What the host says when it won't tell its branch rules.
    pub rules_refusal: Option<&'static str>,
    /// The open pull request: `pull`, `check_runs`, `runs`, `jobs`, `log`, `statuses`, `comments` and
    /// `reviews`, as the API answers with them.
    pub request: Arc<Mutex<Value>>,
}

/// The host's copy of the repository, set up as `acme/demo` under `host`.
pub fn host_repository(source: &Path, host: &Path) -> String {
    let bare = host.join("acme/demo.git");
    std::fs::create_dir_all(bare.parent().unwrap()).unwrap();
    super::git(
        host,
        &[
            "clone",
            "--quiet",
            "--bare",
            source.to_str().unwrap(),
            bare.to_str().unwrap(),
        ],
    );
    super::git(&bare, &["config", "uploadpack.allowAnySHA1InWant", "true"]);
    super::git_output(source, &["rev-parse", "HEAD"])
}

pub fn fake(github: Github) -> HttpFake {
    let tree: Arc<Mutex<Vec<Value>>> = Arc::default();
    client::fake()
        .with("api.github.test/*", move |request: &Request| {
            respond(&github, &tree, request)
        })
        .prevent_stray_requests()
}

fn respond(github: &Github, tree: &Mutex<Vec<Value>>, request: &Request) -> FakeResponse {
    let path = request
        .url()
        .trim_start_matches(API)
        .split('?')
        .next()
        .unwrap_or_default()
        .to_string();
    let post = request.method().as_str() == "POST";
    let Some(path) = path.strip_prefix("/repos/acme/demo") else {
        return client::response().status(404);
    };
    let ok = |value: Value| client::response().json(value);
    let created = |value: Value| client::response().status(201).json(value);

    match (post, path) {
        (false, "/commits/main") => ok(json!({ "sha": github.head })),
        (false, "/rules/branches/main") if github.rules_refusal.is_some() => client::response()
            .status(403)
            .json(json!({ "message": github.rules_refusal })),
        (false, "/rules/branches/main") => ok(json!([
            { "type": "pull_request", "parameters": { "required_approving_review_count": 2, "require_code_owner_review": true } },
            { "type": "required_status_checks", "parameters": { "required_status_checks": [{ "context": "ci" }] } },
            { "type": "non_fast_forward" },
        ])),
        (false, "/issues/7") => ok(json!({
            "html_url": "https://github.test/acme/demo/issues/7",
            "title": "Fix add",
            "body": github.issue_body,
            "user": { "login": "octo" },
        })),
        (true, "/issues/7/comments") => created(json!({ "id": 1 })),
        (true, "/git/blobs") => {
            let content = STANDARD
                .decode(request.data()["content"].as_str().unwrap_or_default())
                .unwrap();
            let sha = if github.corrupt_blobs {
                git_blob_id(b"something else")
            } else {
                git_blob_id(&content)
            };
            created(json!({ "sha": sha }))
        }
        (false, commit) if commit.starts_with("/git/commits/") => ok(json!({ "tree": { "sha": "base-tree" } })),
        (true, "/git/trees") => {
            *tree.lock().unwrap() = request.data()["tree"].as_array().cloned().unwrap_or_default();
            created(json!({ "sha": "new-tree" }))
        }
        (true, "/git/commits") if request.data()["parents"] == json!([DELIVERED]) => created(json!({ "sha": UPDATED })),
        (true, "/git/commits") => created(json!({ "sha": DELIVERED })),
        _ if request.method().as_str() == "PATCH" && path.starts_with("/git/refs/heads/tollgate/run-") => {
            ok(json!({ "ref": path.trim_start_matches("/git/") }))
        }
        (false, path) if answered(github, path).is_some() => match answered(github, path).unwrap() {
            Value::String(text) => client::response().body(text),
            Value::Null => client::response()
                .status(403)
                .json(json!({ "message": "Resource not accessible by integration" })),
            answer => ok(answer),
        },
        (false, compare) if compare.starts_with("/compare/") => {
            let mut files: Vec<Value> = tree
                .lock()
                .unwrap()
                .iter()
                .map(|entry| match entry["sha"].as_str() {
                    Some(sha) => json!({ "filename": entry["path"], "status": "modified", "sha": sha }),
                    None => json!({ "filename": entry["path"], "status": "removed", "sha": Value::Null }),
                })
                .collect();
            if let Some((from, to)) = github.moved {
                files.retain(|file| file["status"] != "removed");
                for file in files.iter_mut().filter(|file| file["filename"] == to) {
                    file["status"] = "renamed".into();
                    file["previous_filename"] = from.into();
                }
            }
            if github.extra_file {
                files.push(
                    json!({ "filename": ".github/workflows/x.yml", "status": "added", "sha": git_blob_id(b"x") }),
                );
            }
            ok(json!({ "files": files }))
        }
        (true, "/git/refs") => created(json!({ "ref": "refs/heads/x" })),
        (true, "/pulls") => created(json!({ "html_url": PULL_URL, "number": 5 })),
        (true, status) if status.starts_with("/statuses/") => created(json!({})),
        _ => client::response().status(404).json(json!({ "message": "Not Found" })),
    }
}

/// What the open pull request's own pages say, if the test set one up.
fn answered(github: &Github, path: &str) -> Option<Value> {
    let request = github.request.lock().unwrap();
    let key = match path {
        "/pulls/5" => "pull",
        "/pulls/5/comments" => "comments",
        "/pulls/5/reviews" => "reviews",
        path if path.ends_with("/check-runs") => "check_runs",
        path if path.ends_with("/status") => "statuses",
        path if path.starts_with("/actions/jobs/") => "log",
        "/actions/runs" => "runs",
        "/actions/runs/8/jobs" => "jobs",
        _ => return None,
    };
    request.get(key).cloned()
}
