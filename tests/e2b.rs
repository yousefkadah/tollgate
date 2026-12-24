//! Agents and checks in E2B's cloud. The driver lives in the trust core; these tests run
//! it against a stand-in E2B that speaks E2B's API but runs each sandbox as a BusyBox
//! container, so its setup, permissions, tar and timeouts are real. They also check the
//! HTTP transport against E2B's wire format, that only rules naming e2b let code go
//! there, and, when a real E2B account is configured, run a command in a real sandbox.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::runs::{self, NewRun};
use app::config::tollgate::Tollgate;
use app::models::{Organization, Role, RuleDocument, RunMode};
use app::support::e2b;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::Method as HttpMethod;
use laravel::http::client::{self, Request as Sent};
use laravel::task;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tollgate_core::bundle::Bundle;
use tollgate_core::sandbox::e2b::{Body, Method, Reply, Request, Transport};
use tollgate_core::sandbox::{E2bSandbox, Exit, Image, Network, RunSpec, Sandbox, Secret};

use common::{IMAGE, Scratch, active_rules, demo_repo, docker_ready, member, org_rules, project, unique_dir};

const TEMPLATE: &str = "tollgate-busybox";

/// A stand-in for E2B that keeps each sandbox as a BusyBox container: the control-plane
/// API creates and kills them, and envd's file and process calls reach into them.
#[derive(Default)]
struct DockerE2b {
    sandboxes: Mutex<BTreeMap<String, String>>,
    created: Mutex<Vec<String>>,
    bodies: Mutex<Vec<Value>>,
    /// Whether the template gives everyone `sudo` without a password, as E2B's does
    /// for its own `user`.
    sudo: bool,
}

static NEXT: AtomicU32 = AtomicU32::new(0);

impl DockerE2b {
    fn gone(&self) -> bool {
        self.created.lock().unwrap().iter().all(|name| {
            !Command::new("docker")
                .args(["inspect", name])
                .output()
                .is_ok_and(|output| output.status.success())
        })
    }

    /// The sandbox an envd request is for, after checking its access token.
    fn sandbox(&self, request: &Request) -> String {
        let host = request
            .url
            .strip_prefix("https://49983-")
            .unwrap()
            .split('/')
            .next()
            .unwrap();
        let id = host.strip_suffix(".e2b.test").unwrap().to_string();
        let token = self
            .sandboxes
            .lock()
            .unwrap()
            .get(&id)
            .cloned()
            .expect("a live sandbox");
        assert_eq!(header(request, "x-access-token"), Some(token.as_str()));
        id
    }

