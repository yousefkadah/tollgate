use std::path::PathBuf;

use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Tollgate {
    /// Where seals, agent work trees and delivered patches are kept.
    #[env("TOLLGATE_WORK_DIR")]
    pub work_dir: Option<String>,

    /// `docker`, or `local` for development only: local runs are never isolated, so
    /// their changes can never be approved.
    #[env("TOLLGATE_SANDBOX", default = "docker")]
    pub sandbox: String,

    #[env("TOLLGATE_AGENT_TIMEOUT_SECONDS", default = 1800)]
    pub agent_timeout_seconds: u64,

    #[env("TOLLGATE_CHECK_TIMEOUT_SECONDS", default = 1800)]
    pub check_timeout_seconds: u64,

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

    /// Where an agent's model traffic goes: this application's own address, as Docker
    /// containers reach it. The relay on each run's network forwards here and nowhere
    /// else.
    #[env("TOLLGATE_GATEWAY_HOST", default = "host.docker.internal")]
    pub gateway_host: String,
    #[env("TOLLGATE_GATEWAY_PORT", default = 8000)]
    pub gateway_port: u16,

    /// The image the relay runs: it needs BusyBox's `tcpsvd` and `nc`. Pinned by digest.
    #[env(
        "TOLLGATE_RELAY_IMAGE",
        default = "busybox@sha256:5b0da975d434fb4475a57a353c505122dffbe8b066b7414a3a4391e20bc41028"
    )]
    pub relay_image: String,
}

impl Tollgate {
    pub fn work_dir(&self) -> PathBuf {
        match self.work_dir.as_deref().map(str::trim) {
            Some(dir) if !dir.is_empty() => PathBuf::from(dir),
            _ => laravel::config().app.storage_path("tollgate"),
        }
    }
}
