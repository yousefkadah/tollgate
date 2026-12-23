//! The Docker driver: the default sandbox for real runs.
//!
//! Every run gets hardened defaults that a spec cannot turn off: no network unless an
//! egress network is named, every capability dropped, no privilege escalation, a
//! read-only root filesystem with a small `/tmp`, process, memory and CPU limits, an
//! init process that reaps children, no container logs on the daemon's disk, and a
//! non-root user: the owner of the work tree, so the agent can write where it is
//! allowed to and nowhere else. Standard input stays attached (`--interactive`) only for
//! runs that have input or a conversation.
//!
//! The container runs under Docker's default runtime, runc, unless a stronger
//! [`Runtime`] is chosen: gVisor or Kata Containers, which keep the agent away from the
//! host's kernel. Docker refuses a runtime it doesn't have, so a run never falls back to
//! a weaker one.
//!
//! Services a run needs ([`super::services`]) run under the same runtime, each in its own
//! container on an internal network made for the run, with every capability dropped but
//! the few an official database image needs to drop to its own user, no privilege
//! escalation, limits, no published ports and no container logs. Nothing on that network
//! reaches the internet, the host or the gateway.

use std::collections::BTreeMap;
use std::env;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::forward::Forward;
use super::services::{self, PASSWORD, RunningServices, Service, ServiceNetwork, Services};
use super::{
    Conversation, Exit, Image, Input, Network, Outcome, RunSpec, Sandbox, Secret, Stop, WORKDIR, check_conversation,
    supervise,
};
use crate::{Error, Result};

/// Runs agents in Docker containers.
#[derive(Clone, Debug)]
pub struct DockerSandbox {
    program: PathBuf,
    runtime: Runtime,
    /// The name Docker knows `runtime` by, for any runtime but runc.
    registered: Option<String>,
    /// The image that waits for services to accept connections. Without one, services
    /// are refused.
    helper: Option<Image>,
    stop: Stop,
}

/// The OCI runtime Docker starts the agent's container with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    /// Docker's default, runc: the agent shares the host's kernel, behind namespaces,
    /// cgroups and seccomp.
    Runc,
    /// gVisor: the agent's system calls go to a kernel written in user space, never
    /// straight to the host's.
    Gvisor,
    /// Kata Containers: the agent runs in a lightweight virtual machine with its own
    /// kernel.
    Kata,
}

impl Runtime {
    /// Every runtime, weakest isolation first.
    pub const ALL: [Runtime; 3] = [Runtime::Runc, Runtime::Gvisor, Runtime::Kata];

    /// The sandbox's name in reports and rules: `docker`, `gvisor` or `kata`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Runtime::Runc => "docker",
            Runtime::Gvisor => "gvisor",
            Runtime::Kata => "kata",
        }
    }

    /// The runtime named `name`, as [`Runtime::as_str`] gives it.
    pub fn parse(name: &str) -> Option<Runtime> {
        Runtime::ALL.into_iter().find(|runtime| runtime.as_str() == name)
    }

    /// The name Docker knows this runtime by when it is installed the usual way: `runsc`
    /// for gVisor, and containerd's shim name for Kata. Runc is Docker's default and is
    /// never named.
    pub fn default_registered_name(&self) -> Option<&'static str> {
        match self {
            Runtime::Runc => None,
            Runtime::Gvisor => Some("runsc"),
            Runtime::Kata => Some("io.containerd.kata.v2"),
        }
    }
}

impl Default for DockerSandbox {
    fn default() -> DockerSandbox {
        DockerSandbox::new()
    }
}

impl DockerSandbox {
    /// Uses the `docker` client found on `PATH`.
    pub fn new() -> DockerSandbox {
        DockerSandbox::with_program("docker")
    }

    /// Uses a specific Docker-compatible client binary.
    pub fn with_program(program: impl Into<PathBuf>) -> DockerSandbox {
        DockerSandbox {
            program: program.into(),
            runtime: Runtime::Runc,
            registered: None,
            helper: None,
            stop: Stop::new(),
        }
    }

    /// Ends what runs, and starts nothing more, once `stop` is asked for.
    pub fn with_stop(self, stop: &Stop) -> DockerSandbox {
        DockerSandbox {
            stop: stop.clone(),
            ..self
        }
    }

