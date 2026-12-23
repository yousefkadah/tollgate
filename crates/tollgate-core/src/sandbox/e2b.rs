//! E2B: a run in a Firecracker microVM in E2B's cloud.
//!
//! The trust core has no HTTP client, so a [`Transport`] the caller provides carries
//! each request. Everything else is decided here: what the sandbox may reach, what runs
//! as root and what as the agent's user, how much of the command's output and tree is
//! taken back, and when a run has gone on too long.
//!
//! One run is one sandbox, created for the run and killed after it, however it ends:
//!
//! 1. Create the sandbox from the E2B template registered for the run's image, with all
//!    outbound traffic denied, or allowed only to the model gateway's addresses
//!    ([`Network::Gateway`]), and its ports closed to the public.
//! 2. Upload the work tree as a tar archive, and the run's input.
//! 3. As root: make the agent's user if the template lacks it, unpack the tree into
//!    [`WORKDIR`] and give it to that user, make the read-only paths root's and
//!    unwritable, and the directories above them root's with the sticky bit so they
//!    can't be moved away, and map the gateway's name in the hosts file.
//! 4. As the agent's user: check it can't become root, then run the command in
//!    [`WORKDIR`] with the run's input on its standard input, until it exits or its
//!    timeout passes.
//! 5. Unless the caller discards changes, archive [`WORKDIR`] as root, download it, and
//!    replace the local work tree with it: read strictly ([`Bundle::from_tar`]) and
//!    written never through a symlink.
//!
//! A read-only path holds only as long as the agent's user can't become root, so a run
//! whose user is root or has `sudo` or `doas` without a password is refused. Another
//! way up, such as a setuid program in the template, would defeat it, and then only the
//! scope check, which runs regardless, stops a change to a read-only path.
//! Conversations, which ACP agents need, aren't supported yet.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{Conversation, Exit, Image, Network, OUTPUT_LIMIT, Outcome, RunSpec, Sandbox, Secret, Stop, WORKDIR};
use crate::bundle::Bundle;
use crate::json::{self, Value};
use crate::tree;
use crate::{Error, Result};

/// The sandbox's name in reports and rules.
pub const NAME: &str = "e2b";

/// How large a tree a sandbox may send back by default: 1 GiB.
pub const TREE_LIMIT: u64 = 1024 * 1024 * 1024;

/// The port of envd, the agent inside every E2B sandbox that runs commands and files.
const ENVD_PORT: u16 = 49983;
const TREE: &str = "/tmp/tollgate-tree.tar";
const INPUT: &str = "/tmp/tollgate-input";
/// In a directory only root may enter, made before the agent runs, so the agent can't
/// plant a file or link there for root to write through.
const RETURNED: &str = "/tmp/tollgate/returned.tar";
/// The time a sandbox gets on top of its command's timeout, to receive the tree, set it
/// up and send it back.
const SETUP_TIME: Duration = Duration::from_secs(10 * 60);
/// How often envd sends keep-alive events while a command is quiet, so the run notices
/// its deadline even then.
const KEEPALIVE_SECONDS: u64 = 5;
/// The longest wait for the next piece of a response.
const READ_TIMEOUT: Duration = Duration::from_secs(4 * KEEPALIVE_SECONDS);
/// The largest message envd's process stream may send, and the largest control-plane
/// answer read.
const MESSAGE_LIMIT: usize = 16 * 1024 * 1024;
/// Output kept from the commands that set up and collect the tree.
const SETUP_OUTPUT: usize = 64 * 1024;

/// The user agents run as unless another is named. Setup makes it if the template has
/// no such user, which E2B's own `user`, with its `sudo`, can't stand in for.
pub const USER: &str = "tollgate";

/// Unpacks the tree and protects the read-only paths. Arguments: the agent's user, the
/// hosts file lines to add, then the read-only paths. Nothing is ever interpolated, and
/// no link in the tree is followed: this runs as root.
///
/// A read-only path is root's and unwritable. Each directory above it is root's too,
/// with the sticky bit and open to all, as `/tmp` is: the agent may add and remove its
/// own files there, but not move or remove root's, the read-only path among them.
const SETUP: &str = r#"set -eu
user=$1
hosts=$2
shift 2
if ! id -u "$user" >/dev/null 2>&1; then
  useradd -m "$user" 2>/dev/null || adduser -D "$user"
