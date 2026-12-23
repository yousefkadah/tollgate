//! Rules from a policy repository.
//!
//! Tollgate reads the linked branch of an organization's policy repository: it fetches
//! the branch's tip itself, shallowly, into a throwaway repository, and the trust core
//! reads the rule files there. A file whose rules changed since the last commit read
//! becomes a draft. A draft changes nothing: someone who proposes rules proposes it, and
//! a second admin approves the version, as for any rule change. Only the branch is read,
//! never a pull request, and a file that can't be read is reported, never guessed at.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db::Json;
use laravel::model::{create, update};
use serde::{Deserialize, Serialize};
use tokio::task;
use tollgate_core::policy::{self, PolicyFiles};

use crate::actions::{journal, rules, runs};
use crate::integrations::repository::fetch_branch;
use crate::integrations::{Connection, code_host};
use crate::models::{
    Integration, PolicyProblem, PolicyRepository, RuleDocument, RuleDraft, RuleDraftStatus, RuleSet, RuleStatus,
    RuleVersion, User,
};

/// One rule set's rules as a file in a policy repository, and as the console downloads
/// a version.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleFile {
    /// The rule set's ID in Tollgate.
    pub rule_set: u64,
    /// The rule set's name. It must match too, so a file copied for the wrong rule set is
    /// caught rather than applied to it.
    pub name: String,
    pub rules: RuleDocument,
}

impl RuleFile {
    pub fn of(set: &RuleSet, version: &RuleVersion) -> RuleFile {
        RuleFile {
            rule_set: set.id,
            name: set.name.clone(),
            rules: version.document.clone(),
        }
    }
}

/// Checks every linked policy repository. One that can't be read doesn't stop the
/// others; each failure names its organization and is kept on the link for the console.
pub async fn check_all() -> laravel::Result<Vec<String>> {
    let links = PolicyRepository::query()
        .order_by(PolicyRepository::id.asc())
        .get()
        .await?;
    let mut failed = Vec::new();
    for link in links {
        let organization = link.organization_id;
        if let Err(error) = check(link).await {
            failed.push(format!("Organization {organization}: {error}"));
        }
    }
    Ok(failed)
}

/// Reads the branch's tip and drafts a version for each rule set whose file changed
/// since the last commit read. Returns how many drafts it made.
pub async fn check(mut link: PolicyRepository) -> laravel::Result<usize> {
    let (tip, files) = match read(&link).await {
        Ok(read) => read,
        Err(error) => {
            update!(link {
                error: Some(error.to_string()),
                checked_at: laravel::now(),
            })
            .await?;
            return Err(error);
        }
    };
    if link.last_commit.as_deref() == Some(tip.as_str()) {
        update!(link {
            error: None::<String>,
            checked_at: laravel::now(),
        })
        .await?;
        return Ok(0);
    }

    let sets: BTreeMap<u64, RuleSet> = RuleSet::query()
        .filter(RuleSet::organization_id.eq(link.organization_id))
        .get()
        .await?
        .into_iter()
        .map(|set| (set.id, set))
        .collect();
    let mut problems: Vec<PolicyProblem> = files
        .refused
        .into_iter()
        .map(|file| PolicyProblem {
            path: file.path,
            reason: file.reason,
        })
        .collect();
    let mut parsed = Vec::new();
    for file in files.files {
        match parse(&file.bytes, &sets) {
            Ok((set, document)) => parsed.push((file.path, set, document)),
            Err(reason) => problems.push(PolicyProblem {
                path: file.path,
                reason,
            }),
        }
    }
    // Two files for one rule set: neither says what its rules are.
    let mut named = BTreeMap::<u64, usize>::new();
    for (_, set, _) in &parsed {
        *named.entry(set.id).or_default() += 1;
    }

    let mut seen = BTreeMap::new();
    let mut drafted = 0;
    for (path, set, document) in parsed {
        if named[&set.id] > 1 {
            problems.push(PolicyProblem {
                path,
                reason: format!("Another file is for the same rule set, {}.", set.name),
            });
            continue;
        }
        let fingerprint = document.fingerprint();
        let key = set.id.to_string();
        seen.insert(key.clone(), fingerprint.clone());
        if link.files.get(&key) == Some(&fingerprint) {
            continue;
        }
        supersede(set.id).await?;
        if already_there(&set, &fingerprint).await? {
            continue;
        }
        create!(RuleDraft {
            rule_set_id: set.id,
            source_commit: tip.clone(),
            path,
            document,
            fingerprint,
            status: RuleDraftStatus::Open,
        })
        .await?;
        drafted += 1;
    }
    // A file gone from the repository no longer proposes what it said.
    let gone: BTreeSet<&String> = link.files.keys().filter(|key| !seen.contains_key(*key)).collect();
    for key in gone {
        if let Ok(id) = key.parse() {
            supersede(id).await?;
        }
    }

    problems.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));
    update!(link {
        last_commit: Some(tip),
        files: Json(seen),
        problems: Json(problems),
        error: None::<String>,
        checked_at: laravel::now(),
    })
    .await?;
    Ok(drafted)
}

