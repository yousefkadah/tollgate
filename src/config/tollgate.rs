use std::path::PathBuf;

use laravel::config::Section;
use tollgate_core::model_key::KeyHosts;

#[derive(Debug, Clone, Section)]
pub struct Tollgate {
    /// Where seals, agent work trees and delivered patches are kept.
    #[env("TOLLGATE_WORK_DIR")]
    pub work_dir: Option<String>,

    /// Where a backup is made by itself every day. Not made by itself unless set.
    #[env("TOLLGATE_BACKUP_DIR")]
    pub backup_dir: Option<String>,

    /// How many days of backups stay in that folder, and at least as many backups.
    #[env("TOLLGATE_BACKUP_KEEP", default = 14)]
    pub backup_keep: usize,

    /// What someone types before a command of Tollgate, such as `docker compose run --rm
    /// server`, where the pages can't tell.
    #[env("TOLLGATE_COMMAND")]
    pub command: Option<String>,

    /// `docker`, `gvisor` or `kata`, which run agents in Docker under runc, gVisor or
    /// Kata Containers, or `e2b`, which runs them in E2B's cloud and so only where the
    /// rules name it. `local` is for development only: local runs are never isolated,
    /// so their changes can never be approved.
    #[env("TOLLGATE_SANDBOX", default = "docker")]
    pub sandbox: String,

    /// The name Docker knows the gVisor or Kata runtime by, when it isn't `runsc` or
    /// `io.containerd.kata.v2`.
    #[env("TOLLGATE_SANDBOX_RUNTIME")]
    pub sandbox_runtime: Option<String>,

    /// With `TOLLGATE_SANDBOX=e2b`: the E2B API key.
    #[env("TOLLGATE_E2B_API_KEY")]
    pub e2b_api_key: Option<Hidden>,

    /// E2B's domain: `e2b.app` for E2B's own cloud.
    #[env("TOLLGATE_E2B_DOMAIN", default = "e2b.app")]
    pub e2b_domain: String,

    /// The E2B template that runs each image, as `image=template` pairs separated by
    /// commas. Each template must be built from exactly that image.
    #[env("TOLLGATE_E2B_TEMPLATES")]
    pub e2b_templates: Option<String>,

    /// The user agents run as in E2B sandboxes, made if the template lacks it. Never
    /// root, nor a user that can become root, such as E2B's own `user`.
    #[env("TOLLGATE_E2B_USER", default = "tollgate")]
    pub e2b_user: String,

    /// The control plane's public `https://` address, where agents in E2B reach the
    /// model gateway.
    #[env("TOLLGATE_E2B_GATEWAY_URL")]
    pub e2b_gateway_url: Option<String>,

    /// The Claude Code that `tollgate:claude` starts on a person's own computer.
    #[env("TOLLGATE_CLAUDE", default = "claude")]
    pub claude: String,

    /// Where `tollgate:claude` puts a run's source while a person works on it. Defaults
    /// to `.tollgate/runs` in their home directory, away from any project whose own
    /// instructions Claude Code would read.
    #[env("TOLLGATE_OWN_COMPUTER_DIR")]
    pub own_computer_dir: Option<String>,

    /// Where Claude Code keeps what is the person's own, if not in `.claude` in their home
    /// directory. Claude Code reads the same variable.
    #[env("CLAUDE_CONFIG_DIR")]
    pub claude_config_dir: Option<String>,

    #[env("TOLLGATE_AGENT_TIMEOUT_SECONDS", default = 1800)]
    pub agent_timeout_seconds: u64,

    #[env("TOLLGATE_CHECK_TIMEOUT_SECONDS", default = 1800)]
    pub check_timeout_seconds: u64,

    /// Whether a Mac is kept from falling asleep by itself while an agent or checks are at work
    /// on it.
    #[env("TOLLGATE_STAY_AWAKE", default = true)]
    pub stay_awake: bool,

    /// The protocols Git may use to fetch from a code host, separated by colons.
    /// Only `https` in production: `file` is for tests, and `ssh` or `git` would bypass
    /// the token Tollgate holds for the organization.
    #[env("TOLLGATE_GIT_PROTOCOLS", default = "https")]
    pub git_protocols: String,

