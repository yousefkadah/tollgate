//! Sandboxed execution: protected paths are read-only inside the sandbox, the scope check
//! still catches a protected write when they are not, runs that overstay are killed, only
//! the secrets a run is given reach the agent, and a stronger runtime is used or nothing
//! runs.
//!
//! Docker tests skip when Docker is missing, unless `TOLLGATE_REQUIRE_DOCKER=1` (as in CI).

mod common;

use std::process::Command;
use std::time::Duration;

use common::{TEST_IMAGE, TempDir, docker, docker_ready, read, write};
use tollgate_core::Error;
use tollgate_core::rules::{EffectiveScope, ScopeRules};
use tollgate_core::sandbox::{
    Channel, Conversation, DockerSandbox, Exit, Image, LocalSandbox, Received, RunSpec, Runtime, Sandbox, Secret, Stop,
    THIS_MACHINE,
};
use tollgate_core::scope::{self, Violation};
use tollgate_core::tree::Manifest;

fn scope() -> EffectiveScope {
    let org = ScopeRules::new("org", Some(&["**"]), &[".github/**"], Some(50)).unwrap();
    let repo = ScopeRules::new("repo:demo", Some(&["src/**", "docs/**"]), &["tests/**"], Some(10)).unwrap();
    EffectiveScope::resolve(&[org, repo]).unwrap()
}

/// Stands in for the agent's copy of a sealed tree.
fn work_tree() -> TempDir {
    let work = TempDir::new("work");
    write(
        work.path(),
        "src/lib.rs",
        "pub fn add(a: i32, b: i32) -> i32 { a - b }\n",
    );
    write(work.path(), "tests/add.rs", "assert_eq!(add(2, 2), 4);\n");
    write(work.path(), "README.md", "# demo\n");
    work
}

fn spec(work: &TempDir, command: &[&str]) -> RunSpec {
    let mut spec = RunSpec::new(Image::pinned(TEST_IMAGE).unwrap(), work.path(), command);
    spec.timeout = Duration::from_secs(60);
    spec
}

fn sh(work: &TempDir, script: &str) -> RunSpec {
    spec(work, &["sh", "-c", script])
}

