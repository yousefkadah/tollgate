//! Running an agent in a sandbox.
//!
//! A [`RunSpec`] says what to run and with what access: an image pinned by digest, the
//! agent's work tree (mounted read-write at [`WORKDIR`]), the paths inside it that stay
//! read-only, environment variables, secrets, network, resource limits and a timeout.
//! A [`Sandbox`] driver runs it:
//!
//! - [`DockerSandbox`] isolates the agent with hardened defaults. Use it for real runs.
//! - [`E2bSandbox`] runs it in a microVM in E2B's cloud, through a [`e2b::Transport`]
//!   the caller provides. A run there sends E2B the code, so rules must name it.
//! - [`LocalSandbox`] runs the command directly on the host, for development only.
//!
//! A run either reads fixed text on its standard input ([`Sandbox::run`] with
//! [`RunSpec::input`]) or talks with Tollgate over its standard input and output for as
//! long as it runs ([`Sandbox::converse`] with a [`Conversation`]), as an ACP agent does.
//!
//! Read-only mounts are the first line of defense for protected paths. The scope check
//! ([`crate::scope`]) runs afterwards regardless, so a misconfigured mount can still not
//! produce an acceptable change.
//!
//! A run may also have services beside it, such as a database its checks need
//! ([`services`]). Only Docker starts them, on a network of their own.

mod docker;
pub mod e2b;
mod forward;
mod local;
pub mod services;

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::net::IpAddr;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub use docker::{DockerSandbox, EgressNetwork, GATEWAY_HOST, GATEWAY_PORT, Runtime, THIS_MACHINE};
pub use e2b::E2bSandbox;
pub use local::LocalSandbox;
pub use services::{RunningServices, Service, ServiceNetwork, ServiceUsed, Services};

use crate::glob::normalize_path;
use crate::rules::EffectiveScope;
use crate::{Error, Result};

/// Where the work tree is mounted inside the sandbox.
pub const WORKDIR: &str = "/work";

/// Most bytes kept from each of stdout and stderr. The rest is read and dropped.
pub const OUTPUT_LIMIT: usize = 8 * 1024 * 1024;

/// Longest line of output a [`Conversation`] receives. A longer one arrives as
/// [`Received::TooLong`].
pub const LINE_LIMIT: usize = 4 * 1024 * 1024;

/// How long a command has to exit once its conversation is over and its input closed.
/// A command still running after that is stopped and reported as [`Exit::Stopped`].
pub const EXIT_GRACE: Duration = Duration::from_secs(5);

/// A container image pinned by digest, such as `busybox@sha256:5b0d…`.
#[derive(Clone, PartialEq, Eq)]
pub struct Image(String);

impl Image {
    /// Accepts only `name@sha256:<64 lowercase hex>`, so a run always gets the exact
    /// image that was reviewed, never whatever a tag points to today.
    pub fn pinned(reference: &str) -> Result<Image> {
        let invalid = |reason: &str| Error::InvalidRunSpec {
            reason: format!("image {reference:?} {reason}"),
        };
        let (name, digest) = reference
            .split_once("@sha256:")
            .ok_or_else(|| invalid("must be pinned by digest (name@sha256:...)"))?;
        if digest.len() != 64 || !digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(invalid("has a malformed sha256 digest"));
        }
        let name_ok = name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            && name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._/:-".contains(&b));
        if !name_ok {
            return Err(invalid("has an invalid repository name"));
        }
        Ok(Image(reference.to_string()))
    }

    /// The full reference, with its digest.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Image {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Image({:?})", self.0)
    }
}

/// A secret value, such as a model API key. Never printed by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Wraps a secret value.
    pub fn new(value: impl Into<String>) -> Secret {
        Secret(value.into())
    }

    /// The secret value, for handing to the sandbox.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret([redacted])")
    }
}

/// Network access for a run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Network {
    /// No network at all, not even DNS. The default, and the only choice for verification.
    #[default]
    None,
    /// A named, Tollgate-managed network whose only way out is the model egress proxy.
    /// Never the host network or Docker's default bridge.
    Egress {
        /// The network's name.
        name: String,
        /// The relay's address on it. The agent finds the gateway through its hosts
        /// file rather than Docker's DNS, which gVisor's network stack never reaches.
        gateway: IpAddr,
    },
    /// Only the model gateway, by its public name, as a hosted sandbox reaches it. The
    /// sandbox may reach `addresses` and nothing else, not even DNS: its hosts file maps
    /// `host` to them. Docker refuses it, since its runs reach the gateway through a relay.
    Gateway {
        /// The gateway's host name, as its TLS certificate names it.
        host: String,
        /// The addresses `host` resolved to when the run started.
        addresses: Vec<IpAddr>,
    },
}