fi
rm -rf /work /tmp/tollgate
mkdir -m 0700 /tmp/tollgate
mkdir /work
tar -xf /tmp/tollgate-tree.tar -C /work
rm -f /tmp/tollgate-tree.tar
find /work -exec chown -h "$user" {} +
chmod 0644 /tmp/tollgate-input
cd /work
for path in "$@"; do
  if [ -L "$path" ] || ! [ -e "$path" ]; then
    echo "the read-only path $path is not a file or directory in the tree" >&2
    exit 1
  fi
  dir=$(dirname "$path")
  while :; do
    chown root "$dir"
    chmod 1777 "$dir"
    [ "$dir" = . ] && break
    dir=$(dirname "$dir")
  done
done
for path in "$@"; do
  find "$path" -exec chown -h root {} +
  find "$path" ! -type l -exec chmod a-w {} +
done
if [ -n "$hosts" ]; then printf '%s\n' "$hosts" >> /etc/hosts; fi
"#;

/// Run as the agent's user: fails if it is root or can become root without a password.
const UNPRIVILEGED: &str = r#"if [ "$(id -u)" = 0 ]; then
  echo "$(id -un) is root" >&2
  exit 1
fi
for tool in sudo doas; do
  if command -v "$tool" >/dev/null 2>&1 && "$tool" -n true >/dev/null 2>&1; then
    echo "$(id -un) can become root with $tool, so read-only paths wouldn't hold: name another user" >&2
    exit 1
  fi
done"#;

/// Runs the command with the run's input on its standard input.
const WITH_INPUT: &str = r#"exec "$@" < /tmp/tollgate-input"#;

const COLLECT: &str = "tar -cf /tmp/tollgate/returned.tar -C /work .";

/// An HTTP method.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// GET
    Get,
    /// POST
    Post,
    /// DELETE
    Delete,
}

/// A request body.
#[derive(Clone, PartialEq, Eq)]
pub enum Body {
    /// No body.
    Empty,
    /// JSON, sent as `application/json`.
    Json(String),
    /// A Connect streaming request, already enveloped, sent as `application/connect+json`.
    Connect(Vec<u8>),
    /// A file, sent as `multipart/form-data` with one part named `file`.
    File(Vec<u8>),
}

