use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::{Value, json};
use tollgate_core::review::Severity;
use tollgate_core::rules::DataClass;

use crate::actions::agents::Agent;
use crate::actions::{metrics, outside_checks, rules};
use crate::http::handlers::rule_versions;
use crate::models::{
    ModelRoute, Organization, Role, RuleDocument, RuleSet, RuleSetPolicy, RuleStatus, RuleVersion, RuleVersionPolicy,
    User,
};
use crate::support::diff;

const SANDBOXES: [&str; 4] = ["docker", "gvisor", "kata", "e2b"];

#[laravel::input]
#[validate(authorize(RuleSetPolicy::propose, route))]
pub struct ProposeRules {
    /// The rule document as JSON.
    #[validate(required, max_length(65536))]
    document: String,
    #[serde(default)]
    shadow: bool,
}

pub async fn create(user: Authenticated<User>, rule_set: RuleSet) -> laravel::Result<Page> {
    user.authorize(RuleSetPolicy::propose, &rule_set).await?;

    let current = current(&rule_set).await?;
    let based_on = current.as_ref().map(|version| version.number);
    let document = current.map(|version| version.document).unwrap_or_default();
    let options = options(&rule_set).await?;

    Ok(inertia::render(
        "RuleVersions/Create",
        props! { ruleSet => &rule_set, document, basedOn => based_on, options, alone => alone(&rule_set).await? },
    ))
}

/// The values the editor offers, each one the trust core accepts.
async fn options(rule_set: &RuleSet) -> laravel::Result<Value> {
    let routes = ModelRoute::query()
        .filter(ModelRoute::organization_id.eq(rule_set.organization_id))
        .order_by(ModelRoute::name.asc())
        .get()
        .await?;
    let route_names: Vec<String> = routes.iter().map(|route| route.name.clone()).collect();
    let mut models: Vec<String> = routes.into_iter().map(|route| route.model).collect();
    models.sort();
    models.dedup();
    let data_classes = [
        DataClass::Public,
        DataClass::Internal,
        DataClass::Confidential,
        DataClass::Restricted,
    ];
    let severities = [Severity::Low, Severity::Medium, Severity::High, Severity::Critical];
    let roles = [
        Role::ChiefEngineer,
        Role::RuleApprover,
        Role::Engineer,
        Role::Viewer,
        Role::Auditor,
    ];

    Ok(json!({
        "agents": Agent::NAMES,
        "sandboxes": SANDBOXES.into_iter().filter(|s| tollgate_core::sandbox::known(s)).collect::<Vec<_>>(),
        "data_classes": data_classes.map(|class| class.as_str()),
        "approving_roles": roles.into_iter().filter(|r| r.approves_changes()).map(Role::label).collect::<Vec<_>>(),
        "severities": severities.map(Severity::as_str),
        "models": models,
        "outside_checks": outside_checks::names_seen(rule_set.organization_id).await?,
        "routes": route_names,
    }))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    rule_set: RuleSet,
    Valid(form): Valid<ProposeRules>,
) -> laravel::Result<Redirect> {
    let document: RuleDocument = match serde_json::from_str(&form.document) {
        Ok(document) => document,
        Err(error) => invalid!(document => format!("This is not a valid rule document: {error}")),
    };
    let version = match rules::propose(&rule_set, &user, document, form.shadow).await {
        Err(error) if error.status().as_u16() == 422 => invalid!(document => error.to_string()),
        proposed => proposed?,
    };

    let next = rules::what_next(rule_set.organization_id).await?;
    Ok(redirect!(rule_versions::show, &version).with("status", next))
}

pub async fn show(user: Authenticated<User>, rule_version: RuleVersion) -> laravel::Result<Page> {
    user.authorize(RuleVersionPolicy::view, &rule_version).await?;

    let rule_set = RuleSet::find_or_fail(rule_version.rule_set_id).await?;
    let compared = compared_with(&rule_set, &rule_version).await?;
    let before = compared.as_ref().map(|version| &version.document);
    let changes = diff::lines(
        &before
            .map(serde_json::to_string_pretty)
            .transpose()?
            .unwrap_or_default(),
        &serde_json::to_string_pretty(&rule_version.document)?,
    );
    let can_approve =
        user.can(RuleVersionPolicy::approve, &rule_version).await? && rule_version.status == RuleStatus::Pending;
    let approval = match rule_version.approved_by_id {
        Some(id) => Some(json!({
            "by": User::find(id).await?.map(|user| user.name),
            "self_approved": rule_version.self_approved,
            "at": rule_version.activated_at,
        })),
        None => None,
    };
    let shadow = match rule_version.status {
        RuleStatus::Shadow => Some(metrics::shadow_report(&rule_version).await?),
        _ => None,
    };

    Ok(inertia::render(
        "RuleVersions/Show",
        props! {
            ruleSet => &rule_set,
            version => &rule_version,
            comparedWith => compared.as_ref().map(|v| v.number),
            before,
            after => &rule_version.document,
            changes,
            intact => rule_version.is_intact(),
            canApprove => can_approve,
            alone => alone(&rule_set).await?,
            approval,
            shadow,
        },
    ))
}

/// Whether one person is the whole organization, and so approves their own rules.
async fn alone(rule_set: &RuleSet) -> laravel::Result<bool> {
    Ok(Organization::people_of(rule_set.organization_id).await?.alone())
}

/// A pending version is compared with the one it would replace; any other with the
/// last version that took effect before it.
async fn compared_with(rule_set: &RuleSet, version: &RuleVersion) -> laravel::Result<Option<RuleVersion>> {
    if version.status == RuleStatus::Pending {
        return current(rule_set).await;
    }
    RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(rule_set.id))
        .filter(RuleVersion::number.lt(version.number))
        .filter(RuleVersion::activated_at.is_not_null())
        .order_by(RuleVersion::number.desc())
        .first()
        .await
}

async fn current(rule_set: &RuleSet) -> laravel::Result<Option<RuleVersion>> {
    RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(rule_set.id))
        .filter(RuleVersion::status.eq(RuleStatus::Active))
        .first()
        .await
}
