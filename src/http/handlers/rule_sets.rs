use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::project_choice::Choice;
use crate::actions::{rule_packs, rules};
use crate::http::handlers::projects::of_code_hosts;
use crate::integrations::accounts;
use crate::models::{
    Membership, Organization, PolicyRepository, Project, RuleDraft, RuleDraftStatus, RuleSet, RuleSetPolicy,
    RuleStatus, RuleVersion, User,
};

pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let memberships = Membership::of(&user).await?;
    let organizations: Vec<u64> = memberships.iter().map(|m| m.organization_id).collect();
    let removed = Project::query()
        .filter(Project::removed_at.is_not_null())
        .select_column(Project::id);
    let mut every = RuleSet::query()
        .filter(
            RuleSet::organization_id.is_in(organizations.clone())
                & (RuleSet::project_id.is_null() | RuleSet::project_id.is_not_in(removed)),
        )
        .order_by(RuleSet::level.asc())
        .order_by(RuleSet::name.asc())
        .get()
        .await?;
    let seen: Vec<u64> = Project::kept_of(&user)
        .await?
        .iter()
        .map(|project| project.id)
        .collect();
    every.retain(|set| set.project_id.is_none_or(|id| seen.contains(&id)));
    // Each level that holds for the chosen project, the organization's too.
    let all = every.len();
    let rule_sets: Vec<RuleSet> = match &choice.project {
        Some(project) => every
            .into_iter()
            .filter(|set| rules::applies_to(set, project))
            .collect(),
        None => every,
    };
    let versions = RuleVersion::query()
        .filter(
            RuleVersion::rule_set_id.is_in(rule_sets.iter().map(|set| set.id).collect::<Vec<_>>())
                & RuleVersion::status.is_in(vec![RuleStatus::Active, RuleStatus::Pending, RuleStatus::Shadow]),
        )
        .get()
        .await?;
    let drafts = RuleDraft::query()
        .filter(
            RuleDraft::rule_set_id.is_in(rule_sets.iter().map(|set| set.id).collect::<Vec<_>>())
                & RuleDraft::status.eq(RuleDraftStatus::Open),
        )
        .order_by(RuleDraft::id.desc())
        .get()
        .await?;
    // For each set: the version in force, how many wait for approval or run in
    // shadow, and how many drafts from the policy repository wait to be proposed.
    let standing: BTreeMap<u64, _> = rule_sets
        .iter()
        .map(|set| {
            let of = |status| {
                versions
                    .iter()
                    .filter(move |v| v.rule_set_id == set.id && v.status == status)
            };
            let active = of(RuleStatus::Active).map(|v| v.number).max();
            let standing = json!({
                "active": active,
                "pending": of(RuleStatus::Pending).count(),
                "shadow": of(RuleStatus::Shadow).count(),
                "drafts": drafts.iter().filter(|d| d.rule_set_id == set.id).count(),
            });
            (set.id, standing)
        })
        .collect();
    // Where this person may propose rules, and so add a pack.
    let proposing: Vec<u64> = memberships
        .iter()
        .filter(|m| m.role.proposes_rules())
        .map(|m| m.organization_id)
        .collect();
    let member_of = Organization::query()
        .filter(Organization::id.is_in(organizations))
        .order_by(Organization::name.asc())
        .get()
        .await?;
    let mut policy_repositories = Vec::new();
    for organization in &member_of {
        let can_manage = proposing.contains(&organization.id);
        policy_repositories.push(policy_repository_of(organization, &rule_sets, &drafts, can_manage).await?);
    }
    let organizations: Vec<&Organization> = member_of
        .iter()
        .filter(|organization| proposing.contains(&organization.id))
        .collect();

    Ok(inertia::render(
        "RuleSets/Index",
        props! {
            ruleSets => &rule_sets,
            hiddenRuleSets => all - rule_sets.len(),
            standing,
            packs => packs_for(&organizations, &user).await?,
            organizations,
            policyRepositories => policy_repositories,
        },
    ))
}