    /// What a run reserves from the monthly budget when no rule sets a per-run limit.
    #[env("TOLLGATE_RUN_RESERVATION_CENTS", default = 500)]
    pub run_reservation_cents: u64,

    /// The usage routes are priced by when choosing the cheapest.
    #[env("TOLLGATE_ROUTE_ESTIMATE_INPUT_TOKENS", default = 1000000)]
    pub route_estimate_input_tokens: u64,
    #[env("TOLLGATE_ROUTE_ESTIMATE_OUTPUT_TOKENS", default = 50000)]
    pub route_estimate_output_tokens: u64,

    /// The variables that hold a model key and the servers each may go to, as
    /// `NAME=server` pairs separated by commas, on top of the usual providers' own
    /// (`tollgate_core::model_key`). Hidden, since someone may paste a key here.
    #[env("TOLLGATE_MODEL_KEY_HOSTS")]
    pub model_key_hosts: Option<Hidden>,

    /// The IDs of the apps Tollgate signs in to these services with, in place of the ones
    /// it comes with. They are public, not secrets: each app has none.
    #[env("TOLLGATE_GITLAB_APP_ID")]
    pub gitlab_app_id: Option<String>,
    #[env("TOLLGATE_LINEAR_APP_ID")]
    pub linear_app_id: Option<String>,
    #[env("TOLLGATE_SENTRY_APP_ID")]
    pub sentry_app_id: Option<String>,
    #[env("TOLLGATE_AZURE_DEVOPS_APP_ID")]
    pub azure_devops_app_id: Option<String>,
    #[env("TOLLGATE_PAGERDUTY_APP_ID")]
    pub pagerduty_app_id: Option<String>,

    /// The app of whoever runs this server at a service that lets only apps with a secret
    /// sign people in. On their own computer people need none: Tollgate's sign-in server has
    /// one for them.
    #[env("TOLLGATE_BITBUCKET_APP_ID")]
    pub bitbucket_app_id: Option<String>,
    #[env("TOLLGATE_BITBUCKET_APP_SECRET")]
    pub bitbucket_app_secret: Option<Hidden>,
    #[env("TOLLGATE_SLACK_APP_ID")]
    pub slack_app_id: Option<String>,
    #[env("TOLLGATE_SLACK_APP_SECRET")]
    pub slack_app_secret: Option<Hidden>,

    /// A sign-in server in place of the one Tollgate comes with, as an `https://` address,
    /// or `off` for none at all.
    #[env("TOLLGATE_SIGN_IN_SERVER")]
    pub sign_in_server: Option<String>,

    /// The system the company built itself, whose tasks runs start from: what people call it,
    /// where it describes its API or has its server for AI tools, and a picture of its logo.
    /// With the first two it stands on the Integrations page like any service.
    #[env("TOLLGATE_SYSTEM_NAME")]
    pub system_name: Option<String>,
    #[env("TOLLGATE_SYSTEM_URL")]
    pub system_url: Option<String>,
    #[env("TOLLGATE_SYSTEM_LOGO")]
    pub system_logo: Option<String>,

    /// The proxies in front of Tollgate, as IP addresses or networks separated by commas, or
    /// `*` for whichever calls it. Only they are believed about who is asking and whether
    /// it came over HTTPS. Empty where nothing stands in front.
    #[env("TOLLGATE_TRUSTED_PROXIES")]
    pub trusted_proxies: Option<String>,

    /// Other names Tollgate is reached by, separated by commas, such as a private one its
    /// workers use. In production no host is answered but these, the one in `APP_URL` and
    /// its subdomains.
    #[env("TOLLGATE_HOSTS")]
    pub hosts: Option<String>,

    /// Where an agent's model traffic goes: this application's own address, as Docker
    /// containers reach it. The relay on each run's network forwards here and nowhere
    /// else.
    #[env("TOLLGATE_GATEWAY_HOST", default = "host.docker.internal")]
    pub gateway_host: String,
    #[env("TOLLGATE_GATEWAY_PORT", default = 8000)]
    pub gateway_port: u16,

