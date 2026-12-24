use laravel::auth::{Access, policy};
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use tollgate_core::people::Say;
use tollgate_core::solo::{self, People, Source};

use crate::config::sso::Sso;
use crate::models::{Project, User};

#[model]
pub struct Organization {
    pub id: u64,
    pub name: String,
    pub slug: String,
    /// The most the organization's runs may spend on models in a month, in cents.
    pub monthly_budget_cents: Option<i64>,
    /// How long, in days, exported objects stay locked where the bucket supports it.
    pub retention_days: Option<i64>,
    /// Since when it isn't one person's own: someone else belonged to it then.
    pub shared_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Organization {
    pub async fn role_of(&self, user: &User) -> laravel::Result<Option<Role>> {
        Membership::role_of(self.id, user.id).await
    }

    /// Who belongs to the organization, as the trust core asks before it lets someone act
    /// alone.
    pub async fn people(&self) -> laravel::Result<People> {
        let members = Membership::query()
            .filter(Membership::organization_id.eq(self.id))
            .count()
            .await?;
        let sso = laravel::config().section::<Sso>().clone();
        Ok(People {
            members,
            single_sign_on: sso.speaks_for(&self.slug),
            shared: self.shared_at.is_some(),
        })
    }

    /// Whether someone may add a project from the console, as the trust core decides, or
    /// why not. Callers check their role.
    pub async fn may_add_project(&self, source: Source) -> laravel::Result<Result<(), solo::Refusal>> {
        let accounts = User::query().count().await?;
        Ok(solo::may_add_project(self.people().await?, source, accounts))
    }

    pub async fn people_of(organization_id: u64) -> laravel::Result<People> {
        Organization::find_or_fail(organization_id).await?.people().await
    }
}

/// What a person may do in an organization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Sets the rules and may do everything a human may do.
    ChiefEngineer,
    /// Approves rule versions, normally ones someone else proposed.
    RuleApprover,
    /// Starts runs and approves their changes.
    Engineer,
    /// Reads runs.
    Viewer,
    /// Reads runs, rules and journals.
    Auditor,
}

impl Role {
    pub fn approves_changes(self) -> bool {
        matches!(self, Role::ChiefEngineer | Role::Engineer)
    }

    /// The name rules use for the role, such as `chief_engineer`.
    pub fn label(self) -> &'static str {
        match self {
            Role::ChiefEngineer => "chief_engineer",
            Role::RuleApprover => "rule_approver",
            Role::Engineer => "engineer",
            Role::Viewer => "viewer",
            Role::Auditor => "auditor",
        }
    }

    /// The roles an approval from this role counts as. A chief engineer may do everything
    /// an engineer may, so counts toward a requirement for an engineer too; a role that
    /// can't approve changes counts toward nothing.
    pub fn counts_as(self) -> &'static [&'static str] {
        match self {
            Role::ChiefEngineer => &["chief_engineer", "engineer"],
            Role::Engineer => &["engineer"],
            _ => &[],
        }
    }

    pub fn starts_runs(self) -> bool {
        matches!(self, Role::ChiefEngineer | Role::Engineer)
    }

    pub fn proposes_rules(self) -> bool {
        matches!(self, Role::ChiefEngineer)
    }

    pub fn approves_rules(self) -> bool {
        matches!(self, Role::ChiefEngineer | Role::RuleApprover)
    }

    pub fn manages_integrations(self) -> bool {
        matches!(self, Role::ChiefEngineer)
    }

    /// Who lets people in, gives them their role and says who sees which project.
    pub fn manages_people(self) -> bool {
        matches!(self, Role::ChiefEngineer)
    }

    /// Who sees every project, also those limited to people they name: whoever sets the
    /// rules, and whoever checks them.
    pub fn sees_every_project(self) -> bool {
        matches!(self, Role::ChiefEngineer | Role::RuleApprover | Role::Auditor)
    }

    /// Who reads the organization's journal.
    pub fn reads_activity(self) -> bool {
        matches!(self, Role::ChiefEngineer | Role::RuleApprover | Role::Auditor)
    }

    /// What the role has a say in, as the trust core asks.
    pub fn say(self) -> Say {
        Say {
            changes: self.approves_changes(),
            rules: self.approves_rules(),
            charge: self.manages_people(),
        }
    }

    pub const ALL: [Role; 5] = [
        Role::ChiefEngineer,
        Role::RuleApprover,
        Role::Engineer,
        Role::Viewer,
        Role::Auditor,
    ];

    /// Metrics name reviewers and show spend.
    pub fn reads_metrics(self) -> bool {
        matches!(self, Role::ChiefEngineer | Role::RuleApprover | Role::Auditor)
    }

    /// Who sees where the organization's record goes and how far behind it is.
    pub fn reads_exports(self) -> bool {
        matches!(self, Role::ChiefEngineer | Role::RuleApprover | Role::Auditor)
    }
}

