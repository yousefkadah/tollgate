//! A GitLab stand-in, like [`super::github`]: it keeps the files of the commit it was
//! asked to create and reports their blob IDs back.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use serde_json::{Value, json};
use tollgate_core::hash::git_blob_id;

pub const API: &str = "https://gitlab.test/api/v4";
pub const DELIVERED: &str = "e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1e1";
pub const MERGE_REQUEST_URL: &str = "https://gitlab.test/acme/demo/-/merge_requests/9";

/// With `corrupt`, the host reports other bytes than it was sent for every file.
pub fn fake(head: String, corrupt: bool) -> HttpFake {
    let files: Arc<Mutex<BTreeMap<String, Option<String>>>> = Arc::default();
    client::fake()
        .with("gitlab.test/api/v4/*", move |request: &Request| {
            respond(&head, corrupt, &files, request)
        })
        .prevent_stray_requests()
}

fn respond(
    head: &str,
    corrupt: bool,
    files: &Mutex<BTreeMap<String, Option<String>>>,
    request: &Request,
) -> FakeResponse {
    let url = request.url().trim_start_matches(API);
    let path = url.split('?').next().unwrap_or_default();
    let post = request.method().as_str() == "POST";
    let Some(path) = path.strip_prefix("/projects/acme%2Fdemo") else {
        return client::response().status(404);
    };
    let ok = |value: Value| client::response().json(value);

    match (post, path) {
        (false, "/repository/commits/main") => ok(json!({ "id": head })),
        (false, "/protected_branches/main") => ok(json!({ "name": "main", "code_owner_approval_required": true })),
        (true, "/repository/commits") => {
            let mut stored = files.lock().unwrap();
            for action in request.data()["actions"].as_array().into_iter().flatten() {
                let path = action["file_path"].as_str().unwrap_or_default().to_string();
                let blob = action["content"].as_str().map(|content| match corrupt {
                    true => git_blob_id(b"something else"),
                    false => git_blob_id(&STANDARD.decode(content).unwrap()),
                });
                stored.insert(path, blob);
            }
            client::response().status(201).json(json!({ "id": DELIVERED }))
        }
        (false, "/repository/compare") => {
            let diffs: Vec<Value> = files
                .lock()
                .unwrap()
                .iter()
                .map(|(path, blob)| json!({ "old_path": path, "new_path": path, "deleted_file": blob.is_none() }))
                .collect();
            ok(json!({ "diffs": diffs }))
        }
        (false, file) if file.starts_with("/repository/files/") => {
            let name = file.trim_start_matches("/repository/files/").replace("%2F", "/");
            match files.lock().unwrap().get(&name) {
                Some(Some(blob)) => ok(json!({ "file_path": name, "blob_id": blob })),
                _ => client::response().status(404),
            }
        }
        (true, "/merge_requests") => client::response()
            .status(201)
            .json(json!({ "web_url": MERGE_REQUEST_URL, "iid": 9 })),
        (true, status) if status.starts_with("/statuses/") => client::response().status(201).json(json!({})),
        (false, branch) if branch.starts_with("/repository/branches/") && request.method().as_str() == "DELETE" => {
            client::response().status(204)
        }
        _ => client::response()
            .status(404)
            .json(json!({ "message": "404 Not Found" })),
    }
}
