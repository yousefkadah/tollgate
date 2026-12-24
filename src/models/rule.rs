use laravel::auth::{Access, policy};
use laravel::db;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::hash::FieldHasher;
use tollgate_core::solo::{self, ApprovedBy, Refusal};

use crate::models::organization::{access, access_in};
use crate::models::{ImprovementKind, Membership, Organization, Project, Role, User};

/// Rules declared at one level: the whole organization, a team, or one repository.
#[model]
pub struct RuleSet {
    pub id: u64,
    pub organization_id: u64,
    pub level: RuleLevel,
    pub team: Option<String>,
    pub project_id: Option<u64>,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

impl RuleSet {
    /// The label the core reports violations under, such as `org` or `repo:api`.
    pub fn label(&self) -> String {
        match self.level {
            RuleLevel::Org => "org".to_string(),
            RuleLevel::Team => format!("team:{}", self.team.as_deref().unwrap_or(&self.name)),
            RuleLevel::Repo => format!("repo:{}", self.name),
        }
    }
}

pub struct RuleSetPolicy;

#[policy]
impl RuleSetPolicy {
    /// The rules of a project only some people see are theirs alone too.
    pub async fn view(user: &User, set: &RuleSet) -> laravel::Result<Access> {
        match set.project_id {
            Some(id) => access_in(user, &Project::find_or_fail(id).await?, |_| true).await,
            None => access(user, set.organization_id, |_| true).await,
        }
    }