/// Whether the sandbox named `name` runs on another company's machines, so a run there
/// hands it the code. Rules accept such a sandbox only by naming it.
pub fn hosted(name: &str) -> bool {
    name == e2b::NAME
}

/// Whether `name` names a sandbox rules can accept: a Docker runtime or a hosted sandbox.
pub fn known(name: &str) -> bool {
    Runtime::parse(name).is_some() || hosted(name)
}

/// Resource limits for a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// CPU in thousandths of a core; 1500 is one and a half cores.
    pub cpu_millis: u32,
    /// Memory in bytes, with no swap on top. At least 6 MiB.
    pub memory_bytes: u64,
    /// Most processes and threads at once.
    pub pids: u32,
    /// Size of the writable `/tmp`, in bytes.
    pub tmp_bytes: u64,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            cpu_millis: 2000,
            memory_bytes: 4 * 1024 * 1024 * 1024,
            pids: 512,
            tmp_bytes: 1024 * 1024 * 1024,
        }
    }
}

/// Everything a sandbox needs to run one command.
#[derive(Clone, Debug)]
pub struct RunSpec {
    /// The image to run, pinned by digest.
    pub image: Image,
    /// Program and arguments, run with [`WORKDIR`] as the working directory.
    pub command: Vec<String>,
    /// Host directory holding the agent's copy of the sealed tree. Mounted read-write at
    /// [`WORKDIR`], except for [`RunSpec::read_only`].
    pub work_tree: PathBuf,
    /// Paths inside the work tree, relative to it, mounted read-only. Fill it with
    /// [`RunSpec::protect`].
    pub read_only: Vec<String>,
    /// Plain environment variables. Not for secrets: values may appear in process lists.
    pub env: BTreeMap<String, String>,
    /// Secret environment variables, such as the routed model's key. Nothing else from
    /// the host environment enters the sandbox.
    pub secrets: BTreeMap<String, Secret>,
    /// Text for the command's standard input, which is closed after it. Empty, the
    /// default, closes the input from the start. Not for secrets.
    pub input: String,
    /// Network access; none by default.
    pub network: Network,
    /// CPU, memory, process and `/tmp` limits.
    pub limits: Limits,
    /// Wall-clock limit. A run still going after this is killed.
    pub timeout: Duration,
    /// Whether the caller has no use for what the command leaves in the work tree, as
    /// with checks. A hosted sandbox then doesn't send the tree back; Docker's mounted
    /// work tree keeps it either way.
    pub discard_changes: bool,
    /// The network the run shares with its services, if it has any. Set it with
    /// [`RunningServices::apply`].
    pub services: Option<ServiceNetwork>,
}

impl RunSpec {
    /// A run of `command` on `work_tree` with no network, default limits, a 30-minute
    /// timeout and nothing read-only yet.
    pub fn new(image: Image, work_tree: impl Into<PathBuf>, command: &[&str]) -> RunSpec {
        RunSpec {
            image,
            command: command.iter().map(|s| s.to_string()).collect(),
            work_tree: work_tree.into(),
            read_only: Vec::new(),
            env: BTreeMap::new(),
            secrets: BTreeMap::new(),
            input: String::new(),
            network: Network::None,
            limits: Limits::default(),
            timeout: Duration::from_secs(30 * 60),
            discard_changes: false,
            services: None,
        }
    }

    /// Makes every protected path that exists in the work tree read-only.
    pub fn protect(&mut self, scope: &EffectiveScope) -> Result<()> {
        self.read_only = protected_paths(scope, &self.work_tree)?;
        Ok(())
    }