    fn create(&self, request: &Request, reply: &mut dyn Reply) -> tollgate_core::Result<()> {
        assert_eq!(header(request, "x-api-key"), Some("e2b-key"));
        let Body::Json(text) = &request.body else {
            panic!("create takes JSON")
        };
        let body: Value = serde_json::from_str(text).unwrap();
        assert_eq!(body["templateID"], TEMPLATE);
        assert_eq!(body["network"]["denyOut"], json!(["0.0.0.0/0"]));
        self.bodies.lock().unwrap().push(body);
        let id = format!(
            "tollgate-e2b-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        );
        self.created.lock().unwrap().push(id.clone());
        docker(&[
            "run",
            "-d",
            "--rm",
            "--network",
            "none",
            "--name",
            &id,
            IMAGE,
            "sleep",
            "600",
        ]);
        if self.sudo {
            docker(&[
                "exec",
                &id,
                "sh",
                "-c",
                "printf '#!/bin/sh\\nexit 0\\n' > /bin/sudo && chmod 755 /bin/sudo",
            ]);
        }
        let token = format!("envd-{id}");
        self.sandboxes.lock().unwrap().insert(id.clone(), token.clone());
        reply.status(201)?;
        let answer = json!({ "sandboxID": id, "templateID": TEMPLATE, "clientID": "c", "envdVersion": "0.5.7", "envdAccessToken": token, "domain": "e2b.test" });
        reply.chunk(answer.to_string().as_bytes())
    }

    fn upload(&self, request: &Request, reply: &mut dyn Reply) -> tollgate_core::Result<()> {
        let id = self.sandbox(request);
        let path = file_path(request);
        let Body::File(bytes) = &request.body else {
            panic!("uploads are files")
        };
        let mut child = Command::new("docker")
            .args(["exec", "-i", &id, "sh", "-c", r#"cat > "$1""#, "sh", &path])
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(bytes).unwrap();
        assert!(child.wait().unwrap().success());
        reply.status(200)?;
        reply.chunk(json!([{ "path": path, "type": "file" }]).to_string().as_bytes())
    }

    fn download(&self, request: &Request, reply: &mut dyn Reply) -> tollgate_core::Result<()> {
        let id = self.sandbox(request);
        let mut child = Reaped(
            Command::new("docker")
                .args(["exec", &id, "cat", &file_path(request)])
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        reply.status(200)?;
        let mut stdout = child.0.stdout.take().unwrap();
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            let read = stdout.read(&mut buffer).unwrap();
            if read == 0 {
                break;
            }
            reply.chunk(&buffer[..read])?;
        }
        child.0.wait().unwrap();
        Ok(())
    }

    fn start(&self, request: &Request, reply: &mut dyn Reply) -> tollgate_core::Result<()> {
        let id = self.sandbox(request);
        assert_eq!(header(request, "e2b-sandbox-id"), Some(id.as_str()));
        let Body::Connect(bytes) = &request.body else {
            panic!("Start takes a Connect stream")
        };
        assert_eq!(bytes[0], 0);
        assert_eq!(
            u32::from_be_bytes(bytes[1..5].try_into().unwrap()) as usize,
            bytes.len() - 5
        );
        let message: Value = serde_json::from_slice(&bytes[5..]).unwrap();
        assert_eq!(message["stdin"], false);
        let user = header(request, "authorization")
            .and_then(|value| value.strip_prefix("Basic "))
            .map(|encoded| String::from_utf8(STANDARD.decode(encoded).unwrap()).unwrap())
            .and_then(|pair| pair.strip_suffix(':').map(str::to_string))
            .expect("a user");
        let process = &message["process"];
        let mut command = Command::new("docker");
        command.args(["exec", "-u", &user, "-w", process["cwd"].as_str().unwrap()]);
        for (name, value) in process["envs"].as_object().unwrap() {
            command.args(["-e", &format!("{name}={}", value.as_str().unwrap())]);
        }
        command.arg(&id).arg(process["cmd"].as_str().unwrap());
        command.args(
            process["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|arg| arg.as_str().unwrap()),
        );
        let mut child = Reaped(
            command
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let (sender, output) = mpsc::channel();
        for (name, mut stream) in [
            (
                "stdout",
                Box::new(child.0.stdout.take().unwrap()) as Box<dyn Read + Send>,
            ),
            ("stderr", Box::new(child.0.stderr.take().unwrap())),
        ] {
            let sender = sender.clone();
            std::thread::spawn(move || {
                let mut buffer = vec![0u8; 4096];
                while let Ok(read @ 1..) = stream.read(&mut buffer) {
                    let _ = sender.send((name, buffer[..read].to_vec()));
                }
            });
        }
        drop(sender);

        reply.status(200)?;
        let send = |reply: &mut dyn Reply, event: Value| reply.chunk(&frame(0, &json!({ "event": event })));
        send(reply, json!({ "start": { "pid": 7 } }))?;
        loop {
            match output.recv_timeout(Duration::from_millis(50)) {
                Ok((name, bytes)) => send(reply, json!({ "data": { name: STANDARD.encode(bytes) } }))?,
                Err(RecvTimeoutError::Timeout) => send(reply, json!({ "keepalive": {} }))?,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        let status = child.0.wait().unwrap();
        let end = match status.code() {
            Some(code) => json!({ "exitCode": code, "exited": true, "status": format!("exit status {code}") }),
            None => json!({ "exited": false, "status": "signal: killed" }),
        };
        send(reply, json!({ "end": end }))?;
        reply.chunk(&frame(2, &json!({})))
    }
}

impl Transport for DockerE2b {
    fn send(&self, request: &Request, reply: &mut dyn Reply) -> tollgate_core::Result<()> {
        let url = request.url.as_str();
        match request.method {
            Method::Post if url == "https://api.e2b.test/v2/sandboxes" => self.create(request, reply),
            Method::Delete => {
                assert_eq!(header(request, "x-api-key"), Some("e2b-key"));
                let id = url.strip_prefix("https://api.e2b.test/sandboxes/").unwrap();
                self.sandboxes.lock().unwrap().remove(id);
                docker(&["rm", "-f", id]);
                reply.status(204)
            }
            Method::Post if url.ends_with("/process.Process/Start") => self.start(request, reply),
            Method::Post if url.contains("/files?") => self.upload(request, reply),
            Method::Get if url.contains("/files?") => self.download(request, reply),
            _ => panic!("the stand-in E2B wasn't expecting {request:?}"),
        }
    }
}

/// A `docker exec` killed and reaped however the stand-in's answer ends, as envd stops a
/// process whose stream the driver walks away from.
struct Reaped(Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
    request
        .headers
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.expose())
}

fn file_path(request: &Request) -> String {
    let query = request.url.split_once('?').unwrap().1;
    assert!(query.ends_with("&username=root"), "{query}");
    query
        .strip_prefix("path=")
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string()
}

fn frame(flags: u8, message: &Value) -> Vec<u8> {
    let text = message.to_string();
    let mut out = vec![flags];
    out.extend_from_slice(&(text.len() as u32).to_be_bytes());
    out.extend_from_slice(text.as_bytes());
    out
}

fn docker(args: &[&str]) {
    let output = Command::new("docker").args(args).output().unwrap();
    assert!(
        output.status.success(),
        "docker {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn in_docker(e2b: &Arc<DockerE2b>) -> E2bSandbox {
    E2bSandbox::new(e2b.clone(), Secret::new("e2b-key"), "e2b.test")
        .unwrap()
        .with_template(&Image::pinned(IMAGE).unwrap(), TEMPLATE)
        .unwrap()
}

fn work_tree(scratch: &mut Scratch) -> std::path::PathBuf {
    let work = scratch.keep(unique_dir("e2b-work"));
    for (path, text) in [
        ("src/lib.rs", "pub fn add(a: i32, b: i32) -> i32 { a - b }\n"),
        ("tests/add.rs", "assert_eq!(add(2, 2), 4);\n"),
        (".github/CODEOWNERS", "* @acme/everyone\n"),
        ("README.md", "demo\n"),
    ] {
        fs::create_dir_all(work.join(path).parent().unwrap()).unwrap();
        fs::write(work.join(path), text).unwrap();
    }
    work
}

fn spec(work: &Path, script: &str) -> RunSpec {
    let mut spec = RunSpec::new(Image::pinned(IMAGE).unwrap(), work, &["sh", "-c", script]);
    spec.read_only = vec![".github/CODEOWNERS".into(), "tests".into()];
    spec.timeout = Duration::from_secs(60);
    spec
}

async fn run(sandbox: E2bSandbox, spec: RunSpec) -> tollgate_core::Result<tollgate_core::sandbox::Outcome> {
    task::spawn_blocking(move || sandbox.run(&spec)).await.unwrap()
}

// An agent in E2B runs as the agent's user with the ticket on its input, and everything
// it changes comes back into the work tree: edits, deletions, new files, symlinks and
// execute bits. The sandbox is gone afterwards.
#[laravel::test]
async fn an_agents_changes_in_e2b_come_back_into_the_work_tree(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let work = work_tree(&mut scratch);
    let e2b = Arc::new(DockerE2b::default());
    let script = r#"set -e
cat > ticket.txt
printf 'pub fn add(a: i32, b: i32) -> i32 { a + b }\n' > src/lib.rs
rm README.md
ln -s src/lib.rs link
printf '#!/bin/sh\n' > run.sh
chmod +x run.sh
printf '%s %s %s' "$(id -un)" "$(pwd)" "$TOLLGATE_MODE""#;
    let mut spec = spec(&work, script);
    spec.input = "Fix add".into();
    spec.env.insert("TOLLGATE_MODE".into(), "build".into());
    let outcome = run(in_docker(&e2b), spec).await?;

    assert_eq!(
        outcome.exit,
        Exit::Code(0),
        "{}",
        String::from_utf8_lossy(&outcome.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout),
        "tollgate /work build",
        "setup made the agent's user"
    );
    assert_eq!(fs::read_to_string(work.join("ticket.txt"))?, "Fix add");
    assert!(fs::read_to_string(work.join("src/lib.rs"))?.contains("a + b"));
    assert!(!work.join("README.md").exists());
    assert_eq!(fs::read_link(work.join("link"))?.to_str(), Some("src/lib.rs"));
    assert!(fs::metadata(work.join("run.sh"))?.permissions().mode() & 0o111 != 0);
    assert_eq!(
        fs::read_to_string(work.join("tests/add.rs"))?,
        "assert_eq!(add(2, 2), 4);\n"
    );
    assert!(e2b.gone(), "the sandbox is killed");
    Ok(())
}

// Read-only paths are root's in the sandbox: the agent can't write, delete or rename
// them, whether a whole directory or one file in a directory it may change.
#[laravel::test]
async fn read_only_paths_hold_in_e2b(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let work = work_tree(&mut scratch);
    let e2b = Arc::new(DockerE2b::default());
    let script = r#"
printf x > tests/add.rs 2>/dev/null || echo write
rm -f tests/add.rs 2>/dev/null; [ -e tests/add.rs ] && echo delete
mv tests elsewhere 2>/dev/null || echo rename
mv .github elsewhere 2>/dev/null || echo ancestor
printf x > .github/CODEOWNERS 2>/dev/null || echo file
rm -f .github/CODEOWNERS 2>/dev/null; [ -e .github/CODEOWNERS ] && echo file-delete
mv .github/CODEOWNERS .github/gone 2>/dev/null || echo file-rename
printf ok > .github/new.yml && echo beside
"#;
    let outcome = run(in_docker(&e2b), spec(&work, script)).await?;
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout)
            .split_whitespace()
            .collect::<Vec<_>>(),
        [
            "write",
            "delete",
            "rename",
            "ancestor",
            "file",
            "file-delete",
            "file-rename",
            "beside"
        ]
    );
    assert_eq!(
        fs::read_to_string(work.join("tests/add.rs"))?,
        "assert_eq!(add(2, 2), 4);\n"
    );
    assert_eq!(
        fs::read_to_string(work.join(".github/CODEOWNERS"))?,
        "* @acme/everyone\n"
    );
    assert_eq!(fs::read_to_string(work.join(".github/new.yml"))?, "ok");
    assert!(e2b.gone());
    Ok(())
}

// A command past its timeout is stopped and its sandbox killed; a tree holding a FIFO
// is refused, as the manifest scan refuses one, and leaves the work tree as it was.
#[laravel::test]
async fn timeouts_and_special_files_stop_an_e2b_run(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let work = work_tree(&mut scratch);
    let e2b = Arc::new(DockerE2b::default());
    let mut slow = spec(&work, "sleep 30");
    slow.timeout = Duration::from_secs(2);
    assert_eq!(run(in_docker(&e2b), slow).await?.exit, Exit::TimedOut);
    assert!(e2b.gone());

    let error = run(
        in_docker(&e2b),
        spec(&work, "mkfifo pipe && printf changed > README.md"),
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("special files"), "{error}");
    assert_eq!(fs::read_to_string(work.join("README.md"))?, "demo\n");
    assert!(!work.join("pipe").exists());
    assert!(e2b.gone());
    Ok(())
}

// A template whose agent user can become root without a password would void the
// read-only paths, so the run is refused before the command starts.
#[laravel::test]
async fn a_template_whose_agent_can_become_root_is_refused(_app: Application) -> laravel::Result<()> {
    if !docker_ready() {
        return Ok(());
    }
    let mut scratch = Scratch::new();
    let work = work_tree(&mut scratch);
    let e2b = Arc::new(DockerE2b {
        sudo: true,
        ..DockerE2b::default()
    });
    let error = run(in_docker(&e2b), spec(&work, "printf changed > README.md"))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("can become root with sudo"), "{error}");
    assert_eq!(fs::read_to_string(work.join("README.md"))?, "demo\n");
    assert!(e2b.gone());
    Ok(())
}

fn e2b_app() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "e2b")
        .with_env("TOLLGATE_E2B_API_KEY", "e2b-key")
        .with_env("TOLLGATE_E2B_DOMAIN", "e2b.test")
        .with_env("TOLLGATE_E2B_TEMPLATES", format!("{IMAGE}={TEMPLATE}"))
        .create()
}

fn connect(events: &[Value]) -> String {
    let mut stream = Vec::new();
    for event in events {
        stream.extend(frame(0, &json!({ "event": event })));
    }
    stream.extend(frame(2, &json!({})));
    String::from_utf8(stream).unwrap()
}

// The application's transport speaks E2B's API as the driver means it: the API key to
// the control plane, the access token and user to envd, the tree as a multipart upload,
// the process as a Connect stream, and a kill at the end.
#[laravel::test(app = e2b_app)]
async fn the_http_transport_speaks_e2bs_api(_app: Application) -> laravel::Result<()> {
    let mut scratch = Scratch::new();
    let work = work_tree(&mut scratch);
    let after = scratch.keep(unique_dir("e2b-after"));
    fs::create_dir_all(after.join("src"))?;
    fs::write(
        after.join("src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n",
    )?;
    let returned = String::from_utf8(Bundle::tree(&after)?.to_tar()?).unwrap();
    let done = || connect(&[json!({ "start": { "pid": 1 } }), json!({ "end": { "exited": true } })]);
    let agent = connect(&[
        json!({ "start": { "pid": 2 } }),
        json!({ "data": { "stdout": STANDARD.encode("fixed\n") } }),
        json!({ "end": { "exited": true } }),
    ]);
    let http = client::fake()
        .with(
            "api.e2b.test/v2/sandboxes",
            client::response().status(201).json(json!({
                "sandboxID": "sbx-1", "templateID": TEMPLATE, "clientID": "c", "envdVersion": "0.5.7",
                "envdAccessToken": "envd-secret", "trafficAccessToken": "traffic-secret", "domain": "e2b.test",
            })),
        )
        .with("api.e2b.test/sandboxes/sbx-1", client::response().status(204))
        .with(
            "49983-sbx-1.e2b.test/process.Process/Start",
            client::sequence()
                .push(client::response().body(done()))
                .push(client::response().body(done()))
                .push(client::response().body(agent))
                .push(client::response().body(done())),
        )
        .with("49983-sbx-1.e2b.test/files*", move |request: &Sent| {
            if request.method() == HttpMethod::GET {
                client::response().body(returned.clone())
            } else {
                client::response().json(json!([]))
            }
        })
        .prevent_stray_requests();

    let settings = laravel::config().section::<Tollgate>().clone();
    let sandbox = e2b::sandbox(&settings)?;
    let mut spec = RunSpec::new(Image::pinned(IMAGE)?, &work, &["fix"]);
    spec.input = "Fix add".into();
    let outcome = run(sandbox, spec).await?;
    assert_eq!(outcome.exit, Exit::Code(0));
    assert_eq!(outcome.stdout, b"fixed\n");
    assert!(fs::read_to_string(work.join("src/lib.rs"))?.contains("a + b"));
    assert!(!work.join("README.md").exists());

    http.assert_sent(|request| {
        request.method() == HttpMethod::POST
            && request.url() == "https://api.e2b.test/v2/sandboxes"
            && request.has_header("x-api-key", "e2b-key")
            && request.json::<Value>().is_ok_and(|body| {
                body["templateID"] == TEMPLATE
                    && body["allow_internet_access"] == false
                    && body["network"]["allowPublicTraffic"] == false
            })
    });
    http.assert_sent(|request| {
        request.url() == "https://49983-sbx-1.e2b.test/files?path=/tmp/tollgate-tree.tar&username=root"
            && request.has_file("file", "file")
            && request.has_header("x-access-token", "envd-secret")
            && request.has_header("e2b-traffic-access-token", "traffic-secret")
    });
    http.assert_sent(|request| {
        request.url() == "https://49983-sbx-1.e2b.test/process.Process/Start"
            && request.has_header("content-type", "application/connect+json")
            && request.has_header("authorization", "Basic dG9sbGdhdGU6")
            && request.has_header("x-access-token", "envd-secret")
            && request.body().len() > 5
    });
    http.assert_sent(|request| {
        request.method() == HttpMethod::DELETE
            && request.url() == "https://api.e2b.test/sandboxes/sbx-1"
            && request.has_header("x-api-key", "e2b-key")
    });
    Ok(())
}

fn build() -> NewRun {
    NewRun {
        ticket: "Fix add".into(),
        mode: RunMode::Build,
        agent: "command".into(),
        base_ref: None,
        ticket_source: None,
        improvement: None,
        by_itself: None,
        team: None,
        tests_first: false,
        security: Vec::new(),
    }
}

// Code goes to E2B only where the rules name e2b: rules that restrict nothing, or name
// only Docker sandboxes, keep a run from starting there at all.
#[laravel::test(app = e2b_app)]
async fn code_goes_to_e2b_only_where_the_rules_name_it(_app: Application) -> laravel::Result<()> {
    let _http = client::fake().prevent_stray_requests();
    let mut scratch = Scratch::new();
    for (sandboxes, accepted) in [
        (vec![], false),
        (vec!["gvisor"], false),
        (vec!["e2b"], true),
        (vec!["kata", "e2b"], true),
    ] {
        let organization = Organization::factory().create().await?;
        let engineer = member(&organization, Role::Engineer).await?;
        let repo = demo_repo(&mut scratch);
        let project = project(&organization, &repo, &["true"]).await?;
        let rules = RuleDocument {
            sandboxes: sandboxes.iter().map(|s| s.to_string()).collect(),
            ..org_rules()
        };
        active_rules(&organization, rules).await?;
        let submitted = runs::submit(&project, &engineer, build()).await;
        assert_eq!(
            submitted.is_ok(),
            accepted,
            "{sandboxes:?}: {:?}",
            submitted.err().map(|e| e.to_string())
        );
        if !accepted {
            let refusal = submitted.unwrap_err().to_string();
            assert!(refusal.contains("e2b"), "{refusal}");
        }
    }
    Ok(())
}

fn misconfigured() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "e2b")
        .with_env("TOLLGATE_E2B_TEMPLATES", format!("{IMAGE}={TEMPLATE}"))
        .create()
}

// Without its key or templates, E2B is refused rather than half used, and an agent in
// E2B reaches the gateway only at a public https address.
#[laravel::test(app = misconfigured)]
async fn e2b_needs_its_key_templates_and_a_public_gateway(_app: Application) -> laravel::Result<()> {
    let mut settings = laravel::config().section::<Tollgate>().clone();
    assert!(
        e2b::sandbox(&settings)
            .unwrap_err()
            .to_string()
            .contains("TOLLGATE_E2B_API_KEY")
    );
    settings.e2b_api_key = Some("key".parse().unwrap());
    settings.e2b_templates = None;
    assert!(
        e2b::sandbox(&settings)
            .unwrap_err()
            .to_string()
            .contains("TOLLGATE_E2B_TEMPLATES")
    );
    settings.e2b_templates = Some("busybox:latest=tpl".into());
    assert!(e2b::sandbox(&settings).is_err(), "an image not pinned by digest");
    settings.e2b_templates = Some(format!("{IMAGE}={TEMPLATE}"));
    settings.e2b_user = "root".into();
    assert!(e2b::sandbox(&settings).is_err(), "agents never run as root");

    for url in [
        "http://127.0.0.1:8443",
        "https://user@127.0.0.1:8443",
        "127.0.0.1:8443",
        "https://127.0.0.1:x",
    ] {
        assert!(e2b::gateway_network(url).is_err(), "{url}");
    }
    let Network::Gateway { host, addresses } = e2b::gateway_network("https://127.0.0.1:8443/")? else {
        panic!("a gateway network");
    };
    assert_eq!(
        (host.as_str(), addresses),
        ("127.0.0.1", vec!["127.0.0.1".parse().unwrap()])
    );
    settings.e2b_gateway_url = Some("https://tollgate.example.com/".into());
    assert_eq!(
        e2b::gateway_url(&settings).as_deref(),
        Some("https://tollgate.example.com/api/gateway")
    );
    Ok(())
}

fn real_e2b() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SANDBOX", "e2b")
        .create()
}