/// One HTTPS request for a [`Transport`] to send. Its headers can hold the E2B API key
/// and a sandbox's access tokens, so `Debug` shows only the method and URL.
#[derive(Clone)]
pub struct Request {
    /// The method.
    pub method: Method,
    /// The full `https://` URL.
    pub url: String,
    /// Headers to send as given, besides the body's content type.
    pub headers: Vec<(&'static str, Secret)>,
    /// The body.
    pub body: Body,
    /// The longest wait for the response to start and for each piece of it after.
    pub timeout: Duration,
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("method", &self.method)
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

/// Where a [`Transport`] puts a response as it arrives.
pub trait Reply {
    /// The response's status code, given once before any of its body.
    fn status(&mut self, status: u16) -> Result<()>;
    /// The next piece of the body. An error stops the response being read.
    fn chunk(&mut self, bytes: &[u8]) -> Result<()>;
}

/// Carries requests to E2B over HTTPS.
pub trait Transport: Send + Sync {
    /// Sends `request` and hands `reply` its response: the status, then the body in
    /// pieces as they arrive. Returns the first error from `reply` as soon as it comes,
    /// without reading further, or an error if the request could not be sent or read.
    fn send(&self, request: &Request, reply: &mut dyn Reply) -> Result<()>;
}

/// Runs commands in E2B sandboxes. See the module documentation.
pub struct E2bSandbox {
    transport: Arc<dyn Transport>,
    api_key: Secret,
    domain: String,
    templates: BTreeMap<String, String>,
    user: String,
    tree_limit: u64,
    stop: Stop,
}

impl fmt::Debug for E2bSandbox {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("E2bSandbox")
            .field("domain", &self.domain)
            .field("templates", &self.templates)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

impl E2bSandbox {
    /// A driver for the E2B deployment at `domain` (`e2b.app` for E2B's own cloud), with
    /// no templates yet and commands run as `user`.
    pub fn new(transport: Arc<dyn Transport>, api_key: Secret, domain: &str) -> Result<E2bSandbox> {
        if api_key.expose().trim().is_empty() || !is_domain(domain) {
            return Err(Error::SandboxRefused {
                reason: "E2B needs an API key and a domain such as e2b.app",
            });
        }
        Ok(E2bSandbox {
            transport,
            api_key,
            domain: domain.to_string(),
            templates: BTreeMap::new(),
            user: USER.to_string(),
            tree_limit: TREE_LIMIT,
            stop: Stop::new(),
        })
    }

    /// Runs `image` from the E2B template `template`, which must have been built from
    /// exactly that image: E2B runs templates, and Tollgate can't check what one holds.
    pub fn with_template(mut self, image: &Image, template: &str) -> Result<E2bSandbox> {
        let valid = !template.is_empty()
            && template.len() <= 128
            && template
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_./:".contains(&b));
        if !valid {
            return Err(Error::InvalidRunSpec {
                reason: format!("{template:?} is not an E2B template name"),
            });
        }
        self.templates.insert(image.as_str().to_string(), template.to_string());
        Ok(self)
    }

    /// Runs commands as `user` rather than [`USER`]. Setup makes it if the template
    /// lacks it; a run is refused if it can become root.
    pub fn with_user(mut self, user: &str) -> Result<E2bSandbox> {
        let valid = user.bytes().next().is_some_and(|b| b.is_ascii_lowercase() || b == b'_')
            && user.len() <= 32
            && user
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b));
        if !valid || user == "root" {
            return Err(Error::InvalidRunSpec {
                reason: format!("{user:?} can't run agents in E2B: name a user other than root"),
            });
        }
        self.user = user.to_string();
        Ok(self)
    }

    /// Refuses trees bigger than `bytes` when a sandbox sends one back.
    pub fn with_tree_limit(mut self, bytes: u64) -> E2bSandbox {
        self.tree_limit = bytes;
        self
    }

    /// Ends what runs, and starts nothing more, once `stop` is asked for.
    pub fn with_stop(mut self, stop: &Stop) -> E2bSandbox {
        self.stop = stop.clone();
        self
    }

    fn launch(&self, spec: &RunSpec) -> Result<Outcome> {
        spec.validate()?;
        self.stop.check()?;
        if spec.services.is_some() {
            return Err(Error::SandboxRefused {
                reason: "this sandbox can't keep services apart from everything else, so it runs none",
            });
        }
        let gateway = match &spec.network {
            Network::None => None,
            Network::Gateway { host, addresses } => {
                if !addresses.iter().all(IpAddr::is_ipv4) {
                    return Err(Error::InvalidRunSpec {
                        reason: "an E2B sandbox reaches the gateway over IPv4 only".into(),
                    });
                }
                Some((host.as_str(), addresses.as_slice()))
            }
            Network::Egress { .. } => {
                return Err(Error::SandboxRefused {
                    reason: "an E2B sandbox can't join a Docker network; give it the gateway's public name",
                });
            }
        };
        let template = self
            .templates
            .get(spec.image.as_str())
            .ok_or_else(|| Error::InvalidRunSpec {
                reason: format!("no E2B template is registered for {}", spec.image.as_str()),
            })?;
        let tree = Bundle::tree(&spec.work_tree)?.to_tar()?;

        let sandbox = self.create(template, spec.timeout, gateway.map(|(_, addresses)| addresses))?;
        sandbox.upload(TREE, tree)?;
        sandbox.upload(INPUT, spec.input.as_bytes().to_vec())?;
        let hosts = gateway
            .map(|(host, addresses)| {
                let lines: Vec<String> = addresses.iter().map(|address| format!("{address} {host}")).collect();
                lines.join("\n")
            })
            .unwrap_or_default();
        let mut setup = vec!["sh", "-c", SETUP, "sh", self.user.as_str(), hosts.as_str()];
        setup.extend(spec.read_only.iter().map(String::as_str));
        sandbox.prepare("set up the sandbox", "root", &setup)?;
        sandbox.prepare(
            "check the agent's user can't become root",
            &self.user,
            &["sh", "-c", UNPRIVILEGED],
        )?;

        let mut command: Vec<String> = ["sh", "-c", WITH_INPUT, "sh"].map(String::from).to_vec();
        command.extend(spec.command.iter().cloned());
        let mut envs = spec.env.clone();
        envs.extend(
            spec.secrets
                .iter()
                .map(|(name, secret)| (name.clone(), secret.expose().to_string())),
        );
        let started = Instant::now();
        let ran = sandbox.process(
            &self.user,
            &command,
            &envs,
            WORKDIR,
            started + spec.timeout,
            OUTPUT_LIMIT,
        )?;

        if ran.exit != Exit::TimedOut && !spec.discard_changes {
            sandbox.prepare("archive the work tree", "root", &["sh", "-c", COLLECT])?;
            let returned = sandbox.download(RETURNED, self.tree_limit)?;
            replace(&spec.work_tree, &Bundle::from_tar(&returned)?)?;
        }
        Ok(Outcome {
            id: sandbox.id.clone(),
            exit: ran.exit,
            stdout: ran.stdout,
            stderr: ran.stderr,
            truncated: ran.truncated,
            duration: ran.duration,
        })
    }

    fn create(&self, template: &str, timeout: Duration, gateway: Option<&[IpAddr]>) -> Result<Live<'_>> {
        let lifetime = timeout
            .saturating_add(SETUP_TIME * 2)
            .as_secs()
            .clamp(1, i32::MAX as u64);
        let denied = ("denyOut".to_string(), strings(["0.0.0.0/0"]));
        let closed = ("allowPublicTraffic".to_string(), Value::Bool(false));
        let mut body = vec![
            ("templateID".to_string(), Value::String(template.to_string())),
            ("timeout".to_string(), Value::Number(lifetime.to_string())),
            (
                "metadata".to_string(),
                Value::Object(vec![("tollgate".into(), Value::String("run".into()))]),
            ),
        ];
        match gateway {
            None => {
                body.push(("allow_internet_access".to_string(), Value::Bool(false)));
                body.push(("network".to_string(), Value::Object(vec![denied, closed])));
            }
            Some(addresses) => {
                let allowed = strings(addresses.iter().map(|address| format!("{address}/32")));
                let network = vec![("allowOut".to_string(), allowed), denied, closed];
                body.push(("network".to_string(), Value::Object(network)));
            }
        }
        let request = Request {
            method: Method::Post,
            url: format!("https://api.{}/v2/sandboxes", self.domain),
            headers: vec![("x-api-key", self.api_key.clone())],
            body: Body::Json(Value::Object(body).encode()),
            timeout: Duration::from_secs(120),
        };
        let answer = self.call("create an E2B sandbox", &request, 201)?;
        let created = json(&answer)?;
        let field = |name: &str| created.get(name).and_then(Value::as_str).map(str::to_string);
        let id = field("sandboxID")
            .filter(|id| !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))
            .ok_or_else(|| refused("E2B created a sandbox without a usable ID"))?;
        // From here on the sandbox is killed however the run ends.
        let mut live = Live {
            owner: self,
            envd: String::new(),
            access: field("envdAccessToken").map(Secret::new),
            traffic: field("trafficAccessToken").map(Secret::new),
            id,
        };
        let domain = field("domain").unwrap_or_else(|| self.domain.clone());
        if !is_domain(&domain) {
            return Err(refused("E2B gave the sandbox a domain that isn't a host name"));
        }
        live.envd = format!("https://{ENVD_PORT}-{}.{domain}", live.id);
        Ok(live)
    }

    /// Sends a request whose whole answer is small, and returns it if it has `expected`
    /// status.
    fn call(&self, what: &str, request: &Request, expected: u16) -> Result<Vec<u8>> {
        let mut answer = Answer::new(MESSAGE_LIMIT);
        self.transport.send(request, &mut answer)?;
        if answer.status != Some(expected) && !(expected == 200 && answer.status == Some(204)) {
            return Err(failed(what, answer.status, &answer.body));
        }
        Ok(answer.body)
    }

    fn kill(&self, id: &str) {
        let request = Request {
            method: Method::Delete,
            url: format!("https://api.{}/sandboxes/{id}", self.domain),
            headers: vec![("x-api-key", self.api_key.clone())],
            body: Body::Empty,
            timeout: Duration::from_secs(60),
        };
        let _ = self.call("kill the E2B sandbox", &request, 204);
    }
}