    pub async fn propose(user: &User, set: &RuleSet) -> laravel::Result<Access> {
        access(user, set.organization_id, Role::proposes_rules).await
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RuleLevel {
    Org,
    Team,
    Repo,
}

/// One immutable version of a rule set. Only its status changes after it is proposed.
#[model]
pub struct RuleVersion {
    pub id: u64,
    pub rule_set_id: u64,
    pub number: i32,
    pub document: RuleDocument,
    pub fingerprint: String,
    pub status: RuleStatus,
    #[default]
    pub shadow: bool,
    pub proposed_by_id: u64,
    pub approved_by_id: Option<u64>,
    /// Whether whoever proposed it approved it too, alone in the organization then.
    #[default]
    pub self_approved: bool,
    pub activated_at: Option<Timestamp>,
    /// The policy repository commit it was drafted at, when it came from one.
    pub policy_commit: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub rule_set: BelongsTo<RuleSet>,
    #[belongs_to]
    pub proposed_by: BelongsTo<User>,
    #[belongs_to]
    pub approved_by: BelongsTo<Option<User>>,
}

impl RuleVersion {
    /// Whether the stored document still matches the fingerprint taken when it was proposed.
    pub fn is_intact(&self) -> bool {
        self.document.fingerprint() == self.fingerprint
    }

    /// Whose approval `user`'s would be, as the trust core decides, or why they can't give it.
    pub async fn approval_by(&self, user: &User) -> laravel::Result<Result<ApprovedBy, Refusal>> {
        let set = RuleSet::find_or_fail(self.rule_set_id).await?;
        let people = Organization::people_of(set.organization_id).await?;
        let identity = |id: u64| format!("user:{id}");
        Ok(solo::approve_rules(
            &identity(self.proposed_by_id),
            &identity(user.id),
            people,
        ))
    }
}

pub struct RuleVersionPolicy;

#[policy]
impl RuleVersionPolicy {
    pub async fn view(user: &User, version: &RuleVersion) -> laravel::Result<Access> {
        RuleSetPolicy::view(user, &RuleSet::find_or_fail(version.rule_set_id).await?).await
    }

    /// Someone holding a rule-approving role: not the proposer, unless the trust core
    /// says they are alone in the organization.
    pub async fn approve(user: &User, version: &RuleVersion) -> laravel::Result<Access> {
        let set = RuleSet::find_or_fail(version.rule_set_id).await?;
        Ok(match Membership::role_of(set.organization_id, user.id).await? {
            None => Access::deny_as_not_found(),
            Some(role) if role.approves_rules() => match version.approval_by(user).await? {
                Ok(_) => Access::allow(),
                Err(refusal) => Access::deny(refusal.to_string()),
            },
            Some(_) => Access::deny("Your role does not allow this."),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RuleStatus {
    /// Proposed and waiting for approval.
    Pending,
    /// In force.
    Active,
    /// Evaluated on every run and reported, but not enforced.
    Shadow,
    /// Replaced by a later version.
    Retired,
}

/// A rule version read from the organization's policy repository. A draft changes
/// nothing: someone who proposes rules proposes it as a rule version, which a second
/// admin approves as always, so whoever can push to the repository can't put a rule in
/// force alone.
#[model]
pub struct RuleDraft {
    pub id: u64,
    pub rule_set_id: u64,
    /// The full commit it was read at.
    pub source_commit: String,
    /// The file it was read from, from the repository's root.
    pub path: String,
    pub document: RuleDocument,
    pub fingerprint: String,
    pub status: RuleDraftStatus,
    /// The version it was proposed as.
    pub rule_version_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub rule_set: BelongsTo<RuleSet>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RuleDraftStatus {
    /// Waiting for someone to propose it.
    Open,
    /// Proposed as a rule version.
    Proposed,
    /// The repository changed the file again before anyone proposed it.
    Superseded,
}

pub struct RuleDraftPolicy;

#[policy]
impl RuleDraftPolicy {
    pub async fn view(user: &User, draft: &RuleDraft) -> laravel::Result<Access> {
        RuleSetPolicy::view(user, &RuleSet::find_or_fail(draft.rule_set_id).await?).await
    }

    pub async fn propose(user: &User, draft: &RuleDraft) -> laravel::Result<Access> {
        let set = RuleSet::find_or_fail(draft.rule_set_id).await?;
        access(user, set.organization_id, Role::proposes_rules).await
    }
}

/// What a rule version says. Every level is combined by the trust core, where a lower
/// level can only add restrictions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, db::Json)]
#[serde(deny_unknown_fields)]
pub struct RuleDocument {
    /// Paths agents may change. Absent means this level adds no restriction.
    #[serde(default)]
    pub writable: Option<Vec<String>>,
    /// Paths agents may never change.
    #[serde(default)]
    pub protected: Vec<String>,
    #[serde(default)]
    pub max_changed_files: Option<u32>,
    /// Checks that must pass on the patched code.
    #[serde(default)]
    pub checks: Vec<CheckSpec>,
    /// Agents allowed to run. Empty means this level adds no restriction.
    #[serde(default)]
    pub agents: Vec<String>,
    /// Models allowed. Empty means this level adds no restriction.
    #[serde(default)]
    pub models: Vec<String>,
    /// The most sensitive data class runs may handle.
    #[serde(default)]
    pub data_class: Option<String>,
    /// Sandboxes runs may use: `docker`, `gvisor` or `kata`. Empty means this level adds
    /// no restriction. Left out of the fingerprint when empty, so rule versions written
    /// before this field existed keep theirs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sandboxes: Vec<String>,
    /// Spending limit per run, in cents.
    #[serde(default)]
    pub budget_cents: Option<u64>,
    /// Whether the person who started a run may approve its change. Any level saying
    /// no wins, and saying nothing anywhere means no.
    #[serde(default)]
    pub requester_may_approve: Option<bool>,
    /// Who must approve a change: more people, or a role, for some paths or for a risky
    /// change. Left out of the fingerprint when absent, like `sandboxes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<ReviewDocument>,
    /// Where improvements Tollgate proposes from production signals may write. Left out
    /// of the fingerprint when absent, like `sandboxes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub improvements: Option<ImprovementsDocument>,
    /// Services the checks run beside, such as a database. Levels add services as they
    /// add checks. Left out of the fingerprint when empty, like `sandboxes`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<ServiceSpec>,
    /// Whether the agent gets its own copies of the services. Any level saying no wins,
    /// and saying nothing anywhere means no. Left out of the fingerprint when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_services: Option<bool>,
    /// Whether people may run Claude Code on their own computer, signed in as themselves
    /// and outside Tollgate's sandbox and gateway. Any level saying no wins, and saying
    /// nothing anywhere means no. Left out of the fingerprint when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_computer: Option<bool>,
    /// How many agents may share one task, from 1, which turns teams off, to 8. The lowest
    /// any level names wins, and 4 when none does. Left out of the fingerprint when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team_size: Option<u32>,
    /// Where a project's tests are, and whether every change gets a test writer. Left out of
    /// the fingerprint when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tests: Option<TestsDocument>,
    /// Whether agents leave lessons for the runs after them and are told the ones that were
    /// kept. Any level saying no wins, and saying nothing anywhere means yes. Left out of the
    /// fingerprint when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lessons: Option<bool>,
    /// Another agent, model route or both that a share of build runs goes to, so the
    /// scorecards can set it beside the usual route. The most specific level that names
    /// one decides. Left out of the fingerprint when absent, like `sandboxes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub challenger: Option<ChallengerDocument>,
    /// What Tollgate may start by itself. Left out of the fingerprint when absent, like
    /// `sandboxes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic: Option<AutomaticDocument>,
    /// The pull request an approved change opens. Left out of the fingerprint when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<RequestDocument>,
    /// The agent that studies how projects are built, in the sandbox. It only reads and
    /// suggests, so the nearest level that names one decides. Left out of the fingerprint
    /// when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub study: Option<GuideSpec>,
}

/// What a level says about the pull or merge request an approved change opens.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestDocument {
    /// `ready` or `draft`. Any level's draft wins. When no level says, it opens ready for
    /// someone who works alone and as a draft in a team.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_as: Option<String>,
    /// Checks other services run on it that must pass, by the names the code host shows, or
    /// the start of one and `*`. Every level's must. Until they do, Tollgate's own status on
    /// the request doesn't pass either.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<String>,
}

/// What a level says about tests: an agent that writes nothing else writes them, and whoever
/// writes the code can't touch them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestsDocument {
    /// The places for tests, as patterns. Only a test writer may change what is there, which
    /// goes for paths this level doesn't name as writable too. Protected paths stay protected
    /// from it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// Whether every run that makes a change gets a test writer. Any level saying yes wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always: Option<bool>,
}

/// What a level says about work Tollgate starts by itself. Any level saying no wins, and
/// saying nothing anywhere means no. People approve the changes either way.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutomaticDocument {
    /// Whether a change whose required checks failed gets another attempt, told what
    /// failed, within the attempts a change gets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_checks: Option<bool>,
    /// Whether tickets someone marked start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_marked: Option<bool>,
    /// Whether a delivered change gets another attempt once a check failed on its pull
    /// request, or the team commented on its code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub follow_requests: Option<bool>,
    /// The label that marks a ticket: `tollgate` when no level says. A ticket must carry
    /// every level's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// How many changes started from marked tickets a project may have under way, the ones
    /// waiting for approval included. One when no level says; the fewest wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_once: Option<u32>,
}

/// A challenger as a level of the rules names it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengerDocument {
    /// The agent the challenger's runs use in place of the one asked for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The model route the challenger's runs use in place of the cheapest one allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// Percent of build runs, from 0 to 100. A share of 0 turns off a challenger a more
    /// general level names.
    #[serde(default)]
    pub share: u32,
}

/// A level's paths for each kind of proposal. A run proposed as one kind may change only
/// paths every level that names that kind gives it, on top of the level's own writable
/// paths. A kind no level names is never proposed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImprovementsDocument {
    /// Where a regression test proposed from a resolved error may be written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<String>,
    /// Where an alert proposed from an incident a person reported may be written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alerts: Vec<String>,
    /// Where a runbook proposed from an incident monitoring raised, or from a monitor
    /// that fired, may be written.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub docs: Vec<String>,
}

impl ImprovementsDocument {
    /// The paths this level gives proposals of `kind`.
    pub fn paths(&self, kind: ImprovementKind) -> &[String] {
        match kind {
            ImprovementKind::Test => &self.tests,
            ImprovementKind::Alert => &self.alerts,
            ImprovementKind::Doc => &self.docs,
        }
    }
}

/// A level's review rules. Every level's apply together, so a level can only add to
/// what a change needs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewDocument {
    /// How many people must approve every change. One when no level says.
    #[serde(default)]
    pub approvals: Option<u32>,
    /// Paths whose change adds to the risk score.
    #[serde(default)]
    pub sensitive: Vec<String>,
    /// More approvals, or one from a role, for changes to some paths.
    #[serde(default)]
    pub require: Vec<PathReview>,
    /// What a change needs once its risk score reaches a threshold.
    #[serde(default)]
    pub high_risk: Option<HighRiskReview>,
    /// AI reviewers that read every verified change. Their findings can only add to what
    /// it needs. Left out of the fingerprint when empty, so older versions keep theirs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reviewers: Vec<ReviewerSpec>,
    /// The agent that writes each verified change's review guide. It only explains, so the
    /// nearest level that names one decides. Left out of the fingerprint when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guide: Option<GuideSpec>,
    /// The agent that checks each change against the security lists it touches, and what a
    /// point it leaves open needs. The nearest level that names one decides which agent, and
    /// every level's approvals hold. Left out of the fingerprint when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security: Option<SecuritySpec>,
    /// How many attempts a change gets, the first included, before it must be approved
    /// or declined. Three when no level says; the fewest any level allows wins. Left out
    /// of the fingerprint when unset, so older versions keep theirs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempts: Option<u32>,
}

/// Who writes review guides, or who studies how projects are built.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuideSpec {
    /// The agent, by the name a run gives one, such as `claude-code`.
    pub agent: String,
    /// The image it runs in, pinned by digest. The project's image when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// What it runs: required for `command` and `acp` agents; for a CLI, what starts it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub command: Vec<String>,
}

/// Who checks changes against the security lists they touch, and what an open point needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SecuritySpec {
    /// The agent, by the name a run gives one, such as `claude-code`.
    pub agent: String,
    /// The image it runs in, pinned by digest. The project's image when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// What it runs: required for `command` and `acp` agents; for a CLI, what starts it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub command: Vec<String>,
    /// How many approvals a change needs while a point is open or the check gave no answer.
    #[serde(default = "one")]
    pub approvals: u32,
    /// The role they must come from, if not anyone who approves changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathReview {
    pub paths: Vec<String>,
    #[serde(default = "one")]
    pub approvals: u32,
    #[serde(default)]
    pub role: Option<Role>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HighRiskReview {
    /// The threshold: the high band (50) when absent.
    #[serde(default)]
    pub score: Option<u32>,
    pub approvals: u32,
    #[serde(default)]
    pub role: Option<Role>,
}

/// An AI reviewer: which agent reads the change, where, and what its findings need.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewerSpec {
    /// What its findings are known by, such as `security`.
    pub name: String,
    /// The agent that reviews, by the name a run gives one, such as `codex`.
    pub agent: String,
    /// The image it runs in, pinned by digest. The project's image when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    /// What it runs: required for `command` and `acp` agents; for a CLI, what starts it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub command: Vec<String>,
    /// The least serious finding that brings on its requirement: `high` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(default = "one")]
    pub approvals: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
}

