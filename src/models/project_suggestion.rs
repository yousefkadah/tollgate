use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::hash::sha256;

use crate::models::{CodeHost, RuleDocument};

/// A project the owner's own Claude Code read and prepared. It decides nothing: a person
/// adds it, as it was when they read it.
#[model]
pub struct ProjectSuggestion {
    pub id: u64,
    pub organization_id: u64,
    /// Its place in the order Claude Code advises, from 1.
    pub position: i32,
    /// The repository's own folder on this computer, if it is in one.
    pub folder: Option<String>,
    pub name: String,
    /// What the project is, in a sentence.
    pub about: String,
    /// Why it comes at this place.
    pub why_here: Option<String>,
    pub branch: String,
    /// The code host its remote is on, and its path there.
    pub code_host: Option<CodeHost>,
    pub host_repo: Option<String>,
    /// The account it is read through there, if it is in no folder here.
    pub integration_id: Option<u64>,
    /// What Tollgate builds the image from, with the committed files beside it.
    pub dockerfile: Option<String>,
    /// Pinned by digest. `None` until Tollgate has built it.
    pub image: Option<String>,
    /// The rules it would come with.
    pub document: Json<RuleDocument>,
    /// What the owner should know before the first run.
    pub watch_out: Json<Vec<String>>,
    pub uses: Json<Vec<SuggestedUse>>,
    /// What came of trying its checks. `None` until Tollgate has.
    pub trial: Option<Json<Trial>>,
    /// What Tollgate is doing with it now, while it tries it.
    pub doing: Option<TrialStep>,
    /// The project it became.
    pub project_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Longer than a step of a trial takes. One that is said to go on for longer was cut off.
const LONGEST_STEP_MINUTES: i64 = 95;

impl ProjectSuggestion {
    /// Stands for everything a person reads before they add it, so that nothing else is added.
    pub fn fingerprint(&self) -> laravel::Result<String> {
        let shown = serde_json::json!([
            self.folder,
            self.name,
            self.branch,
            self.code_host,
            self.host_repo,
            self.dockerfile,
            self.image,
            self.document,
            self.watch_out,
            self.uses,
            self.trial,
        ]);
        Ok(sha256(&serde_json::to_vec(&shown)?).to_hex())
    }

    /// What Tollgate is doing with it now, unless whatever was doing it died.
    pub fn under_way(&self) -> Option<TrialStep> {
        let since = laravel::now().timestamp().duration_since(self.updated_at);
        self.doing.filter(|_| since.as_mins() < LONGEST_STEP_MINUTES)
    }

    /// Whether Tollgate tried its checks and every one did what it should.
    pub fn proven(&self) -> bool {
        self.image.is_some() && self.trial.as_ref().is_some_and(|trial| trial.passed())
    }
}

/// The steps of trying a suggested project, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TrialStep {
    /// Building the image from the committed files.
    Image,
    /// Running the checks on the branch as it is.
    Checks,
    /// Running them with every file an agent may change broken.
    BrokenCode,
}

/// Another project it uses, by name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SuggestedUse {
    pub project: String,
    #[serde(default)]
    pub how: Option<String>,
}

/// Tollgate's own try of a suggested project's checks, on its branch as it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trial {
    pub commit: Option<String>,
    /// Why the checks never ran, if they didn't, and what a program printed about it.
    pub problem: Option<String>,
    pub printed: Option<String>,
    pub checks: Vec<TriedCheck>,
    /// The paths on the branch that link to other repositories, which no copy holds.
    #[serde(default)]
    pub submodules: Vec<String>,
    /// Whether the branch has such links and no `.gitmodules` to say where they come from,
    /// as when someone committed a repository or a work tree by accident.
    #[serde(default)]
    pub stray_submodules: bool,
    pub at: Timestamp,
}

impl Trial {
    /// Whether every check passes on the branch as it is, and at least one notices when the
    /// code is broken. One that doesn't, such as a search for secrets, may stand beside it.
    pub fn passed(&self) -> bool {
        let good = |check: &TriedCheck| matches!(check.came_to, CameTo::Passed | CameTo::ProvesNothing);
        self.problem.is_none()
            && self.checks.iter().all(good)
            && self.checks.iter().any(|check| check.came_to == CameTo::Passed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TriedCheck {
    pub name: String,
    pub came_to: CameTo,
    pub seconds: u64,
    /// The end of what it printed, unless it passed.
    pub printed: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CameTo {
    Passed,
    Failed,
    TimedOut,
    /// It passes, and still does when every file an agent may change is broken.
    ProvesNothing,
}