/// Every pack, with the projects each one would stop where this person could add it.
async fn packs_for(organizations: &[&Organization], user: &User) -> laravel::Result<Vec<Value>> {
    let mut packs = Vec::new();
    for pack in rule_packs::all()? {
        let mut stops = Vec::new();
        for organization in organizations {
            let Some(limit) = rules::limit_of(&pack.rules) else {
                continue;
            };
            let seen = Project::kept_in(organization.id, user).await?;
            let stopped: Vec<Value> = rules::stopped_by(limit, organization.id, seen)
                .await?
                .iter()
                .filter(|project| project.stopped)
                .map(|project| json!({ "id": project.id, "name": project.name }))
                .collect();
            if !stopped.is_empty() {
                stops.push(json!({ "organization": organization.id, "projects": stopped }));
            }
        }
        let mut pack = serde_json::to_value(pack)?;
        pack["stops"] = json!(stops);
        packs.push(pack);
    }
    Ok(packs)
}

/// An organization's policy repository as the rules page shows it: where it is, what the
/// last check read and reported, the drafts waiting, and the code hosts it could be on.
async fn policy_repository_of(
    organization: &Organization,
    rule_sets: &[RuleSet],
    drafts: &[RuleDraft],
    can_manage: bool,
) -> laravel::Result<Value> {
    let repository = PolicyRepository::query()
        .filter(PolicyRepository::organization_id.eq(organization.id))
        .first()
        .await?;
    let waiting: Vec<Value> = drafts
        .iter()
        .filter_map(|draft| {
            let set = rule_sets
                .iter()
                .find(|set| set.id == draft.rule_set_id && set.organization_id == organization.id)?;
            Some(json!({
                "id": draft.id,
                "rule_set": set.name,
                "path": draft.path,
                "source_commit": draft.source_commit,
                "created_at": draft.created_at,
            }))
        })
        .collect();
    let accounts = if can_manage {
        of_code_hosts(&accounts::of_organization(organization.id).await?)
    } else {
        Vec::new()
    };
    // Which files it has and what is wrong with them name rule sets, also those of projects
    // that are only for some people.
    let repository = repository.map(|mut repository| {
        if !can_manage {
            repository.files.0.clear();
            repository.problems.0.clear();
        }
        repository
    });
    Ok(json!({
        "organization": { "id": organization.id, "name": organization.name },
        "repository": repository,
        "drafts": waiting,
        "canManage": can_manage,
        "alone": organization.people().await?.alone(),
        "accounts": accounts,
    }))
}

pub async fn show(user: Authenticated<User>, rule_set: RuleSet) -> laravel::Result<Page> {
    user.authorize(RuleSetPolicy::view, &rule_set).await?;

    let versions = RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(rule_set.id))
        .order_by(RuleVersion::number.desc())
        .get()
        .await?;
    let can_propose = user.can(RuleSetPolicy::propose, &rule_set).await?;
    let policy = policy_of(&rule_set, &versions).await?;
    let alone = Organization::people_of(rule_set.organization_id).await?.alone();

    Ok(inertia::render(
        "RuleSets/Show",
        props! { ruleSet => &rule_set, versions, canPropose => can_propose, policy, alone },
    ))
}

/// How the rule set stands against the policy repository, if its organization has one:
/// whether the version in force says what the repository's file said at the last commit
/// read (`matches` is null when the repository has no file for it), and the drafts
/// waiting to be proposed.
async fn policy_of(rule_set: &RuleSet, versions: &[RuleVersion]) -> laravel::Result<Option<Value>> {
    let Some(repository) = PolicyRepository::query()
        .filter(PolicyRepository::organization_id.eq(rule_set.organization_id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let in_force = versions.iter().find(|v| v.status == RuleStatus::Active);
    let matches = repository
        .files
        .get(&rule_set.id.to_string())
        .map(|fingerprint| in_force.is_some_and(|v| &v.fingerprint == fingerprint));
    let drafts = RuleDraft::query()
        .filter(RuleDraft::rule_set_id.eq(rule_set.id) & RuleDraft::status.eq(RuleDraftStatus::Open))
        .order_by(RuleDraft::id.desc())
        .get()
        .await?;
    Ok(Some(json!({
        "repo": repository.repo,
        "branch": repository.branch,
        "last_commit": repository.last_commit,
        "matches": matches,
        "drafts": drafts.iter().map(|d| json!({
            "id": d.id,
            "path": d.path,
            "source_commit": d.source_commit,
            "created_at": d.created_at,
        })).collect::<Vec<_>>(),
    })))
}