impl Sandbox for E2bSandbox {
    fn name(&self) -> &'static str {
        NAME
    }

    fn isolated(&self) -> bool {
        true
    }

    fn workdir(&self, _spec: &RunSpec) -> String {
        WORKDIR.to_string()
    }

    fn run(&self, spec: &RunSpec) -> Result<Outcome> {
        self.launch(spec)
    }

    fn converse(&self, _spec: &RunSpec, _conversation: &mut dyn Conversation) -> Result<Outcome> {
        Err(Error::SandboxRefused {
            reason: "E2B sandboxes don't hold conversations yet, so ACP agents can't run in them",
        })
    }
}

/// A sandbox that exists, killed when this is dropped.
struct Live<'a> {
    owner: &'a E2bSandbox,
    id: String,
    envd: String,
    access: Option<Secret>,
    traffic: Option<Secret>,
}

impl Drop for Live<'_> {
    fn drop(&mut self) {
        self.owner.kill(&self.id);
    }
}

/// What a command in the sandbox did.
struct Ran {
    exit: Exit,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    truncated: bool,
    duration: Duration,
}

impl Live<'_> {
    fn headers(&self, user: Option<&str>) -> Vec<(&'static str, Secret)> {
        let mut headers = vec![
            ("e2b-sandbox-id", Secret::new(self.id.clone())),
            ("e2b-sandbox-port", Secret::new(ENVD_PORT.to_string())),
        ];
        if let Some(access) = &self.access {
            headers.push(("x-access-token", access.clone()));
        }
        if let Some(traffic) = &self.traffic {
            headers.push(("e2b-traffic-access-token", traffic.clone()));
        }
        if let Some(user) = user {
            headers.push((
                "authorization",
                Secret::new(format!("Basic {}", base64(format!("{user}:").as_bytes()))),
            ));
        }
        headers
    }

    fn file_url(&self, path: &str) -> String {
        format!("{}/files?path={}&username=root", self.envd, percent(path))
    }

    fn upload(&self, path: &str, bytes: Vec<u8>) -> Result<()> {
        let request = Request {
            method: Method::Post,
            url: self.file_url(path),
            headers: self.headers(None),
            body: Body::File(bytes),
            timeout: Duration::from_secs(300),
        };
        self.owner.call("upload to the E2B sandbox", &request, 200).map(|_| ())
    }

    fn download(&self, path: &str, limit: u64) -> Result<Vec<u8>> {
        let request = Request {
            method: Method::Get,
            url: self.file_url(path),
            headers: self.headers(None),
            body: Body::Empty,
            timeout: Duration::from_secs(300),
        };
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        let mut answer = Answer::new(limit);
        self.owner.transport.send(&request, &mut answer)?;
        if answer.status != Some(200) {
            return Err(failed("download from the E2B sandbox", answer.status, &answer.body));
        }
        Ok(answer.body)
    }

    /// Runs a command of Tollgate's own as `user`, which must succeed.
    fn prepare(&self, what: &str, user: &str, command: &[&str]) -> Result<()> {
        let command: Vec<String> = command.iter().map(|arg| arg.to_string()).collect();
        let deadline = Instant::now() + SETUP_TIME;
        let ran = self.process(user, &command, &BTreeMap::new(), "/", deadline, SETUP_OUTPUT)?;
        if ran.exit != Exit::Code(0) {
            return Err(Error::Command {
                command: format!("e2b: {what}"),
                message: String::from_utf8_lossy(&ran.stderr).trim().to_string(),
            });
        }
        Ok(())
    }

    fn process(
        &self,
        user: &str,
        command: &[String],
        envs: &BTreeMap<String, String>,
        cwd: &str,
        deadline: Instant,
        limit: usize,
    ) -> Result<Ran> {
        let (cmd, args) = command.split_first().ok_or_else(|| refused("an empty command"))?;
        let config = Value::Object(vec![
            ("cmd".into(), Value::String(cmd.clone())),
            ("args".into(), strings(args.iter().cloned())),
            (
                "envs".into(),
                Value::Object(
                    envs.iter()
                        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                        .collect(),
                ),
            ),
            ("cwd".into(), Value::String(cwd.to_string())),
        ]);
        let start = Value::Object(vec![("process".into(), config), ("stdin".into(), Value::Bool(false))]);
        let mut headers = self.headers(Some(user));
        let left = deadline.saturating_duration_since(Instant::now());
        headers.push(("connect-protocol-version", Secret::new("1")));
        headers.push(("connect-timeout-ms", Secret::new(left.as_millis().max(1).to_string())));
        headers.push(("keepalive-ping-interval", Secret::new(KEEPALIVE_SECONDS.to_string())));
        let request = Request {
            method: Method::Post,
            url: format!("{}/process.Process/Start", self.envd),
            headers,
            body: Body::Connect(envelope(0, start.encode().as_bytes())),
            timeout: READ_TIMEOUT,
        };

        let started = Instant::now();
        let mut stream = ProcessStream::new(deadline, self.owner.stop.clone(), limit);
        let sent = self.owner.transport.send(&request, &mut stream);
        let duration = started.elapsed();
        self.owner.stop.check()?;
        if stream.timed_out || (sent.is_err() && Instant::now() >= deadline) {
            return Ok(stream.ran(Exit::TimedOut, duration));
        }
        sent?;
        if stream.status != Some(200) {
            return Err(failed(
                "run a command in the E2B sandbox",
                stream.status,
                &stream.refusal,
            ));
        }
        match stream.finish()? {
            Finish::Exited(exit) => Ok(stream.ran(exit, duration)),
            Finish::DeadlineExceeded => Ok(stream.ran(Exit::TimedOut, duration)),
        }
    }
}

