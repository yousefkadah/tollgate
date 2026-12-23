//! The E2B driver, against a scripted E2B: what it asks E2B for, what it accepts back,
//! and that the sandbox is killed however the run ends. The wire format follows E2B's
//! published API and envd's Connect protocol; `tests/e2b.rs` in the application runs
//! the same driver against a Docker-backed E2B, and against the real one when it can.

mod common;

use std::collections::VecDeque;
use std::fs;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use common::{TEST_IMAGE, TempDir, write};
use tollgate_core::Error;
use tollgate_core::bundle::Bundle;
use tollgate_core::sandbox::e2b::{self, Body, Method, Reply, Request, Transport};
use tollgate_core::sandbox::{Conversation, E2bSandbox, Exit, Image, Network, RunSpec, Sandbox, Secret, Stop};
use tollgate_core::tree::Manifest;

/// What the scripted E2B was asked.
#[derive(Clone, Debug)]
struct Asked {
    method: Method,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Asked {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// How the scripted E2B answers one process: the stream's pieces, in order.
type Process = Box<dyn FnMut(&mut dyn Reply) -> tollgate_core::Result<()> + Send>;

struct Scripted {
    asked: Mutex<Vec<Asked>>,
    /// Answers for the processes started, in order: setup, the command, collection.
    processes: Mutex<VecDeque<Process>>,
    returned: Mutex<Vec<u8>>,
    upload_status: u16,
}

impl Scripted {
    fn new(processes: Vec<Process>, returned: Vec<u8>) -> Arc<Scripted> {
        Scripted::answering_uploads(200, processes, returned)
    }

    fn answering_uploads(upload_status: u16, processes: Vec<Process>, returned: Vec<u8>) -> Arc<Scripted> {
        Arc::new(Scripted {
            asked: Mutex::new(Vec::new()),
            processes: Mutex::new(processes.into()),
            returned: Mutex::new(returned),
            upload_status,
        })
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    fn killed(&self) -> bool {
        self.asked()
            .iter()
            .any(|asked| asked.method == Method::Delete && asked.url == "https://api.e2b.test/sandboxes/sbx-1")
    }

    fn started(&self) -> Vec<String> {
        self.asked()
            .iter()
            .filter(|asked| asked.url.ends_with("/process.Process/Start"))
            .map(|asked| String::from_utf8_lossy(&asked.body[5..]).into_owned())
            .collect()
    }
}

impl Transport for Scripted {
    fn send(&self, request: &Request, reply: &mut dyn Reply) -> tollgate_core::Result<()> {
        let body = match &request.body {
            Body::Empty => Vec::new(),
            Body::Json(text) => text.clone().into_bytes(),
            Body::Connect(bytes) | Body::File(bytes) => bytes.clone(),
        };
        self.asked.lock().unwrap().push(Asked {
            method: request.method,
            url: request.url.clone(),
            headers: request
                .headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.expose().to_string()))
                .collect(),
            body,
        });
        let envd = "https://49983-sbx-1.e2b.test";
        match (request.method, request.url.as_str()) {
            (Method::Post, "https://api.e2b.test/v2/sandboxes") => {
                reply.status(201)?;
                reply.chunk(br#"{"sandboxID":"sbx-1","templateID":"tpl","clientID":"c","envdVersion":"0.5.7","envdAccessToken":"envd-secret","domain":"e2b.test"}"#)
            }
            (Method::Delete, _) => reply.status(204),
            (Method::Post, url) if url.starts_with(&format!("{envd}/files?")) => {
                reply.status(self.upload_status)?;
                reply.chunk(b"[]")
            }
            (Method::Get, url) if url.starts_with(&format!("{envd}/files?path=/tmp/tollgate/returned.tar")) => {
                reply.status(200)?;
                let returned = self.returned.lock().unwrap().clone();
                for piece in returned.chunks(1000) {
                    reply.chunk(piece)?;
                }
                Ok(())
            }
            (Method::Post, url) if url == format!("{envd}/process.Process/Start") => {
                let process = self.processes.lock().unwrap().pop_front();
                let mut process = process.expect("a scripted process for every one started");
                process(reply)
            }
            _ => panic!("the scripted E2B wasn't expecting {request:?}"),
        }
    }
}

fn frame(flags: u8, json: &str) -> Vec<u8> {
    let mut out = vec![flags];
    out.extend_from_slice(&(json.len() as u32).to_be_bytes());
    out.extend_from_slice(json.as_bytes());
    out
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char
            } else {
                '='
            });
        }
    }
    out
}

