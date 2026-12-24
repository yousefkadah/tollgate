//! From what the model wrote to a form a person sees filled in. The trust core says
//! which fields it may fill in and which values must come from the person; what is left
//! here is finding what a suggestion names and writing it the way the form takes it.

use laravel::prelude::*;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tollgate_core::helper::{self, Form, Limits};
use tollgate_core::lesson::Lesson;
use tollgate_core::rules::DataClass;
use tollgate_core::solo::Source;

use crate::actions::{projects, rules};
use crate::integrations::accounts;
use crate::models::{
    AgentRun, AgentRunPolicy, ChannelKind, CheckSpec, CodeHost, Membership, ModelProvider, ModelRoute,
    NotificationEvent, Organization, Project, Provider, ReviewDocument, RuleDocument, RuleSet, RuleSetPolicy, RunMode,
    RunStatus, User,
};

/// How the block that holds a form starts.
pub const FENCE: &str = "```tollgate";

/// Points to a page instead of filling in a form.
const PAGE: &str = "page";

/// A form as the model fills it in.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Suggestion {
    pub form: String,
    #[serde(default)]
    pub fields: Map<String, Value>,
}

/// A form as the person sees it: where it is, and what is filled in.
#[derive(Clone, Debug, Serialize)]
pub struct Draft {
    pub form: &'static str,
    pub href: String,
    pub organization_id: u64,
    pub fields: Value,
    /// The rules in force, to show what the drafted ones change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<RuleDocument>,
}

impl Draft {
    fn new(
        form: Form,
        organization: &Organization,
        href: impl Into<String>,
        fields: Vec<(&str, Option<Value>)>,
    ) -> Draft {
        let filled = fields
            .into_iter()
            .filter_map(|(name, value)| Some((name.to_string(), value?)))
            .collect();
        Draft {
            form: form.as_str(),
            href: href.into(),
            organization_id: organization.id,
            fields: Value::Object(filled),
            before: None,
        }
    }
}

/// Parts what the model wrote into its text and the form it filled in, if it did.
pub fn split(raw: &str) -> (String, Option<Result<Suggestion, String>>) {
    let raw: String = raw
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    let Some((before, rest)) = raw.split_once(FENCE) else {
        return (raw.trim().to_string(), None);
    };
    let (block, after) = rest.split_once("```").unwrap_or((rest, ""));
    let text = match after.split_once(FENCE) {
        Some((between, _)) => format!("{}\n\n{}", before.trim(), between.trim()),
        None => format!("{}\n\n{}", before.trim(), after.trim()),
    };
    let suggestion = if after.contains(FENCE) {
        Err("Fill in one form at a time.".to_string())
    } else {
        serde_json::from_str(block.trim()).map_err(|error| format!("The block isn't the JSON asked for: {error}."))
    };
    (text.trim().to_string(), Some(suggestion))
}

/// The form `suggestion` fills in, or why the person doesn't get to see it, in words for
/// the model. `written` is what the person wrote in this conversation.
pub async fn draft(
    organization: &Organization,
    user: &User,
    suggestion: &Suggestion,
    written: &[&str],
) -> laravel::Result<Result<Draft, String>> {
    if suggestion.form == PAGE {
        return Ok(page(organization, suggestion));
    }
    let Some(form) = Form::parse(&suggestion.form) else {
        return Ok(Err(format!("There is no form called {:?}.", suggestion.form)));
    };
    let values = match flat(&suggestion.fields) {
        Ok(values) => values,
        Err(why) => return Ok(Err(why)),
    };
    let values: Vec<(&str, &str)> = values.iter().map(|(name, value)| (*name, value.as_str())).collect();
    if let Err(refusal) = helper::check(form, &values, written) {
        return Ok(Err(refusal.to_string()));
    }
    match form {
        Form::Integration => Ok(fields(suggestion).and_then(|fields| integration(organization, fields))),
        Form::Project => and_then(fields(suggestion), async |fields| project(organization, fields).await).await,
        Form::Route => and_then(fields(suggestion), async |fields| route(organization, fields).await).await,
        Form::Rules => {
            and_then(fields(suggestion), async |fields| {
                rule_version(organization, user, fields).await
            })
            .await
        }
        Form::Channel => Ok(fields(suggestion).map(|fields| channel(organization, fields))),
        Form::Run => and_then(fields(suggestion), async |fields| run(organization, user, fields).await).await,
        Form::SendBack => {
            and_then(fields(suggestion), async |fields| {
                send_back(organization, user, fields).await
            })
            .await
        }
        Form::Lesson => {
            and_then(fields(suggestion), async |fields| {
                lesson(organization, user, fields).await
            })
            .await
        }
    }
}