/// A small answer, kept whole up to a limit.
struct Answer {
    status: Option<u16>,
    body: Vec<u8>,
    limit: usize,
}

impl Answer {
    fn new(limit: usize) -> Answer {
        Answer {
            status: None,
            body: Vec::new(),
            limit,
        }
    }
}

impl Reply for Answer {
    fn status(&mut self, status: u16) -> Result<()> {
        self.status = Some(status);
        Ok(())
    }

    fn chunk(&mut self, bytes: &[u8]) -> Result<()> {
        if self.body.len().saturating_add(bytes.len()) > self.limit {
            return Err(refused("an E2B answer is larger than Tollgate takes"));
        }
        self.body.extend_from_slice(bytes);
        Ok(())
    }
}

enum Finish {
    Exited(Exit),
    DeadlineExceeded,
}

/// The events of one process, read from envd's Connect stream as they arrive.
struct ProcessStream {
    status: Option<u16>,
    refusal: Vec<u8>,
    frames: Frames,
    deadline: Instant,
    stop: Stop,
    timed_out: bool,
    limit: usize,
    started: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    truncated: bool,
    end: Option<Exit>,
    error: Option<(String, String)>,
}

impl ProcessStream {
    fn new(deadline: Instant, stop: Stop, limit: usize) -> ProcessStream {
        ProcessStream {
            status: None,
            refusal: Vec::new(),
            frames: Frames::default(),
            deadline,
            stop,
            timed_out: false,
            limit,
            started: false,
            stdout: Vec::new(),
            stderr: Vec::new(),
            truncated: false,
            end: None,
            error: None,
        }
    }

