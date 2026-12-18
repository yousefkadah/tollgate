//! The local driver: runs the command directly on the host. Development only.
//!
//! There is no isolation: read-only paths, network, limits and the image are not
//! enforced, so the scope check is the only guard. The driver refuses to start unless
//! it was chosen explicitly (`TOLLGATE_SANDBOX=local`) and warns on every run. The
//! host environment is still not passed through: the command gets `PATH` plus the
//! spec's variables and secrets.

use std::env;
use std::process::{Child, Command};

use super::{Outcome, RunSpec, Sandbox, supervise};
use crate::{Error, Result};

/// Runs agents on the host with no isolation. For development only.
#[derive(Clone, Debug)]
pub struct LocalSandbox {
    _chosen: (),
}

impl LocalSandbox {
    /// Refuses unless `setting` (the value of `TOLLGATE_SANDBOX`) is exactly `local`.
    pub fn new(setting: Option<&str>) -> Result<LocalSandbox> {
        if setting != Some("local") {
            return Err(Error::SandboxRefused {
                reason: "the local sandbox has no isolation; set TOLLGATE_SANDBOX=local to use it for development",
            });
        }
        Ok(LocalSandbox { _chosen: () })
    }

    /// Reads `TOLLGATE_SANDBOX` from the environment.
    pub fn from_env() -> Result<LocalSandbox> {
        LocalSandbox::new(env::var("TOLLGATE_SANDBOX").ok().as_deref())
    }
}

impl Sandbox for LocalSandbox {
    fn name(&self) -> &'static str {
        "local"
    }

    fn isolated(&self) -> bool {
        false
    }

    fn run(&self, spec: &RunSpec) -> Result<Outcome> {
        spec.validate()?;
        eprintln!(
            "tollgate: WARNING: the local sandbox runs the agent on this machine with no isolation. \
             Read-only paths, network, limits and the image are not enforced. Use it for development only."
        );

        let mut command = Command::new(&spec.command[0]);
        command
            .args(&spec.command[1..])
            .current_dir(&spec.work_tree)
            .env_clear();
        if let Some(path) = env::var_os("PATH") {
            command.env("PATH", path);
        }
        command.envs(&spec.env);
        for (key, secret) in &spec.secrets {
            command.env(key, secret.expose());
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }

        supervise(command, &spec.command[0], spec.timeout, kill_group)
    }
}

/// Kills the command and everything it started (its process group).
fn kill_group(child: &mut Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-s", "KILL", "--", &format!("-{}", child.id())])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    let _ = child.kill();
}