pub struct OrganizationPolicy;

#[policy]
impl OrganizationPolicy {
    pub async fn view_metrics(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::reads_metrics).await
    }

    pub async fn propose_rules(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::proposes_rules).await
    }

    /// Having one's own Claude Code read the projects is for people who start runs.
    pub async fn study(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::starts_runs).await
    }

    /// Adding a project from the console: for someone alone in the organization, since a
    /// project names the image its checks run in.
    pub async fn add_projects(user: &User, organization: &Organization) -> laravel::Result<Access> {
        let role = access(user, organization.id, Role::proposes_rules).await?;
        if !role.allowed() {
            return Ok(role);
        }
        Ok(match organization.may_add_project(Source::CodeHost).await? {
            Ok(()) => Access::allow(),
            Err(refusal) => Access::deny(refusal.to_string()),
        })
    }

    pub async fn manage_people(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::manages_people).await
    }

    pub async fn read_activity(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::reads_activity).await
    }

    /// The retention period decides how long exported objects stay locked.
    pub async fn set_retention(user: &User, organization: &Organization) -> laravel::Result<Access> {
        access(user, organization.id, Role::manages_integrations).await
    }
}

/// One event in an organization's own journal: a rule version proposed or put in force,
/// a policy repository linked, an export added or removed, the retention period changed.
/// Hash-chained by the trust core like a run's journal, and exported with it.
#[model]
pub struct OrganizationEvent {
    pub id: u64,
    pub organization_id: u64,
    pub seq: i64,
    pub kind: String,
    pub payload: String,
    pub prev_hash: String,
    pub hash: String,
    pub created_at: Option<Timestamp>,
}

#[model]
pub struct Membership {
    pub id: u64,
    pub organization_id: u64,
    pub user_id: u64,
    pub role: Role,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Membership {
    pub async fn role_of(organization_id: u64, user_id: u64) -> laravel::Result<Option<Role>> {
        Membership::query()
            .filter(Membership::organization_id.eq(organization_id) & Membership::user_id.eq(user_id))
            .value(Membership::role)
            .await
    }

    /// Organizations the user belongs to, with their role in each.
    pub async fn of(user: &User) -> laravel::Result<Vec<Membership>> {
        Membership::query().filter(Membership::user_id.eq(user.id)).get().await
    }
}

/// Allows `ability` when the user's role in the organization passes `allowed`, and
/// hides the record entirely from people outside the organization.
pub async fn access(user: &User, organization_id: u64, allowed: fn(Role) -> bool) -> laravel::Result<Access> {
    Ok(match Membership::role_of(organization_id, user.id).await? {
        None => Access::deny_as_not_found(),
        Some(role) if allowed(role) => Access::allow(),
        Some(_) => Access::deny("Your role does not allow this."),
    })
}

/// The same for something in `project`, which stays hidden from people it isn't for.
pub async fn access_in(user: &User, project: &Project, allowed: fn(Role) -> bool) -> laravel::Result<Access> {
    let Some(role) = Membership::role_of(project.organization_id, user.id).await? else {
        return Ok(Access::deny_as_not_found());
    };
    if !project.seen_by(user, role).await? {
        return Ok(Access::deny_as_not_found());
    }
    Ok(match allowed(role) {
        true => Access::allow(),
        false => Access::deny("Your role does not allow this."),
    })
}

#[factory(Organization)]
pub struct OrganizationFactory;

impl OrganizationFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Organization> {
        create!(Organization {
            name: fake.company(),
            slug: fake.unique().slug(),
        })
    }
}