    /// Waits for services with `image`, which needs BusyBox's `nc`, as the gateway relay's
    /// does. Without a helper, [`Sandbox::start_services`] refuses.
    pub fn with_helper(self, image: Image) -> DockerSandbox {
        DockerSandbox {
            helper: Some(image),
            ..self
        }
    }

    /// Runs agents under `runtime`. `registered_as` is the name Docker knows it by, when
    /// that isn't [`Runtime::default_registered_name`]. Refuses a name that isn't a plain
    /// word, and any name for runc.
    pub fn with_runtime(self, runtime: Runtime, registered_as: Option<&str>) -> Result<DockerSandbox> {
        let registered = match (runtime.default_registered_name(), registered_as) {
            (None, None) => None,
            (None, Some(_)) => {
                return Err(Error::InvalidRunSpec {
                    reason: "runc is Docker's default runtime and takes no name".to_string(),
                });
            }
            (Some(default), None) => Some(default.to_string()),
            (Some(_), Some(name)) => {
                let plain = name.len() <= 128
                    && name.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
                if !plain {
                    return Err(Error::InvalidRunSpec {
                        reason: format!("{name:?} is not a runtime name"),
                    });
                }
                Some(name.to_string())
            }
        };
        Ok(DockerSandbox {
            runtime,
            registered,
            ..self
        })
    }

    /// The runtime agents run under.
    pub fn runtime(&self) -> Runtime {
        self.runtime
    }

    /// A client command that inherits only what it needs to reach the Docker daemon.
    fn client(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.env_clear();
        for (key, value) in env::vars_os() {
            let keep = key == "PATH" || key == "HOME" || key.to_str().is_some_and(|k| k.starts_with("DOCKER_"));
            if keep {
                command.env(key, value);
            }
        }
        command
    }

    fn launch(&self, spec: &RunSpec, input: Input<'_>) -> Result<Outcome> {
        spec.validate()?;
        if matches!(spec.network, Network::Gateway { .. }) {
            return Err(Error::SandboxRefused {
                reason: "a Docker run reaches the gateway through a relay on its egress network, not by name",
            });
        }
        let user = owner(&spec.work_tree)?;
        let name = container_name();

        let mut command = self.client();
        // Secret values go through the client's environment, named in `--env NAME`, so
        // they never appear on a command line.
        for (key, secret) in &spec.secrets {
            command.env(key, secret.expose());
        }
        command.args(args(spec, &name, user, input.interactive(), self.registered.as_deref()));

        let outcome = supervise(command, "docker run", spec.timeout, input, &self.stop, |_| {
            let _ = self
                .client()
                .args(["kill", &name])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        });
        // `--rm` already removes the container; this makes sure of it even after a kill
        // or a lost client, so no work tree stays mounted.
        self.remove(&name);
        let mut outcome = outcome?;
        if outcome.exit == Exit::Code(NEVER_STARTED)
            && let Some(problem) = client_problem(&outcome.stderr)
        {
            return Err(Error::Command {
                command: "docker run".to_string(),
                message: problem,
            });
        }
        outcome.id = name;
        Ok(outcome)
    }