async fn and_then<T>(
    fields: Result<T, String>,
    then: impl AsyncFnOnce(T) -> laravel::Result<Result<Draft, String>>,
) -> laravel::Result<Result<Draft, String>> {
    match fields {
        Ok(fields) => then(fields).await,
        Err(why) => Ok(Err(why)),
    }
}

fn fields<T: DeserializeOwned>(suggestion: &Suggestion) -> Result<T, String> {
    serde_json::from_value(Value::Object(suggestion.fields.clone()))
        .map_err(|error| format!("The {} form can't take that: {error}.", suggestion.form))
}

/// Every field with each of its values as text, an empty one too, for the trust core.
fn flat(fields: &Map<String, Value>) -> Result<Vec<(&str, String)>, String> {
    fn one<'a>(name: &'a str, value: &Value, into: &mut Vec<(&'a str, String)>) -> Result<(), String> {
        match value {
            Value::Null => into.push((name, String::new())),
            Value::String(text) => into.push((name, text.clone())),
            Value::Bool(_) | Value::Number(_) => into.push((name, value.to_string())),
            Value::Array(values) if values.is_empty() => into.push((name, String::new())),
            Value::Array(values) => values.iter().try_for_each(|value| one(name, value, into))?,
            Value::Object(parts) => parts.values().try_for_each(|value| one(name, value, into))?,
        }
        if into.len() > 200 {
            return Err(format!("{name} holds more than a form can."));
        }
        Ok(())
    }
    let mut values = Vec::new();
    for (name, value) in fields {
        one(name, value, &mut values)?;
    }
    Ok(values)
}

fn page(organization: &Organization, suggestion: &Suggestion) -> Result<Draft, String> {
    let page = suggestion.fields.get(PAGE).and_then(Value::as_str).unwrap_or_default();
    if suggestion.fields.len() != 1 || !helper::PAGES.contains(&page) {
        return Err(format!("A page is one of {}.", helper::PAGES.join(", ")));
    }
    Ok(Draft {
        form: PAGE,
        href: page.to_string(),
        organization_id: organization.id,
        fields: json!({}),
        before: None,
    })
}

fn text(value: Option<String>) -> Option<Value> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(Value::String)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct IntegrationFields {
    provider: Provider,
    url: Option<String>,
    email: Option<String>,
    organization: Option<String>,
}

fn integration(organization: &Organization, fields: IntegrationFields) -> Result<Draft, String> {
    if fields.provider == Provider::Bitbucket && fields.url.is_some() {
        return Err("Tollgate supports Bitbucket Cloud only, which needs no address.".into());
    }
    Ok(Draft::new(
        Form::Integration,
        organization,
        "/integrations",
        vec![
            ("provider", Some(json!(fields.provider))),
            ("url", text(fields.url)),
            ("email", text(fields.email)),
            ("organization", text(fields.organization)),
        ],
    ))
}