    /// The Ed25519 key that signs evidence for delivered changes, as base64 PKCS#8.
    /// `laravel tollgate:evidence-key` makes one. Without it, evidence is unsigned.
    #[env("TOLLGATE_EVIDENCE_KEY")]
    pub evidence_key: Option<Hidden>,

    /// `local` runs agents and checks on this machine. `workers` hands them to
    /// registered workers (`tollgate:add-worker`) and runs neither here.
    #[env("TOLLGATE_EXECUTION", default = "local")]
    pub execution: String,

    /// How long a worker job may wait to be taken, on top of the time it may run.
    #[env("TOLLGATE_WORKER_WAIT_SECONDS", default = 3600)]
    pub worker_wait_seconds: u64,

    /// On a worker: the control plane's address, such as `https://tollgate.example.com`.
    #[env("TOLLGATE_COORDINATOR_URL")]
    pub coordinator_url: Option<String>,

    /// On a worker: the token `tollgate:add-worker` printed.
    #[env("TOLLGATE_WORKER_TOKEN")]
    pub worker_token: Option<Hidden>,

    /// On a worker: how long to wait before asking again when there is no job.
    #[env("TOLLGATE_WORKER_POLL_SECONDS", default = 5)]
    pub worker_poll_seconds: u64,

    /// The image the relay runs: it needs BusyBox's `tcpsvd` and `nc`. Pinned by digest.
    #[env(
        "TOLLGATE_RELAY_IMAGE",
        default = "busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028"
    )]
    pub relay_image: String,
}

impl Tollgate {
    /// Whether agents and checks run on registered workers rather than here. A value
    /// that is neither is refused, not read as either.
    pub fn uses_workers(&self) -> laravel::Result<bool> {
        match self.execution.trim() {
            "local" => Ok(false),
            "workers" => Ok(true),
            other => Err(laravel::Error::msg(format!(
                "TOLLGATE_EXECUTION={other:?} is neither local nor workers"
            ))),
        }
    }

    /// The hosts Tollgate answers beside the one in `APP_URL`: the names it was given, and the
    /// one agents in E2B reach it by.
    pub fn other_hosts(&self) -> Vec<String> {
        let named = self.hosts.as_deref().unwrap_or_default().split(',');
        let reached = self.e2b_gateway_url.as_deref().unwrap_or_default();
        named
            .chain([reached])
            .map(|address| host_of(address.trim()))
            .filter(|host| !host.is_empty())
            .collect()
    }

    /// The proxies believed about who is asking. One that is no address or network stops
    /// Tollgate from starting, rather than being skipped.
    pub fn trusted_proxies(&self) -> Vec<String> {
        let listed = self.trusted_proxies.as_deref().unwrap_or_default();
        listed
            .split(',')
            .map(str::trim)
            .filter(|proxy| !proxy.is_empty())
            .map(String::from)
            .collect()
    }

    /// Which keys model routes may use, and where each may go.
    pub fn model_keys(&self) -> KeyHosts {
        KeyHosts::read(self.model_key_hosts.as_ref().map_or("", Hidden::expose))
    }

    /// Always absolute: sandboxes mount paths beneath it, and a release binary's storage
    /// path is relative to where it runs.
    pub fn work_dir(&self) -> PathBuf {
        let dir = match self.work_dir.as_deref().map(str::trim) {
            Some(dir) if !dir.is_empty() => PathBuf::from(dir),
            _ => laravel::config().app.storage_path("tollgate"),
        };
        std::path::absolute(&dir).unwrap_or(dir)
    }
}

/// A setting that must never be printed, even by `Debug`. Reading it never fails, because
/// the configuration's error for an invalid value would quote it; check it where it's used.
#[derive(Clone)]
pub struct Hidden(String);

impl Hidden {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Hidden {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hidden(..)")
    }
}

impl std::str::FromStr for Hidden {
    type Err = std::convert::Infallible;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Ok(Hidden(value.to_string()))
    }
}

/// The host in `url`, without its scheme, port or path.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    match authority.rsplit_once(':') {
        // The colons of an IPv6 address stand inside its brackets.
        Some((host, port)) if !port.contains(']') => host.to_string(),
        _ => authority.to_string(),
    }
}