    /// Checks the spec. Drivers call this before every run.
    pub fn validate(&self) -> Result<()> {
        let invalid = |reason: String| Err(Error::InvalidRunSpec { reason });

        if self.command.is_empty() || self.command[0].is_empty() {
            return invalid("the command is empty".into());
        }
        if self.command.iter().any(|arg| arg.contains('\0')) {
            return invalid("the command contains a NUL byte".into());
        }
        if !self.work_tree.is_absolute() || self.work_tree.to_str().is_none() {
            return invalid("the work tree must be an absolute UTF-8 path".into());
        }
        match fs::symlink_metadata(&self.work_tree) {
            Ok(meta) if meta.is_dir() => {}
            _ => return invalid("the work tree must be an existing directory, not a symlink".into()),
        }
        for path in &self.read_only {
            check_inside(&self.work_tree, path)?;
        }

        for (name, value) in &self.env {
            check_variable(name, value)?;
            if self.secrets.contains_key(name) {
                return invalid(format!("{name} is set both as a variable and as a secret"));
            }
        }
        for (name, secret) in &self.secrets {
            check_variable(name, secret.expose())?;
            if is_reserved(name) {
                return invalid(format!(
                    "{name} cannot be a secret: it would change how the sandbox is started"
                ));
            }
        }

        if let Network::Egress { name, gateway } = &self.network {
            if !is_network_name(name) {
                return invalid(format!("{name:?} is not an egress network"));
            }
            if gateway.is_loopback() || gateway.is_unspecified() || gateway.is_multicast() {
                return invalid(format!("{gateway} is not a relay's address"));
            }
        }
        if let Network::Gateway { host, addresses } = &self.network {
            if !e2b::is_domain(host) {
                return invalid(format!("{host:?} is not the gateway's host name"));
            }
            if addresses.is_empty() {
                return invalid(format!("{host} resolved to no address"));
            }
            if let Some(address) = addresses
                .iter()
                .find(|address| address.is_loopback() || address.is_unspecified() || address.is_multicast())
            {
                return invalid(format!(
                    "{address} is not an address a sandbox can reach the gateway at"
                ));
            }
        }

        if let Some(services) = &self.services {
            let egress = match &self.network {
                Network::None => None,
                Network::Egress { name, .. } => Some(name),
                Network::Gateway { .. } => {
                    return invalid("a run that reaches the gateway by name can't have services".into());
                }
            };
            if !is_network_name(&services.name) || egress == Some(&services.name) {
                return invalid(format!("{:?} is not a services network", services.name));
            }
            if services.hosts.len() > services::MAX_SERVICES {
                return invalid(format!("a run may have at most {} services", services::MAX_SERVICES));
            }
            for (host, address) in &services.hosts {
                if !services::is_service_name(host) {
                    return invalid(format!("{host:?} is not a service name"));
                }
                if address.is_loopback() || address.is_unspecified() || address.is_multicast() {
                    return invalid(format!("{address} is not a service's address"));
                }
            }
        }

        let limits = &self.limits;
        if limits.cpu_millis == 0 || limits.pids == 0 || limits.tmp_bytes == 0 {
            return invalid("CPU, process and /tmp limits must be above zero".into());
        }
        if limits.memory_bytes < 6 * 1024 * 1024 {
            return invalid("the memory limit must be at least 6 MiB".into());
        }
        if self.timeout.is_zero() {
            return invalid("the timeout must be above zero".into());
        }
        Ok(())
    }
}

/// Whether `name` can name a Tollgate-managed Docker network, never one of Docker's own.
fn is_network_name(name: &str) -> bool {
    let valid = name.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b));
    valid && !["host", "bridge", "default", "none"].contains(&name)
}

fn check_variable(name: &str, value: &str) -> Result<()> {
    let valid = name
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !valid {
        return Err(Error::InvalidRunSpec {
            reason: format!("{name:?} is not a valid environment variable name"),
        });
    }
    if value.contains('\0') {
        return Err(Error::InvalidRunSpec {
            reason: format!("{name} contains a NUL byte"),
        });
    }
    Ok(())
}

/// Secrets reach Docker through the client's own environment (so they stay out of
/// process lists), so names the client itself reads are off limits.
fn is_reserved(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("DOCKER_")
        || name.starts_with("BUILDKIT_")
        || [
            "HOME",
            "PATH",
            "TMPDIR",
            "XDG_RUNTIME_DIR",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "NO_PROXY",
            "ALL_PROXY",
            "SSL_CERT_FILE",
            "SSL_CERT_DIR",
        ]
        .contains(&name.as_str())
}

/// Checks that `path` is a clean relative path to a file or directory inside `root`,
/// reached without passing through a symlink.
fn check_inside(root: &Path, path: &str) -> Result<()> {
    let invalid = |reason: &str| Error::InvalidRunSpec {
        reason: format!("read-only path {path:?} {reason}"),
    };
    if normalize_path(path).ok().as_deref() != Some(path) {
        return Err(invalid("is not a clean relative path"));
    }
    let mut current = root.to_path_buf();
    for part in path.split('/') {
        current.push(part);
        let meta = fs::symlink_metadata(&current).map_err(|_| invalid("does not exist in the work tree"))?;
        if meta.file_type().is_symlink() {
            return Err(invalid("goes through a symlink"));
        }
    }
    Ok(())
}