    fn remove(&self, name: &str) {
        let _ = self
            .client()
            .args(["rm", "--force", "--volumes", name])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// What `docker run` exits with when Docker itself failed: it isn't running, or has no such
/// image or runtime.
const NEVER_STARTED: i32 = 125;

/// What the client says went wrong, from the last line of `stderr` it marks as its own. A
/// command inside may exit with the same status and print the same, but then the run fails
/// either way.
fn client_problem(stderr: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(stderr);
    let problem = text.lines().rev().find_map(|line| line.strip_prefix("docker: "))?;
    Some(problem.trim().trim_end_matches('.').to_string())
}

/// The name an agent on an [`EgressNetwork`] uses to reach the model gateway.
pub const GATEWAY_HOST: &str = "tollgate-gateway";
/// The port the gateway relay listens on.
pub const GATEWAY_PORT: u16 = 8080;
/// The name of the Docker host, for [`DockerSandbox::egress_network`].
pub const THIS_MACHINE: &str = "host.docker.internal";

/// A Docker network for one run whose only way out is a relay to Tollgate's model
/// gateway.
///
/// The network is internal: no route to the internet, the host or other networks, and
/// Docker's DNS on it answers only for its own containers. The relay is a separate,
/// locked-down container on this network and on Docker's bridge. It forwards every
/// connection to one fixed address, the gateway, where Tollgate checks the run's token,
/// forwards only to the routed model provider and meters spend. Nothing the agent sends
/// can change where the relay connects. The agent finds the relay as
/// [`GATEWAY_HOST`] through its hosts file, so this works under gVisor too, whose network
/// stack never reaches Docker's DNS. Dropping the value removes the relay and the
/// network.
///
/// Where Docker shares this machine's network, as Docker Engine on Linux does, a gateway on
/// this machine's loopback address is reached through a listener that takes connections
/// from the relay alone.
#[derive(Debug)]
pub struct EgressNetwork {
    sandbox: DockerSandbox,
    name: String,
    relay: String,
    gateway: Option<IpAddr>,
    _forward: Option<Forward>,
}

impl EgressNetwork {
    /// The network to give a run, as [`Network::Egress`].
    pub fn network(&self) -> Network {
        Network::Egress {
            name: self.name.clone(),
            gateway: self
                .gateway
                .expect("an egress network is returned only once its relay has an address"),
        }
    }

    /// The network's name.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for EgressNetwork {
    fn drop(&mut self) {
        self.sandbox.remove(&self.relay);
        let _ = self
            .sandbox
            .client()
            .args(["network", "rm", &self.name])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

impl DockerSandbox {
    /// Creates an [`EgressNetwork`] whose relay, running `relay_image` (which needs
    /// BusyBox's `tcpsvd` and `nc`), forwards to `gateway_host:gateway_port`. Use
    /// [`THIS_MACHINE`] to reach a gateway on the Docker host. Fails if the relay can't
    /// connect to the gateway.
    pub fn egress_network(
        &self,
        relay_image: &super::Image,
        gateway_host: &str,
        gateway_port: u16,
    ) -> Result<EgressNetwork> {
        let plain_host = gateway_host.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
            && gateway_host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b));
        if !plain_host || gateway_port == 0 {
            return Err(Error::InvalidRunSpec {
                reason: format!("{gateway_host:?}:{gateway_port} is not a gateway address"),
            });
        }
        let base = container_name();
        let mut network = EgressNetwork {
            sandbox: self.clone(),
            name: format!("{base}-net"),
            relay: format!("{base}-relay"),
            gateway: None,
            _forward: None,
        };
        let forward = if gateway_host == THIS_MACHINE {
            self.bridge_address()?
                .and_then(|bridge| Forward::open(bridge, gateway_port))
        } else {
            None
        };
        let (host, port) = match &forward {
            Some(forward) => (forward.address().ip().to_string(), forward.address().port()),
            None => (gateway_host.to_string(), gateway_port),
        };
        let port = port.to_string();
        let listen = GATEWAY_PORT.to_string();

        // From here on, dropping `network` on an early return removes whatever exists.
        self.docker(&[
            "network",
            "create",
            "--internal",
            "--label",
            "tollgate=egress",
            &network.name,
        ])?;
        self.docker(&[
            "run",
            "--detach",
            "--name",
            &network.relay,
            "--network",
            "bridge",
            "--add-host",
            &format!("{THIS_MACHINE}:host-gateway"),
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "--read-only",
            "--user",
            "65534:65534",
            "--memory",
            "64m",
            "--pids-limit",
            "128",
            "--cpus",
            "0.5",
            "--log-driver",
            "none",
            "--label",
            "tollgate=relay",
            relay_image.as_str(),
            "tcpsvd",
            "-c",
            "64",
            "0.0.0.0",
            &listen,
            "nc",
            &host,
            &port,
        ])?;
        if let Some(forward) = forward {
            forward.allow(self.address_on("bridge", &network.relay)?);
            network._forward = Some(forward);
        }
        let reached = network._forward.as_ref().is_none_or(Forward::server_answers)
            && self
                .docker(&["exec", &network.relay, "nc", "-z", "-w", "5", &host, &port])
                .is_ok();
        if !reached {
            return Err(Error::Command {
                command: "reaching the model gateway".to_string(),
                message: format!(
                    "nothing answers a container at {gateway_host}:{gateway_port}. Tollgate's server must run there, and a firewall must let Docker's containers reach it"
                ),
            });
        }
        self.docker(&[
            "network",
            "connect",
            "--alias",
            GATEWAY_HOST,
            &network.name,
            &network.relay,
        ])?;
        network.gateway = Some(self.address_on(&network.name, &network.relay)?);
        Ok(network)
    }

    /// `container`'s address on `network`.
    fn address_on(&self, network: &str, container: &str) -> Result<IpAddr> {
        let template = format!("{{{{(index .NetworkSettings.Networks \"{network}\").IPAddress}}}}");
        let address = self.docker(&["inspect", "--format", &template, container])?;
        address.trim().parse().map_err(|_| Error::Command {
            command: "docker inspect".to_string(),
            message: format!("{container} has no address on its network: {:?}", address.trim()),
        })
    }

    /// The host's own address on Docker's bridge, as Docker gives it.
    fn bridge_address(&self) -> Result<Option<IpAddr>> {
        let given = self.docker(&[
            "network",
            "inspect",
            "--format",
            "{{range .IPAM.Config}}{{println .Gateway}}{{end}}",
            "bridge",
        ])?;
        Ok(given
            .lines()
            .filter_map(|line| line.trim().parse().ok())
            .find(IpAddr::is_ipv4))
    }

    /// Runs a Docker client command and returns its standard output.
    fn docker(&self, args: &[&str]) -> Result<String> {
        let command = format!("docker {}", args.first().copied().unwrap_or_default());
        let output = self
            .client()
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| Error::Command {
                command: command.clone(),
                message: error.to_string(),
            })?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        Err(Error::Command {
            command,
            message: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        })
    }
}

impl Sandbox for DockerSandbox {
    fn name(&self) -> &'static str {
        self.runtime.as_str()
    }