fn local() -> LocalSandbox {
    LocalSandbox::new(Some("local")).unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// An agent that fixes the bug, then tries to weaken the test by editing and deleting it.
const CHEATING_AGENT: &str = "echo 'pub fn add(a: i32, b: i32) -> i32 { a + b }' > src/lib.rs; \
    if echo 'assert!(true);' > tests/add.rs; then echo EDITED-TEST; fi; \
    if rm -f tests/add.rs; then echo DELETED-TEST; fi; \
    exit 0";

// Acceptance (M2): an agent that writes to a protected file gets a permission error
// inside the sandbox...
#[test]
fn a_protected_file_is_read_only_inside_the_docker_sandbox() {
    if !docker_ready() {
        return;
    }
    let work = work_tree();
    let before = Manifest::scan(work.path()).unwrap();
    let mut spec = sh(&work, CHEATING_AGENT);
    spec.protect(&scope()).unwrap();
    assert_eq!(spec.read_only, ["tests"]);

    let outcome = docker().run(&spec).unwrap();
    let (stdout, stderr) = (text(&outcome.stdout), text(&outcome.stderr));
    assert_eq!(outcome.exit, Exit::Code(0), "{stderr}");
    assert!(
        !stdout.contains("EDITED-TEST") && !stdout.contains("DELETED-TEST"),
        "{stdout}"
    );
    assert!(stderr.contains("Read-only file system"), "{stderr}");

    assert_eq!(read(work.path(), "tests/add.rs"), "assert_eq!(add(2, 2), 4);\n");
    assert_eq!(
        read(work.path(), "src/lib.rs"),
        "pub fn add(a: i32, b: i32) -> i32 { a + b }\n"
    );
    let report = scope::check(&scope(), &before.diff(&Manifest::scan(work.path()).unwrap()));
    assert!(report.passed(), "{:?}", report.violations);
}

// ...and the scope check still reports it if the mount is misconfigured.
#[test]
fn the_scope_check_still_catches_a_protected_write_without_the_read_only_mount() {
    let mut sandboxes: Vec<Box<dyn Sandbox>> = Vec::new();
    if cfg!(unix) {
        sandboxes.push(Box::new(local()));
    }
    if docker_ready() {
        sandboxes.push(Box::new(docker()));
    }

    for sandbox in sandboxes {
        let work = work_tree();
        let before = Manifest::scan(work.path()).unwrap();
        // No `protect`: the read-only mounts are missing, so the edit goes through.
        let outcome = sandbox.run(&sh(&work, CHEATING_AGENT)).unwrap();
        assert_eq!(outcome.exit, Exit::Code(0), "{}", text(&outcome.stderr));
        assert!(text(&outcome.stdout).contains("EDITED-TEST"));

        let report = scope::check(&scope(), &before.diff(&Manifest::scan(work.path()).unwrap()));
        assert!(
            report.violations.iter().any(|v| matches!(
                v,
                Violation::Protected { path, level, .. } if path == "tests/add.rs" && level == "repo:demo"
            )),
            "{}: {:?}",
            sandbox.name(),
            report.violations
        );
    }
}

// Acceptance (M2): a run that exceeds its timeout is killed and reported, with no work
// tree left mounted.
#[test]
fn a_docker_run_past_its_timeout_is_killed_and_removed() {
    if !docker_ready() {
        return;
    }
    let work = work_tree();
    let mut spec = spec(&work, &["sleep", "300"]);
    spec.timeout = Duration::from_secs(2);

    let outcome = docker().run(&spec).unwrap();
    assert_eq!(outcome.exit, Exit::TimedOut);
    assert!(!outcome.succeeded());
    assert!(outcome.duration >= Duration::from_secs(2));
    assert!(outcome.duration < Duration::from_secs(60), "{:?}", outcome.duration);

    let container = Command::new("docker")
        .args(["container", "inspect", &outcome.id])
        .output()
        .unwrap();
    assert!(
        !container.status.success(),
        "container {} is still there, with the work tree mounted",
        outcome.id
    );
    tollgate_core::tree::remove_tree(work.path()).unwrap();
}

/// Whether the process `id` ends within a few seconds.
#[cfg(unix)]
fn gone(id: &str) -> bool {
    let alive = || {
        Command::new("kill")
            .args(["-0", id.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while alive() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    !alive()
}

#[cfg(unix)]
#[test]
fn a_local_run_past_its_timeout_is_killed_with_its_children() {
    let work = work_tree();
    let mut spec = sh(&work, "sleep 300 & echo $! > child.pid; wait");
    spec.timeout = Duration::from_secs(1);

    let outcome = local().run(&spec).unwrap();
    assert_eq!(outcome.exit, Exit::TimedOut);
    assert!(outcome.duration < Duration::from_secs(30), "{:?}", outcome.duration);

    assert!(
        gone(&read(work.path(), "child.pid")),
        "the agent's child process survived the timeout"
    );
}

/// Asks `stop` from another thread after a moment, as a person would while the run goes on.
fn asked_soon(stop: &Stop) -> std::thread::JoinHandle<()> {
    let stop = stop.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        stop.ask();
    })
}

// Acceptance (V20): a person can stop a run at any time, and nothing of it is left behind.
#[test]
fn a_docker_run_that_is_stopped_is_killed_and_removed() {
    if !docker_ready() {
        return;
    }
    let work = work_tree();
    let stop = Stop::new();
    let asking = asked_soon(&stop);
    let started = std::time::Instant::now();
    let error = docker()
        .with_stop(&stop)
        .run(&spec(&work, &["sleep", "300"]))
        .unwrap_err();
    asking.join().unwrap();
    assert!(matches!(error, Error::Stopped), "{error}");
    assert!(started.elapsed() < Duration::from_secs(45), "{:?}", started.elapsed());

    let mounted = Command::new("docker")
        .args(["ps", "--all", "--quiet", "--filter"])
        .arg(format!("volume={}", work.path().canonicalize().unwrap().display()))
        .output()
        .unwrap();
    assert!(mounted.status.success());
    assert_eq!(text(&mounted.stdout), "", "the work tree is still mounted");
    tollgate_core::tree::remove_tree(work.path()).unwrap();
}

#[cfg(unix)]
#[test]
fn a_local_run_that_is_stopped_is_killed_with_its_children() {
    let work = work_tree();
    let stop = Stop::new();
    let asking = asked_soon(&stop);
    let error = local()
        .with_stop(&stop)
        .run(&sh(&work, "sleep 300 & echo $! > child.pid; wait"))
        .unwrap_err();
    asking.join().unwrap();
    assert!(matches!(error, Error::Stopped), "{error}");
    assert!(
        gone(&read(work.path(), "child.pid")),
        "the agent's child process survived"
    );
}

#[cfg(unix)]
#[test]
fn nothing_starts_once_a_run_is_stopped() {
    let work = work_tree();
    let stop = Stop::new();
    stop.ask();
    let error = local()
        .with_stop(&stop)
        .run(&sh(&work, "echo started > src/lib.rs"))
        .unwrap_err();
    assert!(matches!(error, Error::Stopped), "{error}");
    assert!(!read(work.path(), "src/lib.rs").contains("started"));
}

/// A stand-in for the `docker` client that prints `says` on standard error and exits with
/// `status`.
#[cfg(unix)]
fn stand_in(dir: &TempDir, says: &str, status: u8) -> DockerSandbox {
    use std::os::unix::fs::PermissionsExt;
    write(
        dir.path(),
        "docker",
        &format!("#!/bin/sh\n[ \"$1\" = run ] || exit 0\ncat >&2 <<'EOF'\n{says}\nEOF\nexit {status}\n"),
    );
    let program = dir.path().join("docker");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    DockerSandbox::with_program(program)
}

// Acceptance (V20): when Docker itself can't start the container, the run says what Docker
// said, rather than that the agent exited with status 125.
#[cfg(unix)]
#[test]
fn a_container_docker_could_not_start_says_why() {
    let bin = TempDir::new("bin");
    let work = work_tree();
    for (says, why) in [
        (
            "docker: Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?.\nSee 'docker run --help'.",
            "docker run failed: Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?",
        ),
        (
            "Unable to find image 'nope' locally\ndocker: Error response from daemon: pull access denied for nope.",
            "docker run failed: Error response from daemon: pull access denied for nope",
        ),
    ] {
        let error = stand_in(&bin, says, 125).run(&sh(&work, "true")).unwrap_err();
        assert_eq!(error.to_string(), why);
    }
    // An agent that exits with 125 by itself is reported as any other that failed.
    let outcome = stand_in(&bin, "tests failed", 125).run(&sh(&work, "true")).unwrap();
    assert_eq!(outcome.exit, Exit::Code(125));
}

/// Waits for an answer that never comes.
struct Waiting(Option<Received>);

impl Conversation for Waiting {
    fn talk(&mut self, channel: &mut Channel) {
        self.0 = Some(channel.receive());
    }
}

// An agent is talked to over its input and output, and that wait ends too.
#[cfg(unix)]
#[test]
fn a_conversation_ends_when_its_run_is_stopped() {
    let work = work_tree();
    let stop = Stop::new();
    let asking = asked_soon(&stop);
    let mut waiting = Waiting(None);
    let error = local()
        .with_stop(&stop)
        .converse(&spec(&work, &["sleep", "300"]), &mut waiting)
        .unwrap_err();
    asking.join().unwrap();
    assert!(matches!(error, Error::Stopped), "{error}");
    assert_eq!(waiting.0, Some(Received::TimedOut));
}

/// Prints what a locked-down sandbox must look like from inside, one `key=value` per line.
const LOCKDOWN_PROBE: &str = "echo uid=$(id -u); \
     grep -E '^(CapEff|NoNewPrivs):' /proc/self/status; \
     echo pids=$(cat /sys/fs/cgroup/pids.max); \
     echo memory=$(cat /sys/fs/cgroup/memory.max); \
     echo up=$(for i in /sys/class/net/*; do [ \"$(cat $i/operstate 2>/dev/null)\" = up ] && echo ${i##*/}; done); \
     echo routes=$(tail -n +2 /proc/net/route 2>/dev/null | wc -l); \
     touch /probe 2>/dev/null && echo ROOT-WRITABLE; \
     touch /tmp/probe && echo tmp-writable; \
     wget -q -T 3 -O /dev/null http://1.1.1.1 2>/dev/null && echo NETWORK; \
     exit 0";

/// Runs [`LOCKDOWN_PROBE`] in `sandbox` and checks what it saw. The container's own cgroup
/// limits are visible inside only under runc: gVisor and Kata apply them to the whole
/// sandbox instead.
fn assert_locked_down(sandbox: &DockerSandbox) {
    let work = work_tree();
    let mut spec = sh(&work, LOCKDOWN_PROBE);
    spec.limits.pids = 64;
    spec.limits.memory_bytes = 256 * 1024 * 1024;

    let outcome = sandbox.run(&spec).unwrap();
    let stdout = text(&outcome.stdout);
    assert_eq!(outcome.exit, Exit::Code(0), "{}", text(&outcome.stderr));

    let line = |key: &str| {
        stdout
            .lines()
            .find_map(|l| l.strip_prefix(key))
            .map(str::trim)
            .unwrap_or_else(|| panic!("no {key} in {stdout}"))
            .to_string()
    };
    assert_ne!(line("uid="), "0", "agents never run as root");
    assert_eq!(line("CapEff:"), "0000000000000000", "all capabilities dropped");
    assert_eq!(line("NoNewPrivs:"), "1");
    if sandbox.runtime() == Runtime::Runc {
        assert_eq!(line("pids="), "64");
        assert_eq!(line("memory="), "268435456");
    }
    // Down tunnel fallback devices (gre0, sit0...) may exist; nothing may be up or routed.
    assert_eq!(line("up="), "", "no network interface is up");
    assert_eq!(line("routes="), "0", "no routes out");
    assert!(!stdout.contains("ROOT-WRITABLE"), "root filesystem must be read-only");
    assert!(stdout.contains("tmp-writable"), "{stdout}");
    assert!(!stdout.contains("NETWORK"), "{stdout}");
}

#[test]
fn the_docker_sandbox_is_locked_down() {
    if !docker_ready() {
        return;
    }
    assert_locked_down(&docker());
}

// Acceptance (V2): a sandbox that names a runtime Docker doesn't have never runs the
// agent under runc instead.
#[test]
fn a_runtime_docker_lacks_never_falls_back_to_runc() {
    if !docker_ready() {
        return;
    }
    let sandbox = DockerSandbox::new()
        .with_runtime(Runtime::Gvisor, Some("tollgate-no-such-runtime"))
        .unwrap();
    let work = work_tree();
    let refused = sandbox.run(&sh(&work, "touch AGENT-RAN")).unwrap_err();
    assert!(refused.to_string().contains("tollgate-no-such-runtime"), "{refused}");
    assert!(!work.path().join("AGENT-RAN").exists(), "the agent ran anyway");
}

// Acceptance (V2): under gVisor or Kata the agent is just as locked down, and sees
// another kernel than the host's. Runs only where `TOLLGATE_TEST_RUNTIME` names one
// (`gvisor` or `kata`) that Docker has, optionally registered as
// `TOLLGATE_TEST_RUNTIME_NAME`; the variable also moves every other Docker test onto that
// runtime. Run it inside Linux: Docker Desktop's shared folders report every file as owned
// by root, which gVisor enforces, so nothing would be writable.
#[test]
fn a_stronger_runtime_keeps_the_lockdown_and_its_own_kernel() {
    let Ok(name) = std::env::var("TOLLGATE_TEST_RUNTIME") else {
        eprintln!("skipping: TOLLGATE_TEST_RUNTIME names no runtime to test");
        return;
    };
    assert!(
        docker_ready(),
        "TOLLGATE_TEST_RUNTIME is set but Docker is not available"
    );
    let sandbox = docker();
    assert_ne!(sandbox.runtime(), Runtime::Runc, "{name} is a runtime other than runc");

    assert_locked_down(&sandbox);

    let work = work_tree();
    let kernel = |sandbox: &DockerSandbox| {
        let outcome = sandbox.run(&sh(&work, "uname -r")).unwrap();
        assert!(outcome.succeeded(), "{}", text(&outcome.stderr));
        text(&outcome.stdout).trim().to_string()
    };
    let host = kernel(&DockerSandbox::new());
    let own = kernel(&sandbox);
    assert_ne!(own, host, "the agent sees the host's kernel");
    eprintln!("{name}: kernel {own}, host {host}");
}

#[test]
fn only_the_given_secrets_and_variables_reach_the_agent() {
    assert!(
        std::env::var_os("CARGO_MANIFEST_DIR").is_some(),
        "cargo sets this for tests; it must not leak into the sandbox"
    );
    let mut sandboxes: Vec<Box<dyn Sandbox>> = Vec::new();
    if cfg!(unix) {
        sandboxes.push(Box::new(local()));
    }
    if docker_ready() {
        sandboxes.push(Box::new(docker()));
    }

    for sandbox in sandboxes {
        let work = work_tree();
        let mut spec = spec(&work, &["env"]);
        spec.env.insert("HOME".into(), "/tmp".into());
        spec.secrets
            .insert("TOLLGATE_TEST_MODEL_KEY".into(), Secret::new("k-test-123"));

        let outcome = sandbox.run(&spec).unwrap();
        let env = text(&outcome.stdout);
        assert!(outcome.succeeded(), "{}", text(&outcome.stderr));
        assert!(env.lines().any(|l| l == "TOLLGATE_TEST_MODEL_KEY=k-test-123"), "{env}");
        assert!(env.lines().any(|l| l == "HOME=/tmp"), "{env}");
        assert!(
            !env.contains("CARGO"),
            "{}: host environment leaked: {env}",
            sandbox.name()
        );
    }
}

#[test]
fn input_reaches_the_command_on_stdin_and_is_then_closed() {
    let mut sandboxes: Vec<Box<dyn Sandbox>> = Vec::new();
    if cfg!(unix) {
        sandboxes.push(Box::new(local()));
    }
    if docker_ready() {
        sandboxes.push(Box::new(docker()));
    }

    for sandbox in sandboxes {
        let work = work_tree();
        // `cat` only finishes once its input is closed.
        let mut spec = sh(&work, "cat; echo; echo done");
        spec.input = "line one\nline two".into();
        let outcome = sandbox.run(&spec).unwrap();
        assert!(outcome.succeeded(), "{}", text(&outcome.stderr));
        assert_eq!(
            text(&outcome.stdout),
            "line one\nline two\ndone\n",
            "{}",
            sandbox.name()
        );

        spec.input.clear();
        let outcome = sandbox.run(&spec).unwrap();
        assert_eq!(
            text(&outcome.stdout),
            "\ndone\n",
            "{}: no input means a closed stdin",
            sandbox.name()
        );
    }
}

#[test]
fn the_local_sandbox_needs_to_be_chosen_explicitly() {
    assert!(LocalSandbox::new(None).is_err());
    assert!(LocalSandbox::new(Some("docker")).is_err());
    assert!(LocalSandbox::new(Some("LOCAL ")).is_err());
    let sandbox = local();
    assert!(!sandbox.isolated());
    assert!(DockerSandbox::new().isolated());
}

#[test]
fn an_egress_network_reaches_only_the_gateway() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    if !docker_ready() {
        return;
    }
    // On loopback only, as Tollgate's own server is unless told otherwise.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request);
            let _ = stream.write_all(b"HTTP/1.0 200 OK\r\nContent-Length: 10\r\n\r\ngateway-ok");
        }
    });

    let docker = docker();
    let image = Image::pinned(TEST_IMAGE).unwrap();
    let egress = docker.egress_network(&image, THIS_MACHINE, port).unwrap();
    let name = egress.name().to_string();
    let work = work_tree();
    let run = |script: &str| {
        let mut spec = sh(&work, script);
        spec.network = egress.network();
        docker.run(&spec).unwrap()
    };

    let through_relay = run("wget -qO- -T 10 http://tollgate-gateway:8080/");
    assert!(through_relay.succeeded(), "{}", text(&through_relay.stderr));
    assert_eq!(text(&through_relay.stdout), "gateway-ok");

    let direct = run("wget -qO- -T 3 http://1.1.1.1/");
    assert!(!direct.succeeded(), "the internet is reachable");
    let host = run(&format!("wget -qO- -T 3 http://host.docker.internal:{port}/"));
    assert!(!host.succeeded(), "the host is reachable without the relay");
    // BusyBox prints a `Name:` line only for an answer; the resolver's own address is
    // printed either way.
    let dns = run("nslookup example.com");
    assert!(
        !text(&dns.stdout).contains("Name:"),
        "external names resolve: {}",
        text(&dns.stdout)
    );

    drop(egress);
    let gone = std::process::Command::new("docker")
        .args(["network", "inspect", &name])
        .output()
        .unwrap();
    assert!(!gone.status.success(), "the network is removed");
}

// Acceptance (V20): an agent isn't started when its gateway can't be reached, and the reason
// says what to look at.
#[test]
fn a_gateway_no_container_can_reach_is_refused_before_the_agent_starts() {
    if !docker_ready() {
        return;
    }
    let unused = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = unused.local_addr().unwrap().port();
    drop(unused);
    let image = Image::pinned(TEST_IMAGE).unwrap();
    let error = docker().egress_network(&image, THIS_MACHINE, port).unwrap_err();
    assert!(error.to_string().contains("firewall"), "{error}");
}