    fn ran(&mut self, exit: Exit, duration: Duration) -> Ran {
        Ran {
            exit,
            stdout: std::mem::take(&mut self.stdout),
            stderr: std::mem::take(&mut self.stderr),
            truncated: self.truncated,
            duration,
        }
    }

    fn finish(&self) -> Result<Finish> {
        if !self.frames.ended {
            return Err(refused("envd's process stream ended without its end message"));
        }
        if let Some((code, message)) = &self.error {
            if code == "deadline_exceeded" {
                return Ok(Finish::DeadlineExceeded);
            }
            return Err(Error::Command {
                command: "e2b: run a command".into(),
                message: format!("{code}: {message}"),
            });
        }
        self.end
            .map(Finish::Exited)
            .ok_or_else(|| refused("envd's process stream ended without the process's exit"))
    }

    fn event(&mut self, message: &[u8]) -> Result<()> {
        let value = json(message)?;
        let event = value
            .get("event")
            .ok_or_else(|| refused("envd sent a message without an event"))?;
        if event.get("start").is_some() {
            self.started = true;
        } else if let Some(data) = event.get("data") {
            if !self.started || self.end.is_some() {
                return Err(refused("envd sent output outside a running process"));
            }
            for (name, sink) in [("stdout", &mut self.stdout), ("stderr", &mut self.stderr)] {
                if let Some(text) = data.get(name) {
                    let bytes = unbase64(
                        text.as_str()
                            .ok_or_else(|| refused("envd sent output that isn't text"))?,
                    )?;
                    let room = self.limit.saturating_sub(sink.len());
                    if bytes.len() > room {
                        self.truncated = true;
                    }
                    sink.extend_from_slice(&bytes[..bytes.len().min(room)]);
                }
            }
        } else if let Some(end) = event.get("end") {
            if !self.started || self.end.is_some() {
                return Err(refused("envd ended a process that wasn't running"));
            }
            let exited = end.get("exited").and_then(Value::as_bool).unwrap_or(false);
            let code = match end.get("exitCode") {
                None => 0,
                Some(Value::Number(text)) => text
                    .parse()
                    .map_err(|_| refused("envd sent an exit code that isn't one"))?,
                Some(_) => return Err(refused("envd sent an exit code that isn't one")),
            };
            self.end = Some(if exited { Exit::Code(code) } else { Exit::Signal });
        }
        Ok(())
    }