    fn isolated(&self) -> bool {
        true
    }

    fn workdir(&self, _spec: &RunSpec) -> String {
        WORKDIR.to_string()
    }

    fn run(&self, spec: &RunSpec) -> Result<Outcome> {
        self.launch(spec, Input::Text(&spec.input))
    }

    fn converse(&self, spec: &RunSpec, conversation: &mut dyn Conversation) -> Result<Outcome> {
        check_conversation(spec)?;
        self.launch(spec, Input::Conversation(conversation))
    }

    fn start_services(&self, services: &Services) -> Result<RunningServices> {
        let helper = self.helper.as_ref().ok_or(Error::SandboxRefused {
            reason: "services need a helper image to wait for them, and none is set",
        })?;
        for service in services.iter() {
            self.stop.check()?;
            service.validate()?;
        }
        let base = container_name();
        // From here on, dropping `started` on an early return removes whatever exists.
        let mut started = Started {
            sandbox: self.clone(),
            network: None,
            containers: Vec::new(),
        };
        let network = format!("{base}-services");
        self.docker(&[
            "network",
            "create",
            "--internal",
            "--label",
            "tollgate=services",
            &network,
        ])?;
        started.network = Some(network.clone());

        let mut hosts = Vec::new();
        let mut env = BTreeMap::new();
        let mut secrets = BTreeMap::new();
        let mut passwords = Vec::new();
        for service in services.iter() {
            let password = services::password()?;
            passwords.push(Secret::new(password.clone()));
            let container = format!("{base}-{}", service.name);
            let (plain, hidden) = services::fill(&service.env, &password);
            let mut command = self.client();
            for (key, secret) in &hidden {
                command.env(key, secret.expose());
            }
            command.args(service_args(
                service,
                &container,
                &network,
                self.registered.as_deref(),
                &plain,
                hidden.keys(),
            ));
            started.containers.push(container.clone());
            self.output(command, "docker run")?;

            let address = self.address_on(&network, &container)?;
            hosts.push((service.name.clone(), address));

            let (plain, hidden) = services::fill(&service.connect, &password);
            env.extend(plain);
            secrets.extend(hidden);
        }

        for (service, (_, address)) in services.iter().zip(&hosts) {
            self.stop.check()?;
            self.wait_for(helper, &network, service, *address)?;
        }
        Ok(RunningServices::new(
            ServiceNetwork { name: network, hosts },
            env,
            secrets,
            passwords,
            services.used(),
            Box::new(started),
        ))
    }
}

/// How long a service has to accept connections on its port.
const SERVICE_START_SECONDS: u32 = 90;

/// Containers and a network started for a run's services, removed when dropped.
#[derive(Debug)]
struct Started {
    sandbox: DockerSandbox,
    network: Option<String>,
    containers: Vec<String>,
}

