//! The Docker driver: the default sandbox for real runs.
//!
//! Every run gets hardened defaults that a spec cannot turn off: no network unless an
//! egress network is named, every capability dropped, no privilege escalation, a
//! read-only root filesystem with a small `/tmp`, process, memory and CPU limits, an
//! init process that reaps children, no container logs on the daemon's disk, and a
//! non-root user: the owner of the work tree, so the agent can write where it is
//! allowed to and nowhere else. Standard input stays attached (`--interactive`) only for
//! runs that have input or a conversation.

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::{Conversation, Input, Network, Outcome, RunSpec, Sandbox, WORKDIR, check_conversation, supervise};
use crate::{Error, Result};

/// Runs agents in Docker containers.
#[derive(Clone, Debug)]
pub struct DockerSandbox {
    program: PathBuf,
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
        }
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
        let user = owner(&spec.work_tree)?;
        let name = container_name();

        let mut command = self.client();
        // Secret values go through the client's environment, named in `--env NAME`, so
        // they never appear on a command line.
        for (key, secret) in &spec.secrets {
            command.env(key, secret.expose());
        }
        command.args(args(spec, &name, user, input.interactive()));

        let outcome = supervise(command, "docker run", spec.timeout, input, |_| {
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

/// The name an agent on an [`EgressNetwork`] uses to reach the model gateway.
pub const GATEWAY_HOST: &str = "tollgate-gateway";
/// The port the gateway relay listens on.
pub const GATEWAY_PORT: u16 = 8080;

/// A Docker network for one run whose only way out is a relay to Tollgate's model
/// gateway.
///
/// The network is internal: no route to the internet, the host or other networks, and
/// Docker's DNS on it answers only for its own containers. The relay is a separate,
/// locked-down container on this network and on Docker's bridge. It forwards every
/// connection to one fixed address, the gateway, where Tollgate checks the run's token,
/// forwards only to the routed model provider and meters spend. Nothing the agent sends
/// can change where the relay connects. Dropping the value removes the relay and the
/// network.
#[derive(Debug)]
pub struct EgressNetwork {
    sandbox: DockerSandbox,
    name: String,
    relay: String,
}

impl EgressNetwork {
    /// The network to name in [`Network::Egress`].
    pub fn network(&self) -> Network {
        Network::Egress(self.name.clone())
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
    /// `host.docker.internal` to reach a gateway on the Docker host.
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
        let network = EgressNetwork {
            sandbox: self.clone(),
            name: format!("{base}-net"),
            relay: format!("{base}-relay"),
        };
        let port = gateway_port.to_string();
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
            "host.docker.internal:host-gateway",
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
            gateway_host,
            &port,
        ])?;
        self.docker(&[
            "network",
            "connect",
            "--alias",
            GATEWAY_HOST,
            &network.name,
            &network.relay,
        ])?;
        Ok(network)
    }

    fn docker(&self, args: &[&str]) -> Result<()> {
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
            return Ok(());
        }
        Err(Error::Command {
            command,
            message: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        })
    }
}

impl Sandbox for DockerSandbox {
    fn name(&self) -> &'static str {
        "docker"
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
}

/// The `docker run` arguments for `spec`. `interactive` keeps standard input attached.
pub(crate) fn args(spec: &RunSpec, name: &str, user: (u32, u32), interactive: bool) -> Vec<String> {
    let limits = &spec.limits;
    let network = match &spec.network {
        Network::None => "none".to_string(),
        Network::Egress(network) => network.clone(),
    };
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
        let args = args(&spec("/runs/42/work"), "tollgate-test", (1000, 1001), false);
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

        let image = args.iter().position(|a| a.starts_with("busybox@sha256:")).unwrap();
        assert_eq!(args[image + 1..], ["sh", "-c", "echo hi"]);
    }

    #[test]
    fn mount_paths_cannot_inject_options() {
        let args = args(&spec("/runs/a,readonly=false\"x"), "tollgate-test", (1000, 1000), false);
        assert!(has_pair(
            &args,
            "--mount",
            "type=bind,\"source=/runs/a,readonly=false\"\"x\",\"target=/work\""
        ));
    }

    #[test]
    fn an_egress_network_is_used_by_name() {
        let mut spec = spec("/runs/42/work");
        spec.network = Network::Egress("tollgate-egress".into());
        assert!(has_pair(
            &args(&spec, "n", (1, 1), false),
            "--network",
            "tollgate-egress"
        ));
    }

    #[test]
    fn standard_input_is_attached_only_when_asked_for() {
        let spec = spec("/runs/42/work");
        let args = args(&spec, "n", (1, 1), true);
        let image = args.iter().position(|a| a.starts_with("busybox@sha256:")).unwrap();
        let interactive = args.iter().position(|a| a == "--interactive").unwrap();
        assert!(interactive < image, "a docker flag, not an argument to the agent");
        assert!(
            !args.iter().any(|a| a == "--tty" || a == "-t"),
            "no terminal: output stays byte for byte"
        );
    }
}