    fn end_of_stream(&mut self, message: &[u8]) -> Result<()> {
        let value = json(message)?;
        if let Some(error) = value.get("error") {
            let text = |name: &str| error.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
            self.error = Some((text("code"), text("message")));
        }
        Ok(())
    }
}

impl Reply for ProcessStream {
    fn status(&mut self, status: u16) -> Result<()> {
        self.status = Some(status);
        Ok(())
    }

    fn chunk(&mut self, bytes: &[u8]) -> Result<()> {
        if self.status != Some(200) {
            let room = SETUP_OUTPUT.saturating_sub(self.refusal.len());
            self.refusal.extend_from_slice(&bytes[..bytes.len().min(room)]);
            return Ok(());
        }
        for frame in self.frames.push(bytes)? {
            match frame {
                Frame::Message(message) => self.event(&message)?,
                Frame::End(message) => self.end_of_stream(&message)?,
            }
        }
        if self.end.is_none() {
            self.stop.check()?;
        }
        if self.end.is_none() && Instant::now() >= self.deadline {
            self.timed_out = true;
            return Err(refused("the command ran past its timeout"));
        }
        Ok(())
    }
}

/// A Connect envelope: a flags byte, the length as four big-endian bytes, the message.
fn envelope(flags: u8, message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(5 + message.len());
    out.push(flags);
    out.extend_from_slice(&(message.len() as u32).to_be_bytes());
    out.extend_from_slice(message);
    out
}

enum Frame {
    Message(Vec<u8>),
    End(Vec<u8>),
}

/// Splits a Connect stream into its envelopes, wherever the pieces it arrives in break.
#[derive(Default)]
struct Frames {
    buffer: Vec<u8>,
    ended: bool,
}

impl Frames {
    fn push(&mut self, bytes: &[u8]) -> Result<Vec<Frame>> {
        if self.ended && !bytes.is_empty() {
            return Err(refused("envd sent more after its end message"));
        }
        self.buffer.extend_from_slice(bytes);
        let mut frames = Vec::new();
        loop {
            if self.buffer.len() < 5 {
                return Ok(frames);
            }
            let flags = self.buffer[0];
            let length = u32::from_be_bytes([self.buffer[1], self.buffer[2], self.buffer[3], self.buffer[4]]) as usize;
            if length > MESSAGE_LIMIT {
                return Err(refused("envd sent a message larger than Tollgate takes"));
            }
            if flags & 0x01 != 0 || flags & !0x03 != 0 {
                return Err(refused("envd sent a compressed or unknown kind of message"));
            }
            if self.buffer.len() < 5 + length {
                return Ok(frames);
            }
            let message = self.buffer[5..5 + length].to_vec();
            self.buffer.drain(..5 + length);
            if flags & 0x02 != 0 {
                self.ended = true;
                frames.push(Frame::End(message));
                if !self.buffer.is_empty() {
                    return Err(refused("envd sent more after its end message"));
                }
                return Ok(frames);
            }
            frames.push(Frame::Message(message));
        }
    }
}

/// Replaces the tree at `work_tree` with `bundle`'s, building it beside the old one so
/// a refused tree leaves nothing half written.
fn replace(work_tree: &Path, bundle: &Bundle) -> Result<()> {
    let mut beside = work_tree.as_os_str().to_owned();
    beside.push(".returned");
    let beside = PathBuf::from(beside);
    let _ = tree::remove_tree(&beside);
    bundle.unpack(&beside)?;
    tree::remove_tree(work_tree).map_err(|e| Error::io(work_tree.display().to_string(), e))?;
    fs::rename(&beside, work_tree).map_err(|e| Error::io(work_tree.display().to_string(), e))
}