/// The paths in `work_tree` to mount read-only: each protected directory as a whole,
/// and each protected file outside one, in path order.
///
/// Symlinks are skipped: mounting one would mount whatever it points to on the host.
/// The scope check still reports any change to them.
pub fn protected_paths(scope: &EffectiveScope, work_tree: &Path) -> Result<Vec<String>> {
    let mut found = Vec::new();
    let mut pending = vec![(work_tree.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = pending.pop() {
        let listing = fs::read_dir(&dir).map_err(|e| Error::io(dir.display().to_string(), e))?;
        for item in listing {
            let item = item.map_err(|e| Error::io(dir.display().to_string(), e))?;
            let name = item.file_name();
            let name = name.to_str().ok_or_else(|| Error::InvalidPath {
                path: item.path().display().to_string(),
                reason: "file name is not valid UTF-8",
            })?;
            let relative = normalize_path(&if prefix.is_empty() {
                name.to_string()
            } else {
                format!("{prefix}/{name}")
            })?;
            let file_type = item
                .file_type()
                .map_err(|e| Error::io(item.path().display().to_string(), e))?;

            if file_type.is_symlink() {
                continue;
            }
            if scope.is_protected(&relative) {
                if file_type.is_dir() || file_type.is_file() {
                    found.push(relative);
                }
            } else if file_type.is_dir() {
                pending.push((item.path(), relative));
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Asks a sandbox to stop what it runs. Every clone is the same request, so a run can be
/// stopped from another thread. Given to a driver with its `with_stop`, it ends the run
/// under way, kills what it started and refuses to start anything more; the run returns
/// [`Error::Stopped`]. It can't be taken back.
#[derive(Clone, Debug, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    /// A request nobody has made yet.
    pub fn new() -> Stop {
        Stop::default()
    }

    /// Asks for the stop.
    pub fn ask(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether the stop was asked for.
    pub fn asked(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }

    /// [`Error::Stopped`] once the stop was asked for.
    pub(crate) fn check(&self) -> Result<()> {
        if self.asked() { Err(Error::Stopped) } else { Ok(()) }
    }
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// The command exited with this status code.
    Code(i32),
    /// The command was killed by a signal it did not trap.
    Signal,
    /// The run went past its timeout and was killed.
    TimedOut,
    /// The command was still running [`EXIT_GRACE`] after its conversation ended and its
    /// input closed, and was stopped.
    Stopped,
}

/// What happened in one run.
#[derive(Clone, Debug)]
pub struct Outcome {
    /// The driver's id for the run: the container name, or the process id.
    pub id: String,
    /// How the run ended.
    pub exit: Exit,
    /// Standard output, up to [`OUTPUT_LIMIT`] bytes.
    pub stdout: Vec<u8>,
    /// Standard error, up to [`OUTPUT_LIMIT`] bytes.
    pub stderr: Vec<u8>,
    /// Whether any output was dropped.
    pub truncated: bool,
    /// Wall-clock time from start to exit.
    pub duration: Duration,
}

impl Outcome {
    /// Whether the command exited with status 0.
    pub fn succeeded(&self) -> bool {
        self.exit == Exit::Code(0)
    }
}

/// Something that can run a [`RunSpec`].
pub trait Sandbox {
    /// Short name for reports, such as `docker`.
    fn name(&self) -> &'static str;

    /// Whether the agent is isolated from the host. Only isolated runs may hold real
    /// credentials or produce deliverable changes.
    fn isolated(&self) -> bool;

    /// Where the command sees its work tree: its working directory, as an absolute path.
    fn workdir(&self, spec: &RunSpec) -> String;

    /// Runs `spec` until it exits or its timeout passes, and reports what happened. The
    /// command reads [`RunSpec::input`] on its standard input.
    /// Returns an error only if the run could not be started or supervised.
    fn run(&self, spec: &RunSpec) -> Result<Outcome>;

    /// Runs `spec` with `conversation` talking to it over its standard input and output,
    /// then waits for it to exit as [`Conversation::talk`] describes. The outcome's
    /// stdout still holds everything the command wrote. [`RunSpec::input`] must be empty.
    /// Returns an error only if the run could not be started or supervised.
    fn converse(&self, spec: &RunSpec, conversation: &mut dyn Conversation) -> Result<Outcome>;

    /// Starts `services` for one run, on a network that reaches nothing but the run, with
    /// passwords made for it, and returns them once each accepts connections. A driver
    /// that can't keep them apart from everything else refuses, as this default does.
    fn start_services(&self, services: &Services) -> Result<RunningServices> {
        let _ = services;
        Err(Error::SandboxRefused {
            reason: "this sandbox can't keep services apart from everything else, so it runs none",
        })
    }
}

/// One side of a conversation with a running command, such as an ACP client.
pub trait Conversation {
    /// Talks with the command through `channel` until done, or until the run's timeout
    /// passes. Once this returns, the command's input is closed and it has
    /// [`EXIT_GRACE`] to exit before it is stopped.
    fn talk(&mut self, channel: &mut Channel);
}

/// What [`Channel::receive`] got from the command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Received {
    /// One line of standard output, without its newline.
    Line(Vec<u8>),
    /// A line longer than [`LINE_LIMIT`]. Its bytes were dropped.
    TooLong,
    /// The command closed its standard output, usually by exiting.
    Closed,
    /// The run's timeout passed, or it was asked to [`Stop`].
    TimedOut,
}

/// The command's standard input and output, for a [`Conversation`].
pub struct Channel {
    input: Option<Sender<Vec<u8>>>,
    lines: Receiver<Received>,
    deadline: Instant,
    stop: Stop,
}

impl Channel {
    /// Queues `line` and a newline for the command's standard input. Never waits for the
    /// command to read it. Returns `false` if the input is closed.
    pub fn send(&mut self, line: &[u8]) -> bool {
        let mut message = Vec::with_capacity(line.len() + 1);
        message.extend_from_slice(line);
        message.push(b'\n');
        self.input.as_ref().is_some_and(|input| input.send(message).is_ok())
    }

    /// The next line of the command's standard output. Waits until one arrives, the
    /// output closes, the run's timeout passes or the run is asked to stop.
    pub fn receive(&mut self) -> Received {
        loop {
            let left = self.deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || self.stop.asked() {
                return Received::TimedOut;
            }
            match self.lines.recv_timeout(left.min(STOP_POLL)) {
                Ok(received) => return received,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Received::Closed,
            }
        }
    }

    /// Closes the command's standard input once everything sent has been written.
    pub fn close(&mut self) {
        self.input = None;
    }
}

impl fmt::Debug for Channel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Channel")
            .field("open", &self.input.is_some())
            .field("deadline", &self.deadline)
            .finish()
    }
}

/// Refuses fixed input for a conversation: the conversation decides what the command reads.
pub(crate) fn check_conversation(spec: &RunSpec) -> Result<()> {
    if !spec.input.is_empty() {
        return Err(Error::InvalidRunSpec {
            reason: "a conversation run cannot also have fixed input".into(),
        });
    }
    Ok(())
}

const POLL: Duration = Duration::from_millis(20);
/// How often a quiet conversation looks whether its run was asked to stop.
const STOP_POLL: Duration = Duration::from_millis(200);
const KILL_GRACE: Duration = Duration::from_secs(10);
const DRAIN_GRACE: Duration = Duration::from_secs(2);
const LINES_BUFFERED: usize = 8;

/// What a supervised command reads on its standard input.
pub(crate) enum Input<'a> {
    /// This text, then the end of input. Empty text closes the input from the start.
    Text(&'a str),
    /// Whatever the conversation sends, until it is over.
    Conversation(&'a mut dyn Conversation),
}

impl Input<'_> {
    /// Whether the command's standard input stays open after it starts.
    pub(crate) fn interactive(&self) -> bool {
        !matches!(self, Input::Text(text) if text.is_empty())
    }
}

/// Spawns `command`, feeds its input, captures its output and enforces `timeout`. On
/// timeout, when a command outlives its conversation by [`EXIT_GRACE`], or once `asked`
/// is, `kill` kills the run; if the process is still there after a grace period, it is
/// killed directly.
pub(crate) fn supervise(
    mut command: Command,
    label: &str,
    timeout: Duration,
    input: Input<'_>,
    asked: &Stop,
    kill: impl FnOnce(&mut Child),
) -> Result<Outcome> {
    asked.check()?;
    let failed = |message: String| Error::Command {
        command: label.to_string(),
        message,
    };
    command
        .stdin(if input.interactive() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let deadline = started + timeout;
    let mut child = command.spawn().map_err(|e| failed(e.to_string()))?;
    let feed = child.stdin.take().map(feed);
    let (line_sender, lines) = mpsc::sync_channel(LINES_BUFFERED);
    let conversing = matches!(input, Input::Conversation(_));
    let stdout = Capture::start(child.stdout.take(), conversing.then_some(line_sender));
    let stderr = Capture::start(child.stderr.take(), None);

    let mut wait_for = deadline;
    let mut panicked = false;
    match input {
        Input::Text(text) => {
            if let Some(feed) = feed {
                let _ = feed.send(text.as_bytes().to_vec());
            }
        }
        Input::Conversation(conversation) => {
            let mut channel = Channel {
                input: feed,
                lines,
                deadline,
                stop: asked.clone(),
            };
            // A conversation that panics still ends the run the normal way below, so the
            // command is never left running with the work tree mounted.
            panicked = panic::catch_unwind(AssertUnwindSafe(|| conversation.talk(&mut channel))).is_err();
            drop(channel);
            wait_for = deadline.min(Instant::now() + EXIT_GRACE);
        }
    }

    let mut exit = None;
    let status = match wait_until(&mut child, wait_for, asked).map_err(|e| failed(e.to_string()))? {
        Some(status) => status,
        None => {
            exit = Some(if wait_for < deadline {
                Exit::Stopped
            } else {
                Exit::TimedOut
            });
            kill(&mut child);
            match wait_until(&mut child, Instant::now() + KILL_GRACE, &Stop::new())
                .map_err(|e| failed(e.to_string()))?
            {
                Some(status) => status,
                None => {
                    let _ = child.kill();
                    child.wait().map_err(|e| failed(e.to_string()))?
                }
            }
        }
    };
    let duration = started.elapsed();

    let deadline = Instant::now() + DRAIN_GRACE;
    let (stdout, stdout_cut) = stdout.finish(deadline);
    let (stderr, stderr_cut) = stderr.finish(deadline);
    asked.check()?;
    if panicked {
        return Err(failed("the conversation with the command panicked".to_string()));
    }
    let exit = exit.unwrap_or(match status.code() {
        Some(code) => Exit::Code(code),
        None => Exit::Signal,
    });
    Ok(Outcome {
        id: child.id().to_string(),
        exit,
        stdout,
        stderr,
        truncated: stdout_cut || stderr_cut,
        duration,
    })
}

/// Waits for `child` to exit: `None` once `deadline` passes or `stop` is asked for.
fn wait_until(child: &mut Child, deadline: Instant, stop: &Stop) -> std::io::Result<Option<std::process::ExitStatus>> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline || stop.asked() {
            return Ok(None);
        }
        thread::sleep(POLL);
    }
}

/// Writes what it is sent to the command's standard input on its own thread, so a
/// command that never reads cannot block the supervisor. Dropping the sender closes the
/// input once everything sent has been written.
fn feed(mut stdin: ChildStdin) -> Sender<Vec<u8>> {
    let (sender, receiver) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        for bytes in receiver {
            if stdin.write_all(&bytes).and_then(|()| stdin.flush()).is_err() {
                break;
            }
        }
    });
    sender
}