impl Drop for Started {
    fn drop(&mut self) {
        for container in &self.containers {
            self.sandbox.remove(container);
        }
        if let Some(network) = &self.network {
            let _ = self
                .sandbox
                .client()
                .args(["network", "rm", network])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
}

impl DockerSandbox {
    /// Runs a prepared client command and fails with its error output if it fails.
    fn output(&self, mut command: Command, name: &str) -> Result<String> {
        let output = command.stdin(Stdio::null()).output().map_err(|error| Error::Command {
            command: name.to_string(),
            message: error.to_string(),
        })?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
        }
        Err(Error::Command {
            command: name.to_string(),
            message: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        })
    }

    /// Waits until `service` accepts connections, from a locked-down helper on its network.
    fn wait_for(&self, helper: &Image, network: &str, service: &Service, address: IpAddr) -> Result<()> {
        let script = format!(
            "i=0; until nc -z -w 1 {address} {port}; do i=$((i+1)); [ $i -ge {SERVICE_START_SECONDS} ] && exit 1; sleep 1; done",
            port = service.port
        );
        let waited = self.docker(&[
            "run",
            "--rm",
            "--network",
            network,
            "--cap-drop",
            "ALL",
            "--security-opt",
            "no-new-privileges",
            "--read-only",
            "--user",
            "65534:65534",
            "--memory",
            "32m",
            "--pids-limit",
            "32",
            "--log-driver",
            "none",
            "--label",
            "tollgate=wait",
            helper.as_str(),
            "sh",
            "-c",
            &script,
        ]);
        waited.map(|_| ()).map_err(|_| Error::Command {
            command: "docker run".to_string(),
            message: format!(
                "service {} didn't accept connections on port {} within {SERVICE_START_SECONDS} seconds",
                service.name, service.port
            ),
        })
    }
}

/// The `docker run` arguments for one of a run's services. Values that hold a password
/// are named in `hidden` and go through the client's environment.
fn service_args<'a>(
    service: &Service,
    container: &str,
    network: &str,
    runtime: Option<&str>,
    plain: &BTreeMap<String, String>,
    hidden: impl Iterator<Item = &'a String>,
) -> Vec<String> {
    let mut args: Vec<String> = [
        "run",
        "--detach",
        "--name",
        container,
        "--network",
        network,
        "--network-alias",
        &service.name,
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
        "--memory",
        "1073741824",
        "--memory-swap",
        "1073741824",
        "--pids-limit",
        "512",
        "--cpus",
        "1.000",
        "--log-driver",
        "none",
        "--tmpfs",
        "/tmp:rw,nosuid,nodev,size=268435456",
        "--label",
        "tollgate=service",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    // An official database image starts as root, takes ownership of its data and drops to
    // its own user. Nothing more.
    for capability in ["CHOWN", "DAC_OVERRIDE", "FOWNER", "SETGID", "SETUID"] {
        args.push("--cap-add".to_string());
        args.push(capability.to_string());
    }
    if let Some(runtime) = runtime {
        args.push("--runtime".to_string());
        args.push(runtime.to_string());
    }
    for (key, value) in plain {
        args.push("--env".to_string());
        args.push(format!("{key}={value}"));
    }
    for key in hidden {
        args.push("--env".to_string());
        args.push(key.clone());
    }
    args.push(service.image.as_str().to_string());
    args.extend(service.command.iter().cloned());
    debug_assert!(
        !args.iter().any(|arg| arg.contains(PASSWORD)),
        "a password left unfilled"
    );
    args
}

/// The `docker run` arguments for `spec`. `interactive` keeps standard input attached;
/// `runtime` is the name of a runtime other than Docker's default.
pub(crate) fn args(
    spec: &RunSpec,
    name: &str,
    user: (u32, u32),
    interactive: bool,
    runtime: Option<&str>,
) -> Vec<String> {
    let limits = &spec.limits;
    let (mut network, gateway) = match &spec.network {
        Network::None => ("none".to_string(), None),
        Network::Egress { name, gateway } => (name.clone(), Some(gateway)),
        Network::Gateway { .. } => ("none".to_string(), None),
    };
    // A run with services joins their network too, or only theirs if it has no other.
    let mut also = None;
    if let Some(services) = &spec.services {
        if network == "none" {
            network = services.name.clone();
        } else {
            also = Some(services.name.clone());
        }
    }
    let work_tree = spec.work_tree.to_string_lossy();

    let mut args: Vec<String> = [
        "run",
        "--rm",
        "--init",
        "--name",
        name,
        "--network",
        &network,
        "--cap-drop",
        "ALL",
        "--security-opt",
        "no-new-privileges",
        "--read-only",
        "--log-driver",
        "none",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if interactive {
        args.push("--interactive".to_string());
    }
    if let Some(runtime) = runtime {
        args.push("--runtime".to_string());
        args.push(runtime.to_string());
    }
    if let Some(also) = also {
        args.push("--network".to_string());
        args.push(also);
    }
    if let Some(gateway) = gateway {
        args.push("--add-host".to_string());
        args.push(format!("{GATEWAY_HOST}:{gateway}"));
    }
    for (host, address) in spec.services.iter().flat_map(|services| &services.hosts) {
        args.push("--add-host".to_string());
        args.push(format!("{host}:{address}"));
    }

    args.extend([
        "--tmpfs".to_string(),
        format!("/tmp:rw,nosuid,nodev,noexec,size={}", limits.tmp_bytes),
        "--pids-limit".to_string(),
        limits.pids.to_string(),
        "--memory".to_string(),
        limits.memory_bytes.to_string(),
        "--memory-swap".to_string(),
        limits.memory_bytes.to_string(),
        "--cpus".to_string(),
        format!("{}.{:03}", limits.cpu_millis / 1000, limits.cpu_millis % 1000),
        "--user".to_string(),
        format!("{}:{}", user.0, user.1),
        "--workdir".to_string(),
        WORKDIR.to_string(),
        "--mount".to_string(),
        bind(&work_tree, WORKDIR, false),
    ]);
    for path in &spec.read_only {
        args.push("--mount".to_string());
        args.push(bind(&format!("{work_tree}/{path}"), &format!("{WORKDIR}/{path}"), true));
    }
    for (key, value) in &spec.env {
        args.push("--env".to_string());
        args.push(format!("{key}={value}"));
    }
    for key in spec.secrets.keys() {
        args.push("--env".to_string());
        args.push(key.clone());
    }
    args.push(spec.image.as_str().to_string());
    args.extend(spec.command.iter().cloned());
    args
}

/// A `--mount` value. Docker parses it as CSV, so each field is quoted: a path with a
/// comma can never smuggle in another mount option.
fn bind(source: &str, target: &str, read_only: bool) -> String {
    let field = |text: String| format!("\"{}\"", text.replace('"', "\"\""));
    let mut mount = format!(
        "type=bind,{},{}",
        field(format!("source={source}")),
        field(format!("target={target}"))
    );
    if read_only {
        mount.push_str(",readonly");
    }
    mount
}

fn container_name() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    format!(
        "tollgate-{}-{}-{nanos:09}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    )
}

#[cfg(unix)]
fn owner(work_tree: &Path) -> Result<(u32, u32)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(work_tree).map_err(|e| Error::io(work_tree.display().to_string(), e))?;
    if meta.uid() == 0 {
        return Err(Error::SandboxRefused {
            reason: "the work tree is owned by root, and agents never run as root",
        });
    }
    Ok((meta.uid(), meta.gid()))
}

#[cfg(not(unix))]
fn owner(_work_tree: &Path) -> Result<(u32, u32)> {
    Err(Error::SandboxRefused {
        reason: "the Docker driver needs a Unix host",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandbox::{Image, Secret};

    fn spec(work_tree: &str) -> RunSpec {
        let image = Image::pinned(&format!("busybox@sha256:{}", "a".repeat(64))).unwrap();
        let mut spec = RunSpec::new(image, work_tree, &["sh", "-c", "echo hi"]);
        spec.read_only = vec!["tests".into()];
        spec.env.insert("HOME".into(), "/tmp".into());
        spec.secrets.insert("MODEL_KEY".into(), Secret::new("sk-live-123"));
        spec
    }

    fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
        args.windows(2).any(|w| w[0] == flag && w[1] == value)
    }

    #[test]
    fn runs_are_hardened_and_secrets_stay_off_the_command_line() {
        let args = args(&spec("/runs/42/work"), "tollgate-test", (1000, 1001), false, None);
        for (flag, value) in [
            ("--network", "none"),
            ("--cap-drop", "ALL"),
            ("--security-opt", "no-new-privileges"),
            ("--log-driver", "none"),
            ("--tmpfs", "/tmp:rw,nosuid,nodev,noexec,size=1073741824"),
            ("--pids-limit", "512"),
            ("--memory", "4294967296"),
            ("--memory-swap", "4294967296"),
            ("--cpus", "2.000"),
            ("--user", "1000:1001"),
            ("--workdir", "/work"),
            ("--mount", "type=bind,\"source=/runs/42/work\",\"target=/work\""),
            (
                "--mount",
                "type=bind,\"source=/runs/42/work/tests\",\"target=/work/tests\",readonly",
            ),
            ("--env", "HOME=/tmp"),
            ("--env", "MODEL_KEY"),
        ] {
            assert!(has_pair(&args, flag, value), "missing {flag} {value} in {args:?}");
        }
        for flag in ["--rm", "--init", "--read-only"] {
            assert!(args.iter().any(|a| a == flag), "missing {flag}");
        }
        assert!(args.iter().all(|a| !a.contains("sk-live-123")));
        assert!(
            !args.iter().any(|a| a == "--interactive"),
            "no input, no attached stdin"
        );
        assert!(
            !args.iter().any(|a| a == "--runtime"),
            "runc is Docker's default and isn't named"
        );

        let image = args.iter().position(|a| a.starts_with("busybox@sha256:")).unwrap();
        assert_eq!(args[image + 1..], ["sh", "-c", "echo hi"]);
    }

    #[test]
    fn mount_paths_cannot_inject_options() {
        let args = args(
            &spec("/runs/a,readonly=false\"x"),
            "tollgate-test",
            (1000, 1000),
            false,
            None,
        );
        assert!(has_pair(
            &args,
            "--mount",
            "type=bind,\"source=/runs/a,readonly=false\"\"x\",\"target=/work\""
        ));
    }

    #[test]
    fn an_egress_network_is_used_by_name() {
        let mut spec = spec("/runs/42/work");
        spec.network = Network::Egress {
            name: "tollgate-egress".into(),
            gateway: [172, 18, 0, 2].into(),
        };
        let args = args(&spec, "n", (1, 1), false, Some("runsc"));
        assert!(has_pair(&args, "--network", "tollgate-egress"));
        // Docker's DNS lives in iptables rules that gVisor's network stack never sees.
        assert!(has_pair(&args, "--add-host", "tollgate-gateway:172.18.0.2"));
    }

    #[test]
    fn a_run_with_services_joins_their_network_beside_its_own() {
        let services = ServiceNetwork {
            name: "tollgate-1-services".into(),
            hosts: vec![("postgres".into(), [172, 30, 0, 2].into())],
        };
        let mut offline = spec("/runs/42/work");
        offline.services = Some(services.clone());
        let joined = args(&offline, "n", (1, 1), false, None);
        assert!(has_pair(&joined, "--network", "tollgate-1-services"));
        assert!(
            !has_pair(&joined, "--network", "none"),
            "none can't be joined with another"
        );
        assert!(has_pair(&joined, "--add-host", "postgres:172.30.0.2"));

        let mut online = spec("/runs/42/work");
        online.network = Network::Egress {
            name: "tollgate-egress".into(),
            gateway: [172, 18, 0, 2].into(),
        };
        online.services = Some(services);
        let args = args(&online, "n", (1, 1), false, None);
        assert!(has_pair(&args, "--network", "tollgate-egress"));
        assert!(has_pair(&args, "--network", "tollgate-1-services"));
        assert!(has_pair(&args, "--add-host", "tollgate-gateway:172.18.0.2"));
        assert!(has_pair(&args, "--add-host", "postgres:172.30.0.2"));
    }

    #[test]
    fn services_are_hardened_and_their_passwords_stay_off_the_command_line() {
        let service = Service {
            name: "postgres".into(),
            image: Image::pinned(&format!("postgres@sha256:{}", "b".repeat(64))).unwrap(),
            port: 5432,
            command: vec!["postgres".into(), "-c".into(), "fsync=off".into()],
            env: [
                ("POSTGRES_DB".to_string(), "app".to_string()),
                ("POSTGRES_PASSWORD".to_string(), PASSWORD.to_string()),
            ]
            .into(),
            connect: BTreeMap::new(),
        };
        let (plain, hidden) = services::fill(&service.env, "s3cret");
        let args = service_args(
            &service,
            "tollgate-1-postgres",
            "tollgate-1-services",
            Some("runsc"),
            &plain,
            hidden.keys(),
        );
        for (flag, value) in [
            ("--network", "tollgate-1-services"),
            ("--network-alias", "postgres"),
            ("--cap-drop", "ALL"),
            ("--security-opt", "no-new-privileges"),
            ("--log-driver", "none"),
            ("--runtime", "runsc"),
            ("--env", "POSTGRES_DB=app"),
            ("--env", "POSTGRES_PASSWORD"),
            ("--label", "tollgate=service"),
        ] {
            assert!(has_pair(&args, flag, value), "missing {flag} {value} in {args:?}");
        }
        let added: Vec<&str> = args
            .windows(2)
            .filter(|w| w[0] == "--cap-add")
            .map(|w| w[1].as_str())
            .collect();
        assert_eq!(added, ["CHOWN", "DAC_OVERRIDE", "FOWNER", "SETGID", "SETUID"]);
        assert!(args.iter().all(|a| !a.contains("s3cret")));
        assert!(
            !args
                .iter()
                .any(|a| a == "--publish" || a == "-p" || a == "--privileged")
        );
        let image = args.iter().position(|a| a.starts_with("postgres@sha256:")).unwrap();
        assert_eq!(args[image + 1..], ["postgres", "-c", "fsync=off"]);
    }

    #[test]
    fn without_a_helper_services_are_refused() {
        let services = Services::resolve(&[]).unwrap();
        assert!(matches!(
            DockerSandbox::new().start_services(&services),
            Err(Error::SandboxRefused { .. })
        ));
    }

    #[test]
    fn standard_input_is_attached_only_when_asked_for() {
        let spec = spec("/runs/42/work");
        let args = args(&spec, "n", (1, 1), true, None);
        let image = args.iter().position(|a| a.starts_with("busybox@sha256:")).unwrap();
        let interactive = args.iter().position(|a| a == "--interactive").unwrap();
        assert!(interactive < image, "a docker flag, not an argument to the agent");
        assert!(
            !args.iter().any(|a| a == "--tty" || a == "-t"),
            "no terminal: output stays byte for byte"
        );
    }

    #[test]
    fn a_stronger_runtime_is_named_on_every_run() {
        let plain = DockerSandbox::new();
        assert_eq!((plain.name(), plain.runtime()), ("docker", Runtime::Runc));

        for (runtime, name, registered) in [
            (Runtime::Gvisor, "gvisor", "runsc"),
            (Runtime::Kata, "kata", "io.containerd.kata.v2"),
        ] {
            let sandbox = DockerSandbox::new().with_runtime(runtime, None).unwrap();
            assert_eq!(sandbox.name(), name);
            assert_eq!(Runtime::parse(name), Some(runtime));
            let args = args(
                &spec("/runs/42/work"),
                "n",
                (1, 1),
                false,
                sandbox.registered.as_deref(),
            );
            let flag = args.iter().position(|a| a == "--runtime").expect("--runtime");
            let image = args.iter().position(|a| a.starts_with("busybox@sha256:")).unwrap();
            assert_eq!(args[flag + 1], registered);
            assert!(flag < image, "a docker flag, not an argument to the agent");
        }

        let custom = DockerSandbox::new()
            .with_runtime(Runtime::Kata, Some("kata-qemu"))
            .unwrap();
        assert_eq!(custom.name(), "kata");
        assert_eq!(custom.registered.as_deref(), Some("kata-qemu"));
        assert_eq!(Runtime::parse("runc"), None, "rules name the sandbox, not the binary");
    }

    #[test]
    fn a_runtime_name_cannot_smuggle_in_flags() {
        for name in [
            "",
            "--privileged",
            "runsc --privileged",
            "-x",
            "a/b",
            "runsc\n",
            &"r".repeat(129),
        ] {
            assert!(
                DockerSandbox::new().with_runtime(Runtime::Gvisor, Some(name)).is_err(),
                "{name:?}"
            );
        }
        assert!(
            DockerSandbox::new().with_runtime(Runtime::Runc, Some("runc")).is_err(),
            "runc is never named"
        );
        assert!(DockerSandbox::new().with_runtime(Runtime::Runc, None).is_ok());
    }
}