// Against the real E2B, when an account is configured: TOLLGATE_TEST_E2B_TEMPLATE names
// a template built from the BusyBox test image, and TOLLGATE_E2B_API_KEY its key.
#[laravel::test(app = real_e2b)]
async fn a_real_e2b_sandbox_runs_a_command_and_returns_its_tree(_app: Application) -> laravel::Result<()> {
    let (Ok(template), Ok(key)) = (
        std::env::var("TOLLGATE_TEST_E2B_TEMPLATE"),
        std::env::var("TOLLGATE_E2B_API_KEY"),
    ) else {
        eprintln!("skipping: set TOLLGATE_TEST_E2B_TEMPLATE and TOLLGATE_E2B_API_KEY to run against E2B");
        return Ok(());
    };
    let mut settings = laravel::config().section::<Tollgate>().clone();
    settings.e2b_api_key = Some(key.parse().unwrap());
    settings.e2b_templates = Some(format!("{IMAGE}={template}"));
    let mut scratch = Scratch::new();
    let work = work_tree(&mut scratch);
    let script = "cat > ticket.txt; printf changed > README.md; wget -q -T 5 -O /dev/null http://example.com && echo online; id -un";
    let mut spec = spec(&work, script);
    spec.input = "Fix add".into();
    let outcome = run(e2b::sandbox(&settings)?, spec).await?;
    assert_eq!(
        String::from_utf8_lossy(&outcome.stdout).trim(),
        "tollgate",
        "no network, and not root"
    );
    assert_eq!(fs::read_to_string(work.join("ticket.txt"))?, "Fix add");
    assert_eq!(fs::read_to_string(work.join("README.md"))?, "changed");
    Ok(())
}