/// Reads a pipe on its own thread so a chatty command never blocks on a full pipe.
struct Capture {
    data: Arc<Mutex<(Vec<u8>, bool)>>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// Starts reading `pipe`. With `lines`, also sends each line to a conversation, for
    /// as long as it listens.
    fn start(pipe: Option<impl Read + Send + 'static>, lines: Option<SyncSender<Received>>) -> Capture {
        let data = Arc::new(Mutex::new((Vec::new(), false)));
        let thread = pipe.map(|mut pipe| {
            let data = Arc::clone(&data);
            let mut lines = lines.map(Lines::new);
            thread::spawn(move || {
                let mut buffer = [0u8; 8192];
                loop {
                    let read = match pipe.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(read) => read,
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    };
                    {
                        let mut data = data.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                        let room = OUTPUT_LIMIT - data.0.len();
                        data.0.extend_from_slice(&buffer[..read.min(room)]);
                        data.1 |= read > room;
                    }
                    if let Some(lines) = &mut lines {
                        lines.feed(&buffer[..read]);
                    }
                }
                if let Some(lines) = &mut lines {
                    lines.finish();
                }
            })
        });
        Capture { data, thread }
    }

    /// The captured bytes and whether any were dropped. A pipe still open at `deadline`
    /// (held by an escaped child process) is abandoned and counts as truncated.
    fn finish(self, deadline: Instant) -> (Vec<u8>, bool) {
        let mut abandoned = false;
        if let Some(thread) = self.thread {
            while !thread.is_finished() && Instant::now() < deadline {
                thread::sleep(POLL);
            }
            if thread.is_finished() {
                let _ = thread.join();
            } else {
                abandoned = true;
            }
        }
        let mut data = self.data.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        (std::mem::take(&mut data.0), data.1 || abandoned)
    }
}