/// Reads the rules with `account` from now on, or with none, and records it as `by`'s doing.
/// `before` is the account they were read with until now.
pub async fn go_through(
    link: &mut PolicyRepository,
    account: Option<&Integration>,
    before: Option<&Integration>,
    by: &User,
) -> laravel::Result<()> {
    update!(link {
        integration_id: account.map(|account| account.id),
        waits_on: before.filter(|_| account.is_none()).map(Integration::server),
    })
    .await?;
    let said = serde_json::json!({
        "repo": link.repo,
        "before": before.map(Integration::named),
        "after": account.map(Integration::named),
        "by": { "id": by.id, "name": by.name },
    });
    journal::record_organization(link.organization_id, "policy_repository.account", said).await?;
    Ok(())
}

/// Proposes an open draft as a rule version of its set, recording the commit it was
/// read at. Callers authorize first. The version waits for a second admin, as any does.
pub async fn propose(draft: RuleDraft, user: &User, shadow: bool) -> laravel::Result<RuleVersion> {
    if draft.document.fingerprint() != draft.fingerprint {
        return Err(laravel::abort_with(409, "This draft was changed after it was read."));
    }
    // One conditional update, so two people can't both propose the same draft.
    let taken = update!(RuleDraft::query().filter(
        RuleDraft::id.eq(draft.id) & RuleDraft::status.eq(RuleDraftStatus::Open)
    ) {
        status: RuleDraftStatus::Proposed,
    })
    .await?;
    if taken == 0 {
        return Err(laravel::abort_with(409, "Only an open draft can be proposed."));
    }

    let set = RuleSet::find_or_fail(draft.rule_set_id).await?;
    let proposed = rules::propose_from(
        &set,
        user,
        draft.document.clone(),
        shadow,
        Some(draft.source_commit.clone()),
    )
    .await;
    let mut draft = draft;
    match proposed {
        Ok(version) => {
            update!(draft {
                status: RuleDraftStatus::Proposed,
                rule_version_id: Some(version.id),
            })
            .await?;
            Ok(version)
        }
        Err(error) => {
            update!(draft {
                status: RuleDraftStatus::Open,
            })
            .await?;
            Err(error)
        }
    }
}

/// Fetches the branch's tip and reads its rule files.
async fn read(link: &PolicyRepository) -> laravel::Result<(String, PolicyFiles)> {
    let connection = Connection::for_rules(link).await?;
    let remote = code_host::repository_url(&connection, &link.repo);
    let authorization = connection.git_authorization();
    let settings = runs::settings();
    let protocols = settings.git_protocols.clone();
    let branch = link.branch.clone();
    let directory = link.directory.clone();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos());
    let dir = settings.work_dir().join("policy").join(format!("{}-{nanos}", link.id));

    task::spawn_blocking(move || -> laravel::Result<(String, PolicyFiles)> {
        runs::fresh(&dir)?;
        let origin = dir.join("origin.git");
        let read = fetch_branch(&origin, &remote, &branch, authorization.as_deref(), &protocols)
            .and_then(|tip| Ok((tip.clone(), policy::read(&origin, &tip, &directory)?)));
        runs::remove(&dir)?;
        read
    })
    .await?
}

/// A file's rule set and rules, or why it drafts nothing.
fn parse(bytes: &[u8], sets: &BTreeMap<u64, RuleSet>) -> Result<(RuleSet, RuleDocument), String> {
    let file: RuleFile =
        serde_json::from_slice(bytes).map_err(|error| format!("Tollgate can't read this file: {error}."))?;
    let set = sets
        .get(&file.rule_set)
        .ok_or_else(|| format!("This organization has no rule set {}.", file.rule_set))?;
    if set.name != file.name {
        return Err(format!(
            "Rule set {} is named \u{201c}{}\u{201d}, not \u{201c}{}\u{201d}.",
            set.id, set.name, file.name
        ));
    }
    rules::validate(set, &file.rules).map_err(|error| format!("These rules aren't valid: {error}"))?;
    Ok((set.clone(), file.rules))
}

/// Marks the set's open drafts superseded: the repository says something else now.
async fn supersede(rule_set_id: u64) -> laravel::Result<()> {
    update!(RuleDraft::query().filter(
        RuleDraft::rule_set_id.eq(rule_set_id) & RuleDraft::status.eq(RuleDraftStatus::Open)
    ) {
        status: RuleDraftStatus::Superseded,
    })
    .await?;
    Ok(())
}

/// Whether the set already has these rules in force, or proposed and waiting.
async fn already_there(set: &RuleSet, fingerprint: &str) -> laravel::Result<bool> {
    let versions = RuleVersion::query()
        .filter(
            RuleVersion::rule_set_id.eq(set.id)
                & RuleVersion::status.is_in(vec![RuleStatus::Active, RuleStatus::Pending])
                & RuleVersion::fingerprint.eq(fingerprint),
        )
        .count()
        .await?;
    Ok(versions > 0)
}
