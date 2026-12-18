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
}

impl Tollgate {
    pub fn work_dir(&self) -> PathBuf {
        match self.work_dir.as_deref().map(str::trim) {
            Some(dir) if !dir.is_empty() => PathBuf::from(dir),
            _ => laravel::config().app.storage_path("tollgate"),
        }
    }
}