fn one() -> u32 {
    1
}

impl RuleDocument {
    pub fn fingerprint(&self) -> String {
        let canonical = serde_json::to_string(self).expect("rule documents always serialize");
        let mut hasher = FieldHasher::new("tollgate.rule-version.v1");
        hasher.text(&canonical);
        hasher.finish().to_hex()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckSpec {
    pub name: String,
    pub command: Vec<String>,
}

/// A service the checks need, as the rules declare it. `{password}` in a value stands for
/// a password made for each run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServiceSpec {
    /// The name checks reach it by, such as `postgres`.
    pub name: String,
    /// The image, pinned by digest.
    pub image: String,
    /// The TCP port it listens on.
    pub port: u16,
    /// The image's command, if not its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub command: Vec<String>,
    /// The service's own environment.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub env: std::collections::BTreeMap<String, String>,
    /// What checks get to connect to it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub connect: std::collections::BTreeMap<String, String>,
}

impl ServiceSpec {
    /// The trust core's service, with its image checked.
    pub fn core(&self) -> tollgate_core::Result<tollgate_core::sandbox::Service> {
        let service = tollgate_core::sandbox::Service {
            name: self.name.clone(),
            image: tollgate_core::sandbox::Image::pinned(&self.image)?,
            port: self.port,
            command: self.command.clone(),
            env: self.env.clone(),
            connect: self.connect.clone(),
        };
        service.validate()?;
        Ok(service)
    }

    /// The services a worker runs, from the ones in force.
    pub fn of(services: &tollgate_core::sandbox::Services) -> Vec<ServiceSpec> {
        services
            .iter()
            .map(|service| ServiceSpec {
                name: service.name.clone(),
                image: service.image.as_str().to_string(),
                port: service.port,
                command: service.command.clone(),
                env: service.env.clone(),
                connect: service.connect.clone(),
            })
            .collect()
    }
}

#[factory(RuleSet)]
pub struct RuleSetFactory;

impl RuleSetFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<RuleSet> {
        create!(RuleSet {
            organization: Organization::factory(),
            level: RuleLevel::Org,
            name: "Organization rules",
        })
    }
}

#[factory(RuleVersion)]
pub struct RuleVersionFactory;

impl RuleVersionFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<RuleVersion> {
        let document = RuleDocument::default();
        let fingerprint = document.fingerprint();
        create!(RuleVersion {
            rule_set: RuleSet::factory(),
            number: 1,
            document,
            fingerprint,
            status: RuleStatus::Pending,
            proposed_by: User::factory(),
        })
    }
}