/// A process that writes `stdout` and ends with `end`, sent in awkward pieces.
fn process(stdout: &'static str, end: &'static str) -> Process {
    Box::new(move |reply| {
        reply.status(200)?;
        let mut stream = frame(0, r#"{"event":{"start":{"pid":42}}}"#);
        if !stdout.is_empty() {
            stream.extend(frame(
                0,
                &format!(r#"{{"event":{{"data":{{"stdout":"{}"}}}}}}"#, base64(stdout.as_bytes())),
            ));
        }
        stream.extend(frame(0, &format!(r#"{{"event":{{"end":{end}}}}}"#)));
        stream.extend(frame(2, "{}"));
        for piece in stream.chunks(7) {
            reply.chunk(piece)?;
        }
        Ok(())
    })
}

/// A process that fails with `stderr`.
fn fails(stderr: &'static str) -> Process {
    Box::new(move |reply| {
        reply.status(200)?;
        reply.chunk(&frame(0, r#"{"event":{"start":{"pid":42}}}"#))?;
        reply.chunk(&frame(
            0,
            &format!(r#"{{"event":{{"data":{{"stderr":"{}"}}}}}}"#, base64(stderr.as_bytes())),
        ))?;
        reply.chunk(&frame(0, r#"{"event":{"end":{"exitCode":1,"exited":true}}}"#))?;
        reply.chunk(&frame(2, "{}"))
    })
}

fn succeeds() -> Process {
    process("", r#"{"exited":true,"status":"exit status 0"}"#)
}

fn image() -> Image {
    Image::pinned(TEST_IMAGE).unwrap()
}

fn driver(transport: Arc<Scripted>) -> E2bSandbox {
    E2bSandbox::new(transport, Secret::new("e2b-api-key"), "e2b.test")
        .unwrap()
        .with_template(&image(), "tollgate-busybox")
        .unwrap()
}

fn work(dir: &TempDir) -> std::path::PathBuf {
    let work = dir.path().join("work");
    write(&work, "src/lib.rs", "pub fn add(a: i32, b: i32) -> i32 { a - b }\n");
    write(&work, "tests/add.rs", "assert_eq!(add(2, 2), 4);\n");
    work
}

fn spec(work: &Path) -> RunSpec {
    let mut spec = RunSpec::new(image(), work, &["fix", "--fast"]);
    spec.read_only = vec!["tests".into()];
    spec.input = "Fix add".into();
    spec.env.insert("TOLLGATE_MODE".into(), "build".into());
    spec.secrets
        .insert("ANTHROPIC_API_KEY".into(), Secret::new("run-token"));
    spec
}

/// The tree a sandbox sends back after fixing `add`.
fn fixed(dir: &TempDir) -> Vec<u8> {
    let after = dir.path().join("after");
    write(&after, "src/lib.rs", "pub fn add(a: i32, b: i32) -> i32 { a + b }\n");
    write(&after, "tests/add.rs", "assert_eq!(add(2, 2), 4);\n");
    write(&after, "NOTES.md", "new\n");
    Bundle::tree(&after).unwrap().to_tar().unwrap()
}

// A run creates a sandbox that can reach nothing, uploads the tree and the ticket, sets
// the tree up as root with the protected paths locked, runs the command as the agent's
// user, takes the changed tree back into the work tree and kills the sandbox.
#[test]
fn a_run_goes_to_a_closed_sandbox_and_its_tree_comes_back() {
    let dir = TempDir::new("e2b-run");
    let work = work(&dir);
    let e2b = Scripted::new(
        vec![
            succeeds(),
            succeeds(),
            process("fixed\n", r#"{"exitCode":3,"exited":true}"#),
            succeeds(),
        ],
        fixed(&dir),
    );
    let sent = Bundle::tree(&work).unwrap().tree_hash();
    let outcome = driver(e2b.clone()).run(&spec(&work)).unwrap();

    assert_eq!(outcome.id, "sbx-1");
    assert_eq!(outcome.exit, Exit::Code(3));
    assert_eq!(outcome.stdout, b"fixed\n");
    assert!(!outcome.truncated);
    assert_eq!(
        fs::read_to_string(work.join("src/lib.rs")).unwrap(),
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n"
    );
    assert_eq!(fs::read_to_string(work.join("NOTES.md")).unwrap(), "new\n");
    assert!(!dir.path().join("work.returned").exists());
    assert!(e2b.killed());

    let asked = e2b.asked();
    let create = &asked[0];
    assert_eq!(create.header("x-api-key"), Some("e2b-api-key"));
    let body = create.text();
    for part in [
        r#""templateID":"tollgate-busybox""#,
        r#""allow_internet_access":false"#,
        r#""denyOut":["0.0.0.0/0"]"#,
        r#""allowPublicTraffic":false"#,
    ] {
        assert!(body.contains(part), "{part} in {body}");
    }
    assert!(!body.contains("allowOut"), "{body}");
    assert!(
        !body.contains("run-token"),
        "secrets go to the command, not the sandbox"
    );

    let uploads: Vec<&Asked> = asked
        .iter()
        .filter(|a| a.method == Method::Post && a.url.contains("/files?"))
        .collect();
    assert_eq!(uploads.len(), 2);
    assert!(
        uploads[0]
            .url
            .ends_with("/files?path=/tmp/tollgate-tree.tar&username=root")
    );
    assert_eq!(Bundle::from_tar(&uploads[0].body).unwrap().tree_hash(), sent);
    assert_eq!(uploads[1].body, b"Fix add");
    assert!(
        uploads
            .iter()
            .all(|upload| upload.header("x-access-token") == Some("envd-secret"))
    );

    let started = e2b.started();
    assert_eq!(started.len(), 4);
    assert!(
        started[0].contains("tar -xf /tmp/tollgate-tree.tar -C /work"),
        "{}",
        started[0]
    );
    assert!(
        started[0].contains(r#""sh","tollgate","","tests"]"#),
        "the user, no hosts and the read-only path: {}",
        started[0]
    );
    assert!(started[1].contains("sudo doas"), "{}", started[1]);
    assert!(
        started[2].contains(r#""args":["-c","exec \"$@\" < /tmp/tollgate-input","sh","fix","--fast"]"#),
        "{}",
        started[2]
    );
    assert!(started[2].contains(r#""cwd":"/work""#));
    assert!(started[2].contains(r#""ANTHROPIC_API_KEY":"run-token""#));
    assert!(
        started
            .iter()
            .enumerate()
            .all(|(i, s)| i == 2 || !s.contains("run-token")),
        "the key reaches only the command"
    );
    assert!(started[3].contains("tar -cf /tmp/tollgate/returned.tar -C /work ."));
    let processes: Vec<&Asked> = asked
        .iter()
        .filter(|a| a.url.ends_with("/process.Process/Start"))
        .collect();
    let users: Vec<Option<&str>> = processes.iter().map(|p| p.header("authorization")).collect();
    assert_eq!(
        users,
        [
            Some("Basic cm9vdDo="),
            Some("Basic dG9sbGdhdGU6"),
            Some("Basic dG9sbGdhdGU6"),
            Some("Basic cm9vdDo=")
        ]
    );
    assert!(
        processes
            .iter()
            .all(|p| p.header("x-access-token") == Some("envd-secret"))
    );
}

// Checks don't need what they leave behind, so the tree isn't sent back.
#[test]
fn a_run_that_discards_its_changes_leaves_the_tree_in_the_sandbox() {
    let dir = TempDir::new("e2b-discard");
    let work = work(&dir);
    let e2b = Scripted::new(vec![succeeds(), succeeds(), succeeds()], Vec::new());
    let mut spec = spec(&work);
    spec.discard_changes = true;
    let before = Manifest::scan(&work).unwrap();
    assert_eq!(driver(e2b.clone()).run(&spec).unwrap().exit, Exit::Code(0));
    assert_eq!(Manifest::scan(&work).unwrap(), before);
    assert_eq!(e2b.started().len(), 3);
    assert!(!e2b.asked().iter().any(|asked| asked.method == Method::Get));
    assert!(e2b.killed());
}

// With a gateway, the sandbox may reach only the gateway's addresses, and finds it by
// its hosts file: no domain rule, so not even E2B's default DNS server is reachable.
#[test]
fn a_sandbox_with_a_gateway_reaches_only_its_addresses() {
    let dir = TempDir::new("e2b-gateway");
    let work = work(&dir);
    let e2b = Scripted::new(vec![succeeds(), succeeds(), succeeds(), succeeds()], fixed(&dir));
    let mut spec = spec(&work);
    spec.network = Network::Gateway {
        host: "tollgate.example.com".into(),
        addresses: vec!["203.0.113.7".parse().unwrap(), "203.0.113.8".parse().unwrap()],
    };
    driver(e2b.clone()).run(&spec).unwrap();

    let body = e2b.asked()[0].text();
    assert!(
        body.contains(r#""allowOut":["203.0.113.7/32","203.0.113.8/32"]"#),
        "{body}"
    );
    assert!(body.contains(r#""denyOut":["0.0.0.0/0"]"#), "{body}");
    assert!(!body.contains("allow_internet_access"), "{body}");
    assert!(
        e2b.started()[0].contains(r#""203.0.113.7 tollgate.example.com\n203.0.113.8 tollgate.example.com""#),
        "{}",
        e2b.started()[0]
    );
}

// A command that runs past its timeout is stopped, its tree isn't taken back, and the
// sandbox is killed, even while it prints nothing but keep-alives.
#[test]
fn a_command_past_its_timeout_is_stopped_and_its_sandbox_killed() {
    let dir = TempDir::new("e2b-timeout");
    let work = work(&dir);
    let keepalive: Process = Box::new(|reply| {
        reply.status(200)?;
        reply.chunk(&frame(0, r#"{"event":{"start":{"pid":42}}}"#))?;
        for _ in 0..200 {
            thread::sleep(Duration::from_millis(20));
            reply.chunk(&frame(0, r#"{"event":{"keepalive":{}}}"#))?;
        }
        panic!("the driver should have stopped reading");
    });
    let e2b = Scripted::new(vec![succeeds(), succeeds(), keepalive], Vec::new());
    let mut spec = spec(&work);
    spec.timeout = Duration::from_millis(300);
    let before = Manifest::scan(&work).unwrap();
    let outcome = driver(e2b.clone()).run(&spec).unwrap();
    assert_eq!(outcome.exit, Exit::TimedOut);
    assert_eq!(Manifest::scan(&work).unwrap(), before);
    assert_eq!(e2b.started().len(), 3);
    assert!(e2b.killed());
}

// A person stops the run: the driver stops reading and kills the sandbox, and the tree
// isn't taken back.
#[test]
fn a_stopped_run_ends_its_command_and_its_sandbox() {
    let dir = TempDir::new("e2b-stop");
    let work = work(&dir);
    let stop = Stop::new();
    let asked = stop.clone();
    let keepalive: Process = Box::new(move |reply| {
        reply.status(200)?;
        reply.chunk(&frame(0, r#"{"event":{"start":{"pid":42}}}"#))?;
        asked.ask();
        reply.chunk(&frame(0, r#"{"event":{"keepalive":{}}}"#))?;
        panic!("the driver should have stopped reading");
    });
    let e2b = Scripted::new(vec![succeeds(), succeeds(), keepalive], Vec::new());
    let before = Manifest::scan(&work).unwrap();
    let error = driver(e2b.clone()).with_stop(&stop).run(&spec(&work)).unwrap_err();
    assert!(matches!(error, Error::Stopped), "{error}");
    assert_eq!(Manifest::scan(&work).unwrap(), before);
    assert_eq!(e2b.started().len(), 3);
    assert!(e2b.killed());
}

// envd's own deadline ends the stream with deadline_exceeded, which is a timeout too.
#[test]
fn envds_deadline_is_a_timeout() {
    let dir = TempDir::new("e2b-deadline");
    let work = work(&dir);
    let deadline: Process = Box::new(|reply| {
        reply.status(200)?;
        reply.chunk(&frame(0, r#"{"event":{"start":{"pid":42}}}"#))?;
        reply.chunk(&frame(
            2,
            r#"{"error":{"code":"deadline_exceeded","message":"the operation timed out"}}"#,
        ))
    });
    let e2b = Scripted::new(vec![succeeds(), succeeds(), deadline], Vec::new());
    assert_eq!(driver(e2b.clone()).run(&spec(&work)).unwrap().exit, Exit::TimedOut);
    assert!(e2b.killed());
}

// A command killed by a signal reports so, and output past the limit is cut and flagged.
#[test]
fn signals_and_long_output_are_reported() {
    let dir = TempDir::new("e2b-signal");
    let work = work(&dir);
    let loud: Process = Box::new(|reply| {
        reply.status(200)?;
        reply.chunk(&frame(0, r#"{"event":{"start":{"pid":42}}}"#))?;
        let piece = base64(&vec![b'x'; 3 * 1024 * 1024]);
        for _ in 0..3 {
            reply.chunk(&frame(0, &format!(r#"{{"event":{{"data":{{"stdout":"{piece}"}}}}}}"#)))?;
        }
        reply.chunk(&frame(
            0,
            r#"{"event":{"end":{"exitCode":-1,"status":"signal: killed"}}}"#,
        ))?;
        reply.chunk(&frame(2, "{}"))
    });
    let e2b = Scripted::new(vec![succeeds(), succeeds(), loud, succeeds()], fixed(&dir));
    let outcome = driver(e2b).run(&spec(&work)).unwrap();
    assert_eq!(outcome.exit, Exit::Signal);
    assert!(outcome.truncated);
    assert_eq!(outcome.stdout.len(), tollgate_core::sandbox::OUTPUT_LIMIT);
}

// Whatever goes wrong after the sandbox exists, it is killed, and a tree the sandbox
// sends back that can't be trusted leaves the work tree as it was.
#[test]
fn a_failed_run_still_kills_its_sandbox_and_keeps_the_work_tree() {
    let hostile = {
        let dir = TempDir::new("e2b-hostile-tree");
        let mut archive = fixed(&dir);
        // Rename src/lib.rs to a path that climbs out of the tree, keeping the checksum.
        let at = archive.windows(10).position(|w| w == b"src/lib.rs").unwrap();
        archive[at..at + 10].copy_from_slice(b"../escape!");
        archive[at + 9] = b's';
        let header = at - at % 512;
        let sum: u32 = archive[header..header + 512]
            .iter()
            .enumerate()
            .map(|(i, &b)| if (148..156).contains(&i) { 32 } else { u32::from(b) })
            .sum();
        archive[header + 148..header + 156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        archive
    };
    let unended: Process = Box::new(|reply| {
        reply.status(200)?;
        reply.chunk(&frame(0, r#"{"event":{"start":{"pid":42}}}"#))
    });
    let refused: Process = Box::new(|reply| {
        reply.status(200)?;
        reply.chunk(&frame(
            2,
            r#"{"error":{"code":"permission_denied","message":"no such user"}}"#,
        ))
    });
    let unauthorized: Process = Box::new(|reply| {
        reply.status(401)?;
        reply.chunk(br#"{"code":401,"message":"invalid access token"}"#)
    });
    let cases: Vec<(&str, Arc<Scripted>)> = vec![
        (
            "a refused upload",
            Scripted::answering_uploads(507, Vec::new(), Vec::new()),
        ),
        (
            "a failed setup",
            Scripted::new(vec![process("", r#"{"exitCode":2,"exited":true}"#)], Vec::new()),
        ),
        (
            "a user who can become root",
            Scripted::new(
                vec![succeeds(), fails("tollgate can become root with sudo")],
                Vec::new(),
            ),
        ),
        (
            "a tree that climbs out",
            Scripted::new(vec![succeeds(), succeeds(), succeeds(), succeeds()], hostile),
        ),
        (
            "a tree this machine can't write",
            Scripted::new(
                vec![succeeds(), succeeds(), succeeds(), succeeds()],
                archive_of(&format!("src/{}", "n".repeat(300)), b"too long a name\n"),
            ),
        ),
        ("a stream without an end", Scripted::new(vec![unended], Vec::new())),
        ("a refused command", Scripted::new(vec![refused], Vec::new())),
        (
            "an envd that won't start it",
            Scripted::new(vec![unauthorized], Vec::new()),
        ),
    ];
    let unwritable = archive_of(&format!("src/{}", "n".repeat(300)), b"too long a name\n");
    assert!(
        Bundle::from_tar(&unwritable).is_ok(),
        "the archive reads, so only writing it fails"
    );
    for (case, e2b) in cases {
        let dir = TempDir::new("e2b-failure");
        let work = work(&dir);
        let before = Manifest::scan(&work).unwrap();
        let error = driver(e2b.clone()).run(&spec(&work)).expect_err(case);
        assert!(e2b.killed(), "{case}: {error}");
        assert_eq!(Manifest::scan(&work).unwrap(), before, "{case}");
        assert!(!dir.path().join("work.returned").exists(), "{case}");
    }

    let dir = TempDir::new("e2b-too-big");
    let work = work(&dir);
    let e2b = Scripted::new(
        vec![succeeds(), fails("tollgate can become root with sudo")],
        Vec::new(),
    );
    let error = driver(e2b.clone()).run(&spec(&work)).unwrap_err();
    assert!(error.to_string().contains("can become root with sudo"), "{error}");
    assert_eq!(e2b.started().len(), 2, "the command never ran");

    let e2b = Scripted::new(vec![succeeds(), succeeds(), succeeds(), succeeds()], fixed(&dir));
    let error = driver(e2b.clone()).with_tree_limit(1024).run(&spec(&work)).unwrap_err();
    assert!(error.to_string().contains("larger than Tollgate takes"), "{error}");
    assert!(e2b.killed());
}

/// A tar holding one file named `path`, through a PAX record however long it is.
fn archive_of(path: &str, data: &[u8]) -> Vec<u8> {
    fn header(name: &str, kind: u8, size: usize) -> [u8; 512] {
        let mut block = [0u8; 512];
        block[..name.len()].copy_from_slice(name.as_bytes());
        block[100..108].copy_from_slice(b"0000644\0");
        block[108..116].copy_from_slice(b"0000000\0");
        block[116..124].copy_from_slice(b"0000000\0");
        block[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
        block[136..148].copy_from_slice(b"00000000000\0");
        block[156] = kind;
        block[257..265].copy_from_slice(b"ustar\x0000");
        block[148..156].fill(b' ');
        let sum: u32 = block.iter().map(|&b| u32::from(b)).sum();
        block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        block
    }
    fn padded(out: &mut Vec<u8>, bytes: &[u8]) {
        out.extend_from_slice(bytes);
        out.resize(out.len().div_ceil(512) * 512, 0);
    }
    let body = format!(" path={path}\n");
    let mut length = body.len();
    while format!("{length}{body}").len() != length {
        length = format!("{length}{body}").len();
    }
    let record = format!("{length}{body}");
    let mut out = header("././@PaxHeader", b'x', record.len()).to_vec();
    padded(&mut out, record.as_bytes());
    out.extend_from_slice(&header("placeholder", b'0', data.len()));
    padded(&mut out, data);
    out.extend_from_slice(&[0u8; 1024]);
    out
}

struct Silent;

impl Conversation for Silent {
    fn talk(&mut self, _channel: &mut tollgate_core::sandbox::Channel) {}
}

// What the driver can't do safely it refuses before anything reaches E2B: a Docker
// network, IPv6 gateway addresses, an image with no template, a root agent, a
// conversation.
#[test]
fn what_e2b_cant_run_is_refused_before_a_sandbox_exists() {
    let dir = TempDir::new("e2b-refusals");
    let work = work(&dir);
    let e2b = Scripted::new(Vec::new(), Vec::new());
    let sandbox = driver(e2b.clone());

    let mut docker = spec(&work);
    docker.network = Network::Egress {
        name: "tollgate-egress".into(),
        gateway: "172.18.0.2".parse().unwrap(),
    };
    assert!(matches!(sandbox.run(&docker), Err(Error::SandboxRefused { .. })));

    let mut ipv6 = spec(&work);
    ipv6.network = Network::Gateway {
        host: "tollgate.example.com".into(),
        addresses: vec!["2001:db8::7".parse::<IpAddr>().unwrap()],
    };
    assert!(matches!(sandbox.run(&ipv6), Err(Error::InvalidRunSpec { .. })));

    let mut other = spec(&work);
    other.image = Image::pinned(&format!("alpine@sha256:{}", "a".repeat(64))).unwrap();
    assert!(sandbox.run(&other).unwrap_err().to_string().contains("no E2B template"));

    let mut quiet = spec(&work);
    quiet.input.clear();
    assert!(matches!(
        sandbox.converse(&quiet, &mut Silent),
        Err(Error::SandboxRefused { .. })
    ));
    assert!(e2b.asked().is_empty());

    assert!(sandbox.with_user("root").is_err());
    assert!(E2bSandbox::new(Scripted::new(Vec::new(), Vec::new()), Secret::new(""), "e2b.app").is_err());
    assert!(
        E2bSandbox::new(
            Scripted::new(Vec::new(), Vec::new()),
            Secret::new("key"),
            "e2b.app/evil"
        )
        .is_err()
    );
    assert_eq!(e2b::NAME, "e2b");
    assert!(tollgate_core::sandbox::hosted("e2b") && !tollgate_core::sandbox::hosted("docker"));
}