/// Splits output into lines for a conversation, dropping lines over [`LINE_LIMIT`].
struct Lines {
    sink: Option<SyncSender<Received>>,
    pending: Vec<u8>,
    too_long: bool,
}

impl Lines {
    fn new(sink: SyncSender<Received>) -> Lines {
        Lines {
            sink: Some(sink),
            pending: Vec::new(),
            too_long: false,
        }
    }

    fn feed(&mut self, mut bytes: &[u8]) {
        while self.sink.is_some() {
            match bytes.iter().position(|&b| b == b'\n') {
                Some(end) => {
                    self.push(&bytes[..end]);
                    self.emit();
                    bytes = &bytes[end + 1..];
                }
                None => {
                    self.push(bytes);
                    return;
                }
            }
        }
    }

    fn push(&mut self, bytes: &[u8]) {
        if self.too_long {
            return;
        }
        if self.pending.len() + bytes.len() > LINE_LIMIT {
            self.too_long = true;
            self.pending = Vec::new();
        } else {
            self.pending.extend_from_slice(bytes);
        }
    }

    fn emit(&mut self) {
        let line = if self.too_long {
            Received::TooLong
        } else {
            Received::Line(std::mem::take(&mut self.pending))
        };
        self.too_long = false;
        // A conversation that stopped listening gets nothing more; the output is still captured.
        if self.sink.as_ref().is_some_and(|sink| sink.send(line).is_err()) {
            self.sink = None;
        }
    }

