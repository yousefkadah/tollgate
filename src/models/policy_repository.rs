use std::collections::BTreeMap;

use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{CodeHost, Organization};

/// The repository an organization keeps its rules in, read on one branch through one of
/// the organization's code host accounts. Tollgate drafts rule versions from what it
/// reads there, and drafts change nothing until two admins act on them in the console.
#[model]
pub struct PolicyRepository {
    pub id: u64,
    pub organization_id: u64,
    pub code_host: CodeHost,
    /// The account it is read with. None once that account is disconnected.
    pub integration_id: Option<u64>,
    /// The server that account was on, as for a project.
    pub waits_on: Option<String>,
    /// The repository as the code host names it, such as `acme/policy`.
    pub repo: String,
    pub branch: String,
    /// The directory holding one JSON file per rule set; empty for the root.
    pub directory: String,
    /// The last commit read, in full.
    pub last_commit: Option<String>,
    /// Each rule set's file at the last commit read: the document's fingerprint by rule
    /// set ID.
    pub files: Json<BTreeMap<String, String>>,
    /// The files at the last commit read that drafted nothing, and why.
    pub problems: Json<Vec<PolicyProblem>>,
    /// Why the last check couldn't read the repository, if it couldn't.
    pub error: Option<String>,
    pub checked_at: Option<Timestamp>,
    pub linked_by_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

/// A file that drafted nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyProblem {
    pub path: String,
    pub reason: String,
}