/// Patterns, as a list or one a line.
#[derive(Deserialize)]
#[serde(untagged)]
enum Lines {
    One(String),
    Many(Vec<String>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectFields {
    host: CodeHost,
    account: Option<String>,
    folder: Option<String>,
    repo: Option<String>,
    name: Option<String>,
    branch: Option<String>,
    check: Option<String>,
    protected: Option<Lines>,
    image: Option<String>,
}

async fn project(organization: &Organization, fields: ProjectFields) -> laravel::Result<Result<Draft, String>> {
    let local = fields.host == CodeHost::Local;
    let source = if local { Source::Folder } else { Source::CodeHost };
    if let Err(refusal) = organization.may_add_project(source).await? {
        return Ok(Err(refusal.to_string()));
    }
    if local && fields.repo.is_some() {
        return Ok(Err("A repository on this computer is named by its folder.".into()));
    }
    let mut account = None;
    if let Some(provider) = fields.host.provider() {
        let mut connected = accounts::of_organization(organization.id).await?;
        connected.retain(|one| one.provider == provider);
        if connected.is_empty() {
            return Ok(Err(format!(
                "{0} isn't connected yet. Fill in the integration form for {0} first.",
                provider.label()
            )));
        }
        if let Some(name) = &fields.account {
            let mut meant = connected.iter().filter(|one| one.goes_by(name));
            let (Some(one), None) = (meant.next(), meant.next()) else {
                return Ok(Err(format!(
                    "{name:?} isn't the name of one account on {}. Connected there: {}.",
                    provider.label(),
                    accounts::listed(&connected.iter().collect::<Vec<_>>())
                )));
            };
            // As the form names it.
            account = Some(one.named());
        }
        if fields.folder.is_some() {
            return Ok(Err("Only a repository on this computer has a folder.".into()));
        }
        if let Some(repo) = &fields.repo
            && !projects::hosted_repository(repo.trim(), fields.host)
        {
            return Ok(Err(format!(
                "{repo:?} isn't a repository's path: {}",
                projects::REPOSITORY_FORMS
            )));
        }
    }
    let protected = fields.protected.map(|lines| match lines {
        Lines::One(lines) => lines,
        Lines::Many(patterns) => patterns.join("\n"),
    });
    Ok(Ok(Draft::new(
        Form::Project,
        organization,
        format!("/organizations/{}/projects/create", organization.id),
        vec![
            ("host", Some(json!(fields.host))),
            ("account", text(account)),
            ("folder", text(fields.folder)),
            ("repo", text(fields.repo)),
            ("name", text(fields.name)),
            ("branch", text(fields.branch)),
            ("check", text(fields.check)),
            ("protected", text(protected)),
            ("image", text(fields.image)),
        ],
    )))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RouteFields {
    name: String,
    provider: ModelProvider,
    model: String,
    max_data_class: Option<String>,
}

async fn route(organization: &Organization, fields: RouteFields) -> laravel::Result<Result<Draft, String>> {
    let taken = ModelRoute::query()
        .filter(ModelRoute::organization_id.eq(organization.id) & ModelRoute::name.eq(&fields.name))
        .exists()
        .await?;
    if taken {
        return Ok(Err(format!(
            "There is already a route named {}, and saving another replaces it. Use a new name.",
            fields.name
        )));
    }
    if !fields.provider.api().accepts_model(&fields.model) {
        return Ok(Err("That isn't a model's ID as its provider writes it.".into()));
    }
    let class = fields.max_data_class.unwrap_or_else(|| "internal".into());
    if DataClass::parse(&class).is_none() {
        return Ok(Err(
            "max_data_class is public, internal, confidential or restricted.".into()
        ));
    }
    let (base_url, credential) = match fields.provider {
        ModelProvider::Anthropic => ("https://api.anthropic.com", "env:ANTHROPIC_API_KEY"),
        ModelProvider::Openai => ("https://api.openai.com", "env:OPENAI_API_KEY"),
        ModelProvider::Google => ("https://generativelanguage.googleapis.com", "env:GEMINI_API_KEY"),
    };
    Ok(Ok(Draft::new(
        Form::Route,
        organization,
        "/routes",
        vec![
            ("name", text(Some(fields.name))),
            ("provider", Some(json!(fields.provider))),
            ("model", text(Some(fields.model))),
            ("base_url", Some(json!(base_url))),
            ("max_data_class", Some(json!(class))),
            ("credential", Some(json!(credential))),
        ],
    )))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RulesFields {
    rule_set: u64,
    #[serde(default)]
    protect: Vec<String>,
    #[serde(default)]
    checks: Vec<NewCheck>,
    max_changed_files: Option<u32>,
    budget_cents: Option<u64>,
    approvals: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewCheck {
    name: String,
    command: String,
}

/// The rules in force with what was asked for added. Nothing in them is taken away, and
/// the trust core refuses a limit looser than the one there is.
async fn rule_version(
    organization: &Organization,
    user: &User,
    fields: RulesFields,
) -> laravel::Result<Result<Draft, String>> {
    let set = RuleSet::find(fields.rule_set)
        .await?
        .filter(|set| set.organization_id == organization.id);
    let seen = match &set {
        Some(set) => user.can(RuleSetPolicy::view, set).await?,
        None => false,
    };
    let Some(set) = set.filter(|_| seen) else {
        return Ok(Err("There is no such rule set. Use an id from the setup.".into()));
    };
    let version = rules::active(&set).await?;
    let before = version
        .as_ref()
        .map(|version| version.document.clone())
        .unwrap_or_default();
    let mut document = before.clone();

    for pattern in fields.protect {
        let pattern = pattern.trim().to_string();
        if !pattern.is_empty() && !document.protected.contains(&pattern) {
            document.protected.push(pattern);
        }
    }
    for check in fields.checks {
        let command = vec!["sh".to_string(), "-c".to_string(), check.command];
        match document.checks.iter().find(|known| known.name == check.name) {
            Some(known) if known.command == command => {}
            Some(known) => {
                return Ok(Err(format!(
                    "There is already a check named {}. The helper only adds checks, so give the new one another name.",
                    known.name
                )));
            }
            None => document.checks.push(CheckSpec {
                name: check.name,
                command,
            }),
        }
    }

    let approvals = document.review.as_ref().and_then(|review| review.approvals);
    let approvers = Membership::query()
        .filter(Membership::organization_id.eq(organization.id))
        .get()
        .await?
        .iter()
        .filter(|membership| membership.role.approves_changes())
        .count();
    let limits = helper::tighten(
        &Limits {
            max_changed_files: document.max_changed_files.map(u64::from),
            budget_cents: document.budget_cents,
            approvals: approvals.map(u64::from),
        },
        &Limits {
            max_changed_files: fields.max_changed_files.map(u64::from),
            budget_cents: fields.budget_cents,
            approvals: fields.approvals.map(u64::from),
        },
        u64::try_from(approvers).unwrap_or(u64::MAX),
    );
    let limits = match limits {
        Ok(limits) => limits,
        Err(refusal) => return Ok(Err(refusal.to_string())),
    };
    let count = |n: Option<u64>| n.and_then(|n| u32::try_from(n).ok());
    document.max_changed_files = count(limits.max_changed_files);
    document.budget_cents = limits.budget_cents;
    if count(limits.approvals) != approvals {
        document.review.get_or_insert_with(ReviewDocument::default).approvals = count(limits.approvals);
    }

    if document == before {
        return Ok(Err(
            "The rules already say all of that, so there is nothing to change.".into()
        ));
    }
    if let Err(error) = rules::validate(&set, &document) {
        return match error.status().as_u16() {
            422 => Ok(Err(error.to_string())),
            _ => Err(error),
        };
    }
    let mut draft = Draft::new(
        Form::Rules,
        organization,
        format!("/rule-sets/{}/versions/create", set.id),
        vec![
            ("rule_set", Some(json!(set.id))),
            ("name", Some(json!(set.name))),
            // The version it was drafted from, so it isn't laid over a newer one.
            ("based_on", version.map(|version| json!(version.number))),
            ("document", Some(json!(document))),
        ],
    );
    draft.before = Some(before);
    Ok(Ok(draft))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChannelFields {
    kind: ChannelKind,
    name: Option<String>,
    team: Option<String>,
    events: Option<Vec<NotificationEvent>>,
}

fn channel(organization: &Organization, fields: ChannelFields) -> Draft {
    Draft::new(
        Form::Channel,
        organization,
        "/notifications",
        vec![
            ("kind", Some(json!(fields.kind))),
            ("name", text(fields.name)),
            ("team", text(fields.team)),
            ("events", fields.events.map(|events| json!(events))),
        ],
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunFields {
    project: String,
    task: String,
    mode: Option<RunMode>,
    /// Whether the task is big enough for several agents to share. The person still picks.
    team: Option<bool>,
    /// Whether another agent should write the tests first. The person still picks.
    tests_first: Option<bool>,
}

/// The project of `organization` called `name`, or that there is none `user` sees.
async fn named(organization: &Organization, user: &User, name: &str) -> laravel::Result<Result<Project, String>> {
    let project = Project::kept_in(organization.id, user)
        .await?
        .into_iter()
        .find(|project| project.name == name.trim());
    Ok(project.ok_or_else(|| {
        format!("There is no project named {name:?}. Use a name from the setup, or add the project first.")
    }))
}

async fn run(organization: &Organization, user: &User, fields: RunFields) -> laravel::Result<Result<Draft, String>> {
    let project = match named(organization, user, &fields.project).await? {
        Ok(project) => project,
        Err(why) => return Ok(Err(why)),
    };
    let task = fields.task.trim();
    if task.is_empty() || task.chars().count() > 20_000 {
        return Ok(Err("Write the task in a few sentences.".into()));
    }
    Ok(Ok(Draft::new(
        Form::Run,
        organization,
        format!("/runs/create?project_id={}", project.id),
        vec![
            ("project_id", Some(json!(project.id))),
            ("task", Some(json!(task))),
            ("mode", Some(json!(fields.mode.unwrap_or(RunMode::Build)))),
            ("team", fields.team.map(|team| json!(team))),
            ("tests_first", fields.tests_first.map(|first| json!(first))),
        ],
    )))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SendBackFields {
    run: u64,
    notes: String,
}

/// The notes a change would be sent back with, while it waits for that decision.
async fn send_back(
    organization: &Organization,
    user: &User,
    fields: SendBackFields,
) -> laravel::Result<Result<Draft, String>> {
    let id = fields.run;
    let run = match AgentRun::find(id).await? {
        Some(run) if user.can(AgentRunPolicy::view, &run).await? => Project::find(run.project_id)
            .await?
            .filter(|project| project.organization_id == organization.id)
            .map(|_| run),
        _ => None,
    };
    let Some(run) = run else {
        return Ok(Err(format!("There is no run {id}.")));
    };
    if run.status != RunStatus::AwaitingApproval {
        return Ok(Err(format!(
            "Run {id}'s change isn't waiting for approval, so it can't be sent back."
        )));
    }
    let review = rules::for_run(&run).await?.review;
    if !review.may_send_back(u32::try_from(run.attempt).unwrap_or(u32::MAX)) {
        return Ok(Err(format!(
            "Run {id} is attempt {} of the {} the rules allow, so it can't be sent back again.",
            run.attempt,
            review.attempts()
        )));
    }
    let notes = fields.notes.trim();
    if notes.is_empty() || notes.chars().count() > 4000 {
        return Ok(Err("Say what to change in at most 4000 characters.".into()));
    }
    Ok(Ok(Draft::new(
        Form::SendBack,
        organization,
        format!("/runs/{id}"),
        vec![("run", Some(json!(id))), ("notes", Some(json!(notes)))],
    )))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LessonFields {
    project: String,
    text: String,
    path: Option<String>,
}

/// A lesson in words the trust core would take, for a person to read and keep.
async fn lesson(
    organization: &Organization,
    user: &User,
    fields: LessonFields,
) -> laravel::Result<Result<Draft, String>> {
    let project = match named(organization, user, &fields.project).await? {
        Ok(project) => project,
        Err(why) => return Ok(Err(why)),
    };
    let path = fields.path.as_deref().filter(|path| !path.trim().is_empty());
    let lesson = match Lesson::new(&fields.text, path) {
        Ok(lesson) => lesson,
        Err(why) => return Ok(Err(why)),
    };
    Ok(Ok(Draft::new(
        Form::Lesson,
        organization,
        "/lessons",
        vec![
            ("project_id", Some(json!(project.id))),
            ("text", Some(json!(lesson.text()))),
            ("path", lesson.path().map(|path| json!(path))),
        ],
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_text_and_at_most_one_form() {
        let (text, none) = split("  Add a project next.\n");
        assert_eq!(text, "Add a project next.");
        assert!(none.is_none());

        let block = "```tollgate\n{\"form\": \"run\", \"fields\": {\"project\": \"shop\"}}\n```";
        let (text, one) = split(&format!("Here.\n\n{block}\n\nPress the button."));
        assert_eq!(text, "Here.\n\nPress the button.");
        assert_eq!(one.unwrap().unwrap().form, "run");

        for broken in [
            format!("{block}\n{block}"),
            "```tollgate\n{\"form\": \"run\"".to_string(),
            "```tollgate\n{\"form\": \"run\", \"then\": \"save\"}\n```".to_string(),
            "```tollgate\nrm -rf\n```".to_string(),
        ] {
            assert!(split(&broken).1.unwrap().is_err(), "{broken}");
        }
        // Another block is only text.
        assert!(split("```sh\nnpm test\n```").1.is_none());
    }

    #[test]
    fn every_value_reaches_the_trust_core() {
        let fields = json!({
            "a": "x", "b": ["y", { "c": "z", "d": 4 }], "e": [], "f": null, "g": true,
        });
        let values = flat(fields.as_object().unwrap()).unwrap();
        for expected in [
            ("a", "x"),
            ("b", "y"),
            ("b", "z"),
            ("b", "4"),
            ("e", ""),
            ("f", ""),
            ("g", "true"),
        ] {
            assert!(
                values.iter().any(|(name, value)| (*name, value.as_str()) == expected),
                "{expected:?}"
            );
        }
        assert!(flat(json!({ "a": vec!["x"; 300] }).as_object().unwrap()).is_err());
    }
}