    /// Sends a last line that had no newline, if there is one.
    fn finish(&mut self) {
        if self.too_long || !self.pending.is_empty() {
            self.emit();
        }
        self.sink = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::ScopeRules;

    const DIGEST: &str = "5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028";

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Scratch {
            let dir = std::env::temp_dir().join(format!("tollgate-sandbox-unit-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }

        fn file(&self, relative: &str) {
            let path = self.0.join(relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "x").unwrap();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = crate::tree::remove_tree(&self.0);
        }
    }

    fn image() -> Image {
        Image::pinned(&format!("busybox@sha256:{DIGEST}")).unwrap()
    }

    #[test]
    fn images_must_be_pinned_by_digest() {
        assert!(Image::pinned("busybox:1.37").is_err());
        assert!(Image::pinned("busybox@sha256:abc").is_err());
        assert!(Image::pinned(&format!("busybox@sha256:{}", DIGEST.to_uppercase())).is_err());
        assert!(Image::pinned(&format!("--privileged@sha256:{DIGEST}")).is_err());
        assert!(Image::pinned(&format!("Busybox@sha256:{DIGEST}")).is_err());
        assert!(Image::pinned(&format!("@sha256:{DIGEST}")).is_err());
        let image = Image::pinned(&format!("registry.example.com:5000/team/agent@sha256:{DIGEST}")).unwrap();
        assert!(image.as_str().ends_with(DIGEST));
    }

    #[test]
    fn secrets_never_show_in_debug_output() {
        let scratch = Scratch::new("debug");
        let mut spec = RunSpec::new(image(), &scratch.0, &["true"]);
        spec.secrets.insert("MODEL_KEY".into(), Secret::new("sk-live-123"));
        let shown = format!("{spec:?}");
        assert!(!shown.contains("sk-live-123"), "{shown}");
        assert!(shown.contains("MODEL_KEY"));
    }

    #[test]
    fn validation_rejects_unsafe_specs() {
        let scratch = Scratch::new("validate");
        let base = RunSpec::new(image(), &scratch.0, &["true"]);
        assert!(base.validate().is_ok());

        let mut cases: Vec<(&str, RunSpec)> = Vec::new();
        let mut add = |name, change: &dyn Fn(&mut RunSpec)| {
            let mut spec = base.clone();
            change(&mut spec);
            cases.push((name, spec));
        };
        add("empty command", &|s| s.command.clear());
        add("relative work tree", &|s| s.work_tree = PathBuf::from("work"));
        add("missing work tree", &|s| s.work_tree = s.work_tree.join("missing"));
        add("unclean read-only path", &|s| s.read_only = vec!["../etc".into()]);
        add("missing read-only path", &|s| s.read_only = vec!["tests".into()]);
        add("bad variable name", &|s| {
            s.env.insert("1X".into(), "v".into());
        });
        add("variable name with =", &|s| {
            s.env.insert("A=B".into(), "v".into());
        });
        add("NUL in a value", &|s| {
            s.env.insert("A".into(), "a\0b".into());
        });
        for reserved in ["DOCKER_HOST", "HOME", "https_proxy", "Path"] {
            add("reserved secret", &|s| {
                s.secrets.insert(reserved.into(), Secret::new("x"));
            });
        }
        add("same name twice", &|s| {
            s.env.insert("KEY".into(), "a".into());
            s.secrets.insert("KEY".into(), Secret::new("b"));
        });
        for network in ["host", "bridge", "container:abc", ""] {
            add("host or default network", &|s| {
                s.network = Network::Egress {
                    name: network.into(),
                    gateway: [172, 18, 0, 2].into(),
                }
            });
        }
        for gateway in ["127.0.0.1", "0.0.0.0", "::1", "224.0.0.1"] {
            add("not a relay's address", &|s| {
                s.network = Network::Egress {
                    name: "tollgate-egress".into(),
                    gateway: gateway.parse().unwrap(),
                }
            });
        }
        add("tiny memory", &|s| s.limits.memory_bytes = 1024);
        add("zero pids", &|s| s.limits.pids = 0);
        add("zero timeout", &|s| s.timeout = Duration::ZERO);

        for (name, spec) in cases {
            assert!(
                matches!(spec.validate(), Err(Error::InvalidRunSpec { .. })),
                "{name}: {spec:?}"
            );
        }

        let mut egress = base.clone();
        egress.network = Network::Egress {
            name: "tollgate-egress".into(),
            gateway: [172, 18, 0, 2].into(),
        };
        assert!(egress.validate().is_ok());
    }

    fn line(text: &str) -> Received {
        Received::Line(text.as_bytes().to_vec())
    }

    #[test]
    fn output_is_split_into_lines_and_overlong_lines_are_dropped() {
        let (sender, receiver) = mpsc::sync_channel(64);
        let mut lines = Lines::new(sender);
        lines.feed(b"one\ntw");
        lines.feed(b"o\n\nthree\n");
        lines.feed(&vec![b'x'; LINE_LIMIT]);
        lines.feed(b"\n");
        lines.feed(&vec![b'y'; LINE_LIMIT]);
        lines.feed(b"y\nafter\nno newline");
        lines.finish();

        let received: Vec<Received> = receiver.iter().collect();
        assert_eq!(received.len(), 8);
        assert_eq!(received[..4], [line("one"), line("two"), line(""), line("three")]);
        assert_eq!(
            received[4],
            Received::Line(vec![b'x'; LINE_LIMIT]),
            "exactly the limit is fine"
        );
        assert_eq!(received[5..], [Received::TooLong, line("after"), line("no newline")]);
    }

    #[test]
    fn lines_stop_once_nobody_listens() {
        let (sender, receiver) = mpsc::sync_channel(1);
        let mut lines = Lines::new(sender);
        drop(receiver);
        lines.feed(b"a\nb\nc\n");
        lines.finish();
        assert!(lines.sink.is_none());
        assert!(lines.pending.is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_conversation_that_panics_still_ends_the_run() {
        struct Panics;
        impl Conversation for Panics {
            fn talk(&mut self, _channel: &mut Channel) {
                panic!("a bug in the conversation");
            }
        }
        let mut command = Command::new("sleep");
        command.arg("300");
        let started = Instant::now();
        let result = supervise(
            command,
            "sleep",
            Duration::from_secs(120),
            Input::Conversation(&mut Panics),
            &Stop::new(),
            |child| {
                let _ = child.kill();
            },
        );
        assert!(
            matches!(&result, Err(Error::Command { message, .. }) if message.contains("panicked")),
            "{result:?}"
        );
        let elapsed = started.elapsed();
        assert!(
            elapsed >= EXIT_GRACE && elapsed < Duration::from_secs(60),
            "{elapsed:?}"
        );
    }

    #[test]
    fn a_conversation_cannot_also_have_fixed_input() {
        let scratch = Scratch::new("conversation");
        let mut spec = RunSpec::new(image(), &scratch.0, &["agent"]);
        assert!(check_conversation(&spec).is_ok());
        spec.input = "hello".into();
        assert!(matches!(check_conversation(&spec), Err(Error::InvalidRunSpec { .. })));
    }

    #[test]
    fn protected_directories_are_mounted_whole_and_symlinks_never() {
        let scratch = Scratch::new("protect");
        for file in [
            "src/lib.rs",
            "src/Cargo.lock",
            "Cargo.lock",
            "tests/unit/a.rs",
            "tests/b.rs",
            ".github/workflows/ci.yml",
            "docs/guide.md",
        ] {
            scratch.file(file);
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc", scratch.0.join("docs/protected-link")).unwrap();

        let rules = ScopeRules::new(
            "repo",
            Some(&["**"]),
            &["tests/**", "**/*.lock", ".github", "docs/protected-link"],
            None,
        )
        .unwrap();
        let scope = EffectiveScope::resolve(&[rules]).unwrap();
        assert_eq!(
            protected_paths(&scope, &scratch.0).unwrap(),
            [".github", "Cargo.lock", "src/Cargo.lock", "tests"]
        );

        let mut spec = RunSpec::new(image(), &scratch.0, &["true"]);
        spec.protect(&scope).unwrap();
        assert!(spec.validate().is_ok());
    }
}
