use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::{Value, json};
use tollgate_core::review::Severity;
use tollgate_core::rules::DataClass;

use crate::actions::agents::Agent;
use crate::actions::{improvements, metrics, model_routes, outside_checks, rules};
use crate::http::handlers::rule_versions;
use crate::integrations::signals::SOURCES;
use crate::models::{
    IntegrationPolicy, ModelRoute, Organization, Project, Role, RuleDocument, RuleSet, RuleSetPolicy, RuleStatus,
    RuleVersion, RuleVersionPolicy, User,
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

/// What a button on another page wants from the form.
#[laravel::query]
pub struct Wanted {
    /// What the form turns on.
    #[validate(max_length(64))]
    turn_on: Option<String>,
    /// `waiting` starts from a version that waits for approval, `in_force` from the one in
    /// force.
    #[validate(max_length(64))]
    from: Option<String>,
}

pub async fn create(
    user: Authenticated<User>,
    rule_set: RuleSet,
    Query(wanted): Query<Wanted>,
) -> laravel::Result<Page> {
    user.authorize(RuleSetPolicy::propose, &rule_set).await?;

    let current = rules::active(&rule_set).await?;
    // What another button asked for may still wait for approval. Whoever turns on one thing
    // more goes on from there: approving a version of its own would take the other one back.
    let goes_on = match wanted.from.as_deref() {
        Some("in_force") => false,
        Some("waiting") => true,
        _ => wanted.turn_on.is_some(),
    };
    let waiting = match goes_on {
        true => rules::waiting(&rule_set, current.as_ref()).await?.into_iter().next(),
        false => None,
    };
    let based_on = current.as_ref().map(|version| version.number);
    let document = current.map(|version| version.document).unwrap_or_default();
    let options = options(&rule_set).await?;
    let closed_tests = rules::closes_tests(waiting.as_ref().map_or(&document, |version| &version.document));

    Ok(inertia::render(
        "RuleVersions/Create",
        props! {
            ruleSet => &rule_set,
            document,
            basedOn => based_on,
            waiting => waiting.map(|version| json!({
                "id": version.id,
                "number": version.number,
                "document": version.document,
            })),
            options,
            alone => alone(&rule_set).await?,
            closedTests => closed_tests,
        },
    ))
}

/// The values the editor offers, each one the trust core accepts.
async fn options(rule_set: &RuleSet) -> laravel::Result<Value> {
    let routes = model_routes::in_force(rule_set.organization_id)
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
    let compared = rules::compared_with(&rule_set, &rule_version).await?;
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
    let reach = match rule_version.status {
        RuleStatus::Pending | RuleStatus::Shadow => {
            let seen = Project::kept_in(rule_set.organization_id, &user).await?;
            rules::reach(&rule_set, &rule_version, seen).await?
        }
        RuleStatus::Active | RuleStatus::Retired => None,
    };
    let shadow = match rule_version.status {
        RuleStatus::Shadow => Some(metrics::shadow_report(&rule_version, &Project::ids_seen_by(&user).await?).await?),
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
            reach,
            shadow,
            listening => listening(&user, &rule_set, &rule_version).await?,
        },
    ))
}

/// The projects that hear from a service `version` asks for proposals from, once it is in
/// force. Only for whoever can have Tollgate look there now.
async fn listening(user: &User, set: &RuleSet, version: &RuleVersion) -> laravel::Result<Vec<Value>> {
    let Some(asked) = version
        .document
        .improvements
        .as_ref()
        .filter(|_| version.status == RuleStatus::Active)
    else {
        return Ok(Vec::new());
    };
    let organization = Organization::find_or_fail(set.organization_id).await?;
    if !user.can(IntegrationPolicy::manage, &organization).await? {
        return Ok(Vec::new());
    }
    let mut projects = Project::kept_in(organization.id, user).await?;
    projects.retain(|project| {
        rules::applies_to(set, project)
            && SOURCES.into_iter().any(|source| {
                let mut kinds = improvements::leads_to(source).iter();
                project.hears_from(source).is_some() && kinds.any(|kind| !asked.paths(*kind).is_empty())
            })
    });
    Ok(projects
        .iter()
        .map(|project| json!({ "id": project.id, "name": project.name }))
        .collect())
}

/// Whether one person is the whole organization, and so approves their own rules.
async fn alone(rule_set: &RuleSet) -> laravel::Result<bool> {
    Ok(Organization::people_of(rule_set.organization_id).await?.alone())
}