fn json(bytes: &[u8]) -> Result<Value> {
    std::str::from_utf8(bytes)
        .ok()
        .and_then(|text| json::parse(text).ok())
        .ok_or_else(|| refused("E2B sent JSON Tollgate can't read"))
}

fn strings<T: Into<String>>(items: impl IntoIterator<Item = T>) -> Value {
    Value::Array(items.into_iter().map(|item| Value::String(item.into())).collect())
}

fn refused(reason: &'static str) -> Error {
    Error::Command {
        command: "e2b".into(),
        message: reason.into(),
    }
}

/// An error for an answer with the wrong status, with E2B's message if it gave one.
fn failed(what: &str, status: Option<u16>, body: &[u8]) -> Error {
    let message = json(body)
        .ok()
        .and_then(|value| value.get("message").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| String::from_utf8_lossy(&body[..body.len().min(500)]).trim().to_string());
    let status = status.map_or("no answer".to_string(), |status| format!("HTTP {status}"));
    Error::Command {
        command: format!("e2b: {what}"),
        message: format!("{status}: {message}"),
    }
}

/// Whether `name` is a host name: dot-separated labels of lowercase letters, digits and
/// inner hyphens.
pub(crate) fn is_domain(name: &str) -> bool {
    name.len() <= 253
        && name.split('.').count() >= 2
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Decodes base64 as protobuf's JSON mapping writes bytes: the standard or URL-safe
/// alphabet, padded or not.
fn unbase64(text: &str) -> Result<Vec<u8>> {
    let bad = || refused("envd sent output that isn't base64");
    let text = text.trim_end_matches('=');
    if text.len() % 4 == 1 {
        return Err(bad());
    }
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return Err(bad()),
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trips_in_both_alphabets() {
        for bytes in [&b""[..], b"f", b"fo", b"foo", b"foob", b"\xff\xfe\x00\x01hello"] {
            let encoded = base64(bytes);
            assert_eq!(unbase64(&encoded).unwrap(), bytes);
            let url_safe = encoded.replace('+', "-").replace('/', "_").replace('=', "");
            assert_eq!(unbase64(&url_safe).unwrap(), bytes);
        }
        assert_eq!(base64(b"user:"), "dXNlcjo=");
        assert!(unbase64("a").is_err());
        assert!(unbase64("ab$c").is_err());
    }

    #[test]
    fn frames_are_read_wherever_the_stream_breaks() {
        let mut stream = envelope(0, br#"{"event":{"start":{"pid":7}}}"#);
        stream.extend(envelope(0, br#"{"event":{"keepalive":{}}}"#));
        stream.extend(envelope(2, b"{}"));
        for size in 1..stream.len() {
            let mut frames = Frames::default();
            let mut seen = Vec::new();
            for piece in stream.chunks(size) {
                seen.extend(frames.push(piece).unwrap());
            }
            assert_eq!(seen.len(), 3);
            assert!(matches!(seen[2], Frame::End(_)));
            assert!(frames.ended);
        }
    }

    #[test]
    fn frames_refuse_compression_oversize_and_trailing_bytes() {
        assert!(Frames::default().push(&envelope(1, b"{}")).is_err());
        assert!(Frames::default().push(&envelope(8, b"{}")).is_err());
        let mut huge = vec![0u8];
        huge.extend_from_slice(&((MESSAGE_LIMIT + 1) as u32).to_be_bytes());
        assert!(Frames::default().push(&huge).is_err());
        let mut trailing = envelope(2, b"{}");
        trailing.push(0);
        assert!(Frames::default().push(&trailing).is_err());
    }

    #[test]
    fn domains_are_host_names_only() {
        assert!(is_domain("e2b.app"));
        assert!(is_domain("sandboxes.example-corp.com"));
        for bad in [
            "e2b",
            "E2B.app",
            "-e2b.app",
            "e2b..app",
            "e2b.app/",
            "e2b.app:443",
            "*.e2b.app",
            "",
        ] {
            assert!(!is_domain(bad), "{bad}");
        }
    }

    #[test]
    fn paths_are_percent_encoded() {
        assert_eq!(percent("/tmp/tollgate-tree.tar"), "/tmp/tollgate-tree.tar");
        assert_eq!(percent("/a b&c=d"), "/a%20b%26c%3Dd");
    }
}
