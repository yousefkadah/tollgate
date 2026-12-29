//! Whether each connection still works. The service is asked when a token is saved, when
//! someone presses Check, and once a day, since tokens expire while nobody looks.
//!
//! And connecting one by allowing Tollgate there: the person goes to the service, says
//! yes, and comes back connected. If what they allowed reaches several places, such as their
//! own organization and their company's, they say first which one Tollgate may use.
//!
//! An organization can connect several accounts of one code host. A new one joins the
//! others: it takes the place of another only on the same account, or where a person said
//! so, because every project keeps going through the account it had.

use std::collections::{BTreeMap, BTreeSet};

use laravel::model::{create, update};
use laravel::time::{Timestamp, ToSpan};
use laravel::{cache, db, str};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tollgate_core::connect::{self, Meant};
use tollgate_core::ticket;

use crate::actions::{github_connection, journal, people, policy_repository, projects, unfinished};
use crate::integrations::accounts::{self, account_in, listed, together};
use crate::integrations::code_host::browse;
use crate::integrations::mcp::Refusal;
use crate::integrations::reach::{self, About, Problem, Reach};
use crate::integrations::sign_in::{self, Service, Tokens, Way};
use crate::integrations::{Connection, TicketSource, jira, pagerduty, sentry};
use crate::models::{
    AgentRun, CodeHost, Integration, Organization, PolicyRepository, Project, Provider, TicketWatch, User,
};

/// What one round of checks found.
#[derive(Debug, Default)]
pub struct Checked {
    pub asked: usize,
    /// Connections their service refused.
    pub broken: usize,
}

/// What works only while one of an organization's services is connected.
#[derive(Debug, Default, Serialize)]
pub struct Uses {
    pub projects: Vec<UsedBy>,
    /// The repository the organization's rules are read from.
    pub rules: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct UsedBy {
    pub id: u64,
    pub name: String,
    #[serde(rename = "for")]
    pub purposes: Vec<Purpose>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// Its runs start from the code there, and approved changes go there.
    Code,
    /// Marked tickets there start its runs.
    Tickets,
    /// People, or programs with their token, lately gave its runs a ticket from there.
    Given,
    /// What goes wrong in production there proposes improvements.
    Signals,
}

/// How far back a run counts as a use of the service its ticket is from.
const LATELY_DAYS: i64 = 90;

/// What in `organization` uses each of the connections it has, in their order.
pub async fn uses(organization: &Organization, connected: &[Integration]) -> laravel::Result<Vec<Uses>> {
    let projects = Project::kept()
        .filter(Project::organization_id.eq(organization.id))
        .order_by(Project::id.asc())
        .get()
        .await?;
    let watched: BTreeMap<u64, TicketWatch> = TicketWatch::query()
        .filter(TicketWatch::project_id.is_in(projects.iter().map(|project| project.id).collect::<Vec<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|watch| (watch.project_id, watch))
        .collect();
    let rules = PolicyRepository::first_where(PolicyRepository::organization_id.eq(organization.id)).await?;
    let given = given_tickets(&projects).await?;
    let purposes = |project: &Project, account: &Integration| {
        let gave = given.get(&project.id).is_some_and(|sources| {
            sources.iter().any(|source| {
                accounts::for_ticket(connected, source.provider, project, source.place())
                    .is_ok_and(|read_with| read_with.id == account.id)
            })
        });
        let tickets = watched.get(&project.id).is_some_and(|watch| {
            accounts::for_ticket(connected, watch.provider, project, &watch.place)
                .is_ok_and(|read_with| read_with.id == account.id)
        });
        let signals = match account.provider {
            Provider::Sentry => project.sentry_project.is_some(),
            Provider::Pagerduty => project.pagerduty_service.is_some(),
            Provider::Datadog => project.datadog_monitor_tag.is_some(),
            _ => false,
        };
        [
            (project.integration_id == Some(account.id), Purpose::Code),
            (tickets, Purpose::Tickets),
            (gave, Purpose::Given),
            (signals, Purpose::Signals),
        ]
        .into_iter()
        .filter_map(|(uses, purpose)| uses.then_some(purpose))
        .collect::<Vec<_>>()
    };
    Ok(connected
        .iter()
        .map(|account| Uses {
            projects: projects
                .iter()
                .map(|project| UsedBy {
                    id: project.id,
                    name: project.name.clone(),
                    purposes: purposes(project, account),
                })
                .filter(|used| !used.purposes.is_empty())
                .collect(),
            rules: rules
                .as_ref()
                .filter(|kept| kept.integration_id == Some(account.id))
                .map(|kept| kept.repo.clone()),
        })
        .collect())
}

/// The tickets each of `projects` had runs started from lately, by a person or over the API.
async fn given_tickets(projects: &[Project]) -> laravel::Result<BTreeMap<u64, Vec<TicketSource>>> {
    let started = AgentRun::whole()
        .filter(AgentRun::ticket_source.is_not_null() & AgentRun::created_at.ge(laravel::now() - LATELY_DAYS.days()))
        // Not those Tollgate started from a marked ticket, or from what went wrong in production.
        .filter(AgentRun::by_itself.is_null() & AgentRun::improvement.is_null() & AgentRun::previous_run_id.is_null());
    let having = started
        .clone()
        .filter(AgentRun::project_id.is_in(projects.iter().map(|project| project.id).collect::<Vec<_>>()))
        .pluck(AgentRun::project_id)
        .await?;
    let mut given = BTreeMap::new();
    for project in having.into_iter().collect::<BTreeSet<_>>() {
        let sources = started
            .clone()
            .filter(AgentRun::project_id.eq(project))
            .pluck(AgentRun::ticket_source)
            .await?;
        given.insert(project, sources.into_iter().flatten().map(|source| source.0).collect());
    }
    Ok(given)
}

/// Puts what the service said into a connection's settings, for the page.
pub fn note(settings: &mut Value, reach: &Reach) {
    // An app that may use no repository just now is still on the account it was.
    if reach.who.is_some() || settings["app_id"].is_null() {
        settings["who"] = json!(reach.who);
    }
    settings["reaches"] = json!(reach.what);
    settings["checked_at"] = json!(laravel::now().timestamp());
    settings["problem"] = Value::Null;
}

/// When a connection was made, which tells it from the one before.
pub fn made(settings: &mut Value) {
    settings["connected_at"] = json!(laravel::now().timestamp());
}

/// A connection its service said yes to, before it is stored.
pub struct Answered {
    pub provider: Provider,
    pub settings: Value,
    pub token: String,
}

/// Which connection a new one takes the place of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// The one on the same account, if there is one.
    Account,
    /// None: the person connects another account.
    New,
    /// The one they renew, with the same account unless they said it may be another.
    Of { id: u64, any_account: bool },
}

/// Why a connection wasn't kept.
#[derive(Debug, PartialEq, Eq)]
pub enum NotKept {
    /// The one it was to renew is gone.
    Gone,
    /// Its account has a connection of its own.
    Connected { account: String },
    /// It is for another account than the one it was to renew.
    AnotherAccount { account: String, renewed: String },
    /// It reaches only its own account's repositories, and the one whose place it would take
    /// carries others, for these projects.
    Narrower { account: String, stops: Vec<String> },
}

impl NotKept {
    pub fn says(&self) -> String {
        match self {
            NotKept::Gone => "That connection was disconnected meanwhile. Connect it again.".to_string(),
            NotKept::Connected { account } => format!("{account} is connected already. Renew it on its own card."),
            NotKept::AnotherAccount { account, renewed } => format!(
                "This is {account}'s, and the connection you are renewing is {renewed}'s. To have both, connect \
                 {account} as another account."
            ),
            NotKept::Narrower { account, stops } => {
                let (repository, them) = match stops.as_slice() {
                    [only] => ("its repository", only.clone()),
                    _ => ("their repositories", "them".to_string()),
                };
                format!(
                    "Nothing changed. The new connection reaches only {account}'s own repositories, so {} would stop. \
                     Connect the account that owns {repository} and choose it for {them} first.",
                    together(stops)
                )
            }
        }
    }
}

/// A connection that was kept.
pub struct Kept {
    pub integration: Integration,
    /// Whether its account was connected already, and worked.
    pub again: bool,
    /// The names of the other accounts on the same code host.
    beside: Option<String>,
    /// What had no account and goes through this one now.
    took: Vec<String>,
}

impl Kept {
    pub fn says(&self) -> String {
        let service = self.integration.provider.label();
        let account = self.integration.named();
        let connected = match &self.beside {
            _ if self.again => {
                format!(
                    "{service} is connected as {account} again. For another account, switch to it on {service} first."
                )
            }
            Some(others) => format!("{service} is connected as {account}, beside {others}."),
            None => format!("{service} is connected."),
        };
        match self.took.as_slice() {
            [] => connected,
            [one] => format!("{connected} {one} goes through it now."),
            took => format!("{connected} {} go through it now.", together(took)),
        }
    }
}

/// Stores a connection `by` made for `organization`, and gives it the projects that wait
/// for its account.
pub async fn keep(
    organization: &Organization,
    by: &User,
    new: Answered,
    place: Place,
) -> laravel::Result<Result<Kept, NotKept>> {
    // One from before Tollgate asked whose it is may be on this very account.
    for unknown in accounts::of_organization(organization.id).await? {
        if unknown.provider == new.provider && new.provider.is_code_host() && unknown.account().is_none() {
            let _ = check(unknown).await?;
        }
    }
    let kept = cache::lock(&format!("integrations:{}", organization.id), 60.seconds())?
        .block(30.seconds())
        .get(async || {
            let connected = accounts::of_organization(organization.id).await?;
            let there: Vec<&Integration> = connected.iter().filter(|one| one.provider == new.provider).collect();
            let old = match taken(&there, &new, place) {
                Ok(old) => old,
                Err(refused) => return Ok(Err(refused)),
            };
            if let Some(old) = old
                && !matches!(place, Place::Of { any_account: true, .. })
            {
                let stops = stopped_by(old, &new).await?;
                if !stops.is_empty() {
                    let account = account_in(&new.settings).unwrap_or(new.provider.label()).to_string();
                    return Ok(Err(NotKept::Narrower { account, stops }));
                }
            }
            let again = place == Place::Account && old.is_some_and(|old| old.settings["problem"].is_null());
            let others: Vec<&Integration> = there
                .iter()
                .copied()
                .filter(|one| old.is_none_or(|old| old.id != one.id))
                .collect();
            let beside = (!others.is_empty()).then(|| listed(&others));
            let (integration, took) =
                db::transaction(async |_tx| store(organization, by, &new, old, others.is_empty()).await).await?;
            Ok::<_, laravel::Error>(Ok(Kept {
                integration,
                again: again && new.provider.is_code_host(),
                beside,
                took,
            }))
        })
        .await?;
    // However it was connected, there is nothing left to ask about it.
    if kept.is_ok()
        && let Some((question, about)) = Question::open(by).await?
        && question.attempt.provider() == new.provider
        && about.id == organization.id
    {
        Question::forget(by).await?;
    }
    Ok(kept)
}

/// The connection among those to the same service that `new` takes the place of.
fn taken<'a>(there: &[&'a Integration], new: &Answered, place: Place) -> Result<Option<&'a Integration>, NotKept> {
    // Trackers and signals are connected once.
    if !new.provider.is_code_host() {
        return Ok(there.first().copied());
    }
    let account = account_in(&new.settings);
    let server = accounts::server_in(new.provider, &new.settings);
    let same = there.iter().copied().find(|one| {
        account
            .zip(one.account())
            .is_some_and(|(new, old)| new.eq_ignore_ascii_case(old))
            && one.server() == server
    });
    let connected = |one: &Integration| NotKept::Connected { account: one.named() };
    match place {
        Place::Account => Ok(same),
        Place::New => same.map_or(Ok(None), |same| Err(connected(same))),
        Place::Of { id, any_account } => {
            let renewed = there.iter().copied().find(|one| one.id == id).ok_or(NotKept::Gone)?;
            match same {
                Some(same) if same.id != id => Err(connected(same)),
                None if !any_account && renewed.account().is_some() => Err(NotKept::AnotherAccount {
                    account: account.unwrap_or("another account").to_string(),
                    renewed: renewed.named(),
                }),
                _ => Ok(Some(renewed)),
            }
        }
    }
}

/// What goes through `old` and would stop with `new` in its place: an app carries only what
/// its account owns, and a token what its owner was let into.
async fn stopped_by(old: &Integration, new: &Answered) -> laravel::Result<Vec<String>> {
    let mut then = old.clone();
    then.settings = new.settings.clone();
    let stops = |host: CodeHost, repo: &str| {
        old.carries(old.organization_id, host, repo).is_ok() && then.carries(old.organization_id, host, repo).is_err()
    };
    let mut names: Vec<String> = projects::through(old)
        .await?
        .into_iter()
        .filter(|project| project.removed_at.is_none() && stops(project.code_host, &project.repo))
        .map(|project| project.name)
        .collect();
    let rules = PolicyRepository::first_where(PolicyRepository::integration_id.eq(old.id)).await?;
    if rules.is_some_and(|rules| stops(rules.code_host, &rules.repo)) {
        names.push(RULES.to_string());
    }
    Ok(names)
}

/// The repository the rules are read from, among the names of projects.
const RULES: &str = "the rules' repository";

/// Returns the connection as stored, and the names of what it took up.
async fn store(
    organization: &Organization,
    by: &User,
    new: &Answered,
    old: Option<&Integration>,
    only: bool,
) -> laravel::Result<(Integration, Vec<String>)> {
    let settings = new.settings.clone();
    let token = new.token.clone();
    let integration = match old {
        Some(old) => {
            let mut integration = old.clone();
            update!(integration { settings, token }).await?;
            integration
        }
        None => {
            create!(Integration {
                organization_id: organization.id,
                provider: new.provider,
                settings,
                token,
            })
            .await?
        }
    };
    journal::record_organization(
        organization.id,
        "integration.connected",
        serde_json::json!({
            "integration": told(&integration),
            "before": old.map(told),
            "by": people::named(by),
        }),
    )
    .await?;
    if let Some(old) = old.filter(|old| old.named() != integration.named()) {
        // On record for each project, as when a person moves one.
        for mut project in projects::through(old).await? {
            projects::go_through(&mut project, Some(&integration), Some(old), by).await?;
        }
        if let Some(mut rules) = PolicyRepository::first_where(PolicyRepository::integration_id.eq(old.id)).await? {
            policy_repository::go_through(&mut rules, Some(&integration), Some(old), by).await?;
        }
    }
    let took = adopt(organization, by, &integration, only).await?;
    Ok((integration, took))
}

/// Gives `account` the projects and the rules' repository on its host that have none: those
/// it owns, or all it may carry if it is the `only` one there. What was on another server
/// waits for an account on that one. Returns the names of what it got.
async fn adopt(
    organization: &Organization,
    by: &User,
    account: &Integration,
    only: bool,
) -> laravel::Result<Vec<String>> {
    let server = account.server();
    let gets = |host: CodeHost, repo: &str, waits_on: Option<&str>| {
        host.provider() == Some(account.provider)
            && waits_on.is_none_or(|waits_on| waits_on == server)
            && account.carries(organization.id, host, repo).is_ok()
            && (only || account.owns(repo))
    };
    let waiting = Project::query()
        .filter(Project::organization_id.eq(organization.id) & Project::integration_id.is_null())
        .order_by(Project::id.asc())
        .get()
        .await?;
    let mut took = Vec::new();
    for mut project in waiting {
        if gets(project.code_host, &project.repo, project.waits_on.as_deref()) {
            projects::go_through(&mut project, Some(account), None, by).await?;
            if project.removed_at.is_none() {
                took.push(project.name);
            }
        }
    }
    let rules = PolicyRepository::organization_id.eq(organization.id) & PolicyRepository::integration_id.is_null();
    if let Some(mut rules) = PolicyRepository::first_where(rules).await?
        && gets(rules.code_host, &rules.repo, rules.waits_on.as_deref())
    {
        policy_repository::go_through(&mut rules, Some(account), None, by).await?;
        took.push(RULES.to_string());
    }
    Ok(took)
}

/// A connection as the journal names it, without its token.
fn told(integration: &Integration) -> serde_json::Value {
    serde_json::json!({ "id": integration.id, "provider": integration.provider, "name": integration.named() })
}

/// Forgets a connection and its token. What went through it goes through nothing until a
/// person says what.
pub async fn disconnect(integration: Integration, by: &User) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        for mut project in projects::through(&integration).await? {
            projects::go_through(&mut project, None, Some(&integration), by).await?;
        }
        let rules = PolicyRepository::integration_id.eq(integration.id);
        if let Some(mut rules) = PolicyRepository::first_where(rules).await? {
            policy_repository::go_through(&mut rules, None, Some(&integration), by).await?;
        }
        integration.clone().delete().await?;
        journal::record_organization(
            integration.organization_id,
            "integration.disconnected",
            serde_json::json!({ "integration": told(&integration), "by": people::named(by) }),
        )
        .await?;
        Ok(())
    })
    .await
}

/// Asks the service about a stored connection and remembers what it said. One that is
/// down changes nothing: it says nothing about the token.
pub async fn check(integration: Integration) -> laravel::Result<Result<Reach, Problem>> {
    let provider = integration.provider;
    let asked = if sign_in::is_one(&integration.settings) {
        match Connection::of(&integration).await {
            Ok(connection) => reach::ask(&connection).await.map_err(|problem| match problem.about {
                About::Token => Problem::refused(About::Token, sign_in::ended(provider)),
                _ => problem,
            }),
            Err(error) if error.to_string() == sign_in::ended(provider) => {
                Err(Problem::refused(About::Token, sign_in::ended(provider)))
            }
            Err(_) => Err(Problem::unanswered(provider)),
        }
    } else {
        let secret = integration.token.as_ref().map(|token| token.to_string());
        reach::ask_with(provider, &integration.settings, secret.as_deref().unwrap_or_default()).await
    };
    // Someone may have connected it anew, or disconnected it, while the service answered.
    let Some(mut now) = Integration::find(integration.id).await? else {
        return Ok(asked);
    };
    let same = |key: &str| now.settings[key] == integration.settings[key];
    if !["connected_at", "url", "organization"].into_iter().all(same) {
        return Ok(asked);
    }
    let mut settings = now.settings.clone();
    match &asked {
        Ok(reach) => note(&mut settings, reach),
        Err(problem) => {
            settings["checked_at"] = json!(laravel::now().timestamp());
            if problem.refused {
                settings["problem"] = json!(problem.says);
            }
        }
    }
    update!(now { settings }).await?;
    Ok(asked)
}

/// Checks every connection nobody has asked about for a day.
pub async fn check_due() -> laravel::Result<Checked> {
    let since = (laravel::now() - 24.hours()).timestamp();
    let mut checked = Checked::default();
    for integration in Integration::query().order_by(Integration::id.asc()).get().await? {
        let at: Option<Timestamp> = integration.settings["checked_at"]
            .as_str()
            .and_then(|at| at.parse().ok());
        if integration.token.is_none() || at.is_some_and(|at| at > since) {
            continue;
        }
        checked.asked += 1;
        if check(integration).await?.is_err_and(|problem| problem.refused) {
            checked.broken += 1;
        }
    }
    Ok(checked)
}

/// What a sign-in under way is kept as.
const SIGN_IN: &str = "sign-in";

/// What a [`Question`] is kept as.
const QUESTION: &str = "question";

/// A sign-in under way. What proves it is Tollgate that asked never leaves the server, so an
/// answer is worthless to anyone else.
#[derive(Clone, Serialize, Deserialize)]
pub struct Attempt {
    asked: github_connection::Attempt,
    /// Where they sign in, as it was when they started.
    service: Service,
    client_id: String,
    verifier: String,
    redirect_uri: String,
    /// The code Sentry gives out, which is asked about until the person allowed it.
    device_code: Option<String>,
    /// The connection it renews, if it isn't for a new one.
    integration_id: Option<u64>,
    /// The Jira site, the organization at Sentry or the workspace at Bitbucket they want, if
    /// they named one.
    named: Option<String>,
}

/// Tollgate as a service knows it.
pub struct App {
    pub client_id: String,
    /// How a person allows it there.
    pub way: Way,
    /// Where they are sent back to.
    pub redirect_uri: String,
}

/// What a sign-in leaves its person to say: which of the places it reaches is meant.
#[derive(Serialize, Deserialize)]
pub struct Question {
    attempt: Attempt,
    tokens: Tokens,
    choices: Vec<Choice>,
    /// The place they named or had so far, if the sign-in doesn't reach it.
    missing: Option<String>,
    /// Those that are connected and work, of the ones the sign-in reaches.
    in_use: Vec<String>,
}

/// One of the places a sign-in reaches: a Jira site, an organization at Sentry, or a
/// workspace at Bitbucket.
#[derive(Clone, Serialize, Deserialize)]
struct Choice {
    /// The site's address, or the slug of the others.
    id: String,
    name: String,
}

/// A place that is connected now.
struct There {
    connection: u64,
    /// As a [`Choice`] is called.
    place: String,
    works: bool,
}

/// What a sign-in came to.
pub enum Finished {
    /// The service is connected. This tells the person.
    Connected(String),
    /// The page asks the person a [`Question`] first.
    Asks,
}

/// What the person's browser is told to do next.
#[derive(Serialize)]
pub struct Next {
    /// The page at the service to open.
    pub url: String,
    /// The code that page shows, for them to compare.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// How many seconds to wait between asking whether they allowed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub every: Option<u64>,
}

impl Attempt {
    /// Starts a sign-in to `service` for the place that was `named`, if one was. It renews the
    /// connection `integration_id`, if that is given. `Err` says why it can't be done just now.
    pub async fn begin(
        user: &User,
        organization: &Organization,
        service: Service,
        app: App,
        named: Option<String>,
        integration_id: Option<u64>,
    ) -> laravel::Result<Result<Next, String>> {
        let page = sign_in::page_behind(&app.redirect_uri);
        let mut attempt = Attempt {
            asked: github_connection::Attempt::begin(user, organization.id, page),
            service,
            client_id: app.client_id,
            verifier: str::random(64),
            redirect_uri: app.redirect_uri,
            device_code: None,
            integration_id,
            named,
        };
        let service = &attempt.service;
        let next = match app.way {
            Way::Code => {
                let given = match service.code(&attempt.client_id).await {
                    Ok(given) => given,
                    Err(problem) => return Ok(Err(problem)),
                };
                attempt.device_code = Some(given.device_code);
                Next {
                    url: given.url,
                    code: Some(given.user_code),
                    every: Some(given.every),
                }
            }
            Way::Back | Way::Relayed => Next {
                url: service.authorize_url(
                    &attempt.client_id,
                    &attempt.redirect_uri,
                    &attempt.asked.state,
                    &attempt.verifier,
                ),
                code: None,
                every: None,
            },
        };
        unfinished::keep(SIGN_IN, user, &attempt).await?;
        Ok(Ok(next))
    }

    /// The one `user` has under way, and the organization it is for.
    pub async fn open(user: &User) -> laravel::Result<Option<(Attempt, Organization)>> {
        let Some(attempt) = unfinished::find::<Attempt>(SIGN_IN, user).await? else {
            return Ok(None);
        };
        let organization = Organization::find(attempt.organization_id()).await?;
        Ok(organization
            .filter(|organization| attempt.is_from(user, organization))
            .map(|organization| (attempt, organization)))
    }

    /// Forgets the one `user` has under way.
    pub async fn forget(user: &User) -> laravel::Result<()> {
        unfinished::forget(SIGN_IN, user).await
    }

    pub fn provider(&self) -> Provider {
        self.service.provider
    }

    pub fn organization_id(&self) -> u64 {
        self.asked.organization_id
    }

    /// Whether the `state` that `user` came back to `page` with answers this.
    pub fn answered_by(&self, state: Option<&str>, page: &str, user: &User, organization: &Organization) -> bool {
        self.asked.answered_by(state, page, user, organization.id)
    }

    fn is_from(&self, user: &User, organization: &Organization) -> bool {
        self.asked.is_from(user, organization.id)
    }

    /// Finishes with the `code` the service sent `user` back with. `Err` says why nothing was
    /// connected.
    pub async fn exchange(
        &self,
        user: &User,
        organization: &Organization,
        code: &str,
    ) -> laravel::Result<Result<Finished, String>> {
        let tokens = self
            .service
            .exchange(&self.client_id, code, &self.verifier, &self.redirect_uri)
            .await;
        match tokens {
            Ok(tokens) => self.keep(user, organization, tokens).await,
            Err(problem) => Ok(Err(problem)),
        }
    }

    /// Asks whether `user` allowed their code yet, and finishes if they did.
    pub async fn ask(
        &self,
        user: &User,
        organization: &Organization,
    ) -> laravel::Result<Result<Option<Finished>, String>> {
        let Some(device_code) = &self.device_code else {
            return Ok(Ok(None));
        };
        Ok(match self.service.allowed(&self.client_id, device_code).await {
            Ok(Some(tokens)) => self.keep(user, organization, tokens).await?.map(Some),
            Ok(None) => Ok(None),
            Err(problem) => Err(problem),
        })
    }

    /// Connects the place the sign-in is for, or leaves a question which one that is.
    async fn keep(
        &self,
        user: &User,
        organization: &Organization,
        tokens: Tokens,
    ) -> laravel::Result<Result<Finished, String>> {
        let choices = match self.choices(&tokens.access).await {
            Ok(choices) => choices,
            Err(problem) => return Ok(Err(problem)),
        };
        if choices.is_empty() {
            let connected = self.connect(user, organization, &tokens, None).await?;
            return Ok(connected.map(Finished::Connected));
        }
        let now = self.connected_to(organization).await?;
        let renewed = now.iter().find(|there| Some(there.connection) == self.integration_id);
        let meant = match (&self.named, renewed, now.first()) {
            (Some(named), ..) => Meant::This(named),
            // Another account of a code host joins those that are connected, and moves none.
            (None, renewed, _) if self.provider().is_code_host() => {
                renewed.map_or(Meant::Unsaid, |there| Meant::This(&there.place))
            }
            (None, _, Some(there)) if there.works => Meant::InUse(&there.place),
            (None, _, Some(there)) => Meant::This(&there.place),
            (None, _, None) => Meant::Unsaid,
        };
        if let Some(place) = meant_among(&choices, meant) {
            let connected = self.connect(user, organization, &tokens, Some(place)).await?;
            return Ok(connected.map(Finished::Connected));
        }
        let reaches = |place: &str| choices.iter().any(|choice| choice.id == place);
        let missing = match meant {
            Meant::This(place) | Meant::InUse(place) if !reaches(place) => Some(host(place).to_string()),
            _ => None,
        };
        // To choose another one would be no renewal.
        if let (Some(missing), true, Some(_)) = (&missing, self.provider().is_code_host(), renewed) {
            let service = self.provider().label();
            return Ok(Err(format!(
                "Nothing changed. This account isn't in {missing}. Log in to {service} with the one that is, then \
                 connect it again."
            )));
        }
        let in_use = now
            .into_iter()
            .filter(|there| there.works && reaches(&there.place))
            .map(|there| there.place)
            .collect();
        let question = Question {
            attempt: self.clone(),
            tokens,
            choices,
            missing,
            in_use,
        };
        unfinished::keep(QUESTION, user, &question).await?;
        Ok(Ok(Finished::Asks))
    }

    /// The places the sign-in reaches: at least one at a service that can have several behind
    /// it, and none at the others. `Err` says why Tollgate doesn't know them.
    async fn choices(&self, access: &str) -> Result<Vec<Choice>, String> {
        let provider = self.provider();
        let (listed, none, unanswered) = match provider {
            Provider::Jira => (
                jira::sites(access).await.map(|sites| {
                    let choice = |site: String| Choice {
                        name: host(&site).to_string(),
                        id: site,
                    };
                    sites.into_iter().map(choice).collect::<Vec<_>>()
                }),
                "Atlassian shows Tollgate no Jira for this account. Sign in there with the one that has your Jira.",
                "Atlassian didn't say which Jira you use. Connect it again in a moment.",
            ),
            Provider::Sentry => {
                let settings = json!({ "url": self.service.url });
                let connection = Connection::allowed(provider, &settings, access.to_string());
                (
                    sentry::organizations(&connection).await.map(|organizations| {
                        // Others wrote the name. One that hides something isn't shown.
                        let choice = |(slug, name): (String, String)| Choice {
                            name: match name.trim() {
                                "" => slug.clone(),
                                name if ticket::inspect(name).has_hidden() => slug.clone(),
                                name => name.to_string(),
                            },
                            id: slug,
                        };
                        organizations.into_iter().map(choice).collect()
                    }),
                    "Sentry shows Tollgate no organization for this account. Sign in there with the one that is in \
                     yours.",
                    "Sentry didn't say which organizations you are in. Connect it again in a moment.",
                )
            }
            Provider::Bitbucket => {
                let connection = Connection::allowed(provider, &Value::Null, access.to_string());
                let choice = |slug: String| Choice {
                    name: slug.clone(),
                    id: slug,
                };
                (
                    browse::workspaces(&connection)
                        .await
                        .map(|workspaces| workspaces.into_iter().map(choice).collect()),
                    "Bitbucket shows Tollgate no workspace for this account. Sign in there with the one that is in \
                     yours.",
                    "Bitbucket didn't say which workspaces you are in. Connect it again in a moment.",
                )
            }
            _ => return Ok(Vec::new()),
        };
        match listed {
            Ok(choices) if choices.is_empty() => Err(none.to_string()),
            Ok(choices) => Ok(choices),
            Err(Refusal::Unanswered) => Err(unanswered.to_string()),
            Err(Refusal::NotAllowed | Refusal::Refused(_)) => Err(kept_out(provider)),
        }
    }

    /// The places the service is connected to now: at most one, but at a code host. One that
    /// stopped on another server says nothing about this one, and is left out.
    async fn connected_to(&self, organization: &Organization) -> laravel::Result<Vec<There>> {
        let provider = self.provider();
        let connected = accounts::of_organization(organization.id).await?;
        let place_of = |there: &Integration, works: bool| {
            let server = there.server();
            if provider == Provider::Jira {
                return Some(jira::site_of(&server).unwrap_or(server));
            }
            let here = server == accounts::server_in(provider, &json!({ "url": self.service.url }));
            match there.settings["organization"].as_str() {
                Some(slug) if here => Some(slug.to_string()),
                // No place this sign-in reaches is that one.
                Some(slug) if works => Some(format!("{slug} on {}", host(&server))),
                _ => None,
            }
        };
        Ok(connected
            .iter()
            .filter(|there| there.provider == provider)
            .filter_map(|there| {
                let works = there.settings["problem"].is_null();
                Some(There {
                    connection: there.id,
                    place: place_of(there, works)?,
                    works,
                })
            })
            .collect())
    }

    /// Stores the sign-in for `place`, once the service itself says what it reaches there.
    /// Returns what to tell the person.
    async fn connect(
        &self,
        user: &User,
        organization: &Organization,
        tokens: &Tokens,
        place: Option<&str>,
    ) -> laravel::Result<Result<String, String>> {
        let provider = self.provider();
        let mut settings = json!({
            "url": self.service.url,
            "client_id": self.client_id,
            "redirect_uri": self.redirect_uri,
            "token_url": self.service.renewed_at(&self.client_id),
            "signed_in": true,
        });
        match provider {
            Provider::Jira => {
                settings["url"] = json!(place);
            }
            Provider::Sentry | Provider::Bitbucket => settings["organization"] = json!(place),
            Provider::Pagerduty => settings["url"] = json!(pagerduty::region(&tokens.meant_for)),
            _ => {}
        }
        let connection = Connection::allowed(provider, &settings, tokens.access.clone());
        match reach::ask(&connection).await {
            Ok(reach) => note(&mut settings, &reach),
            Err(problem) if problem.about == About::Token => return Ok(Err(kept_out(provider))),
            Err(problem) => return Ok(Err(problem.says)),
        }
        made(&mut settings);
        let new = Answered {
            provider,
            settings,
            token: tokens.to_secret()?,
        };
        let place = self
            .integration_id
            .map_or(Place::Account, |id| Place::Of { id, any_account: false });
        Ok(keep(organization, user, new, place)
            .await?
            .map(|kept| kept.says())
            .map_err(|refused| refused.says()))
    }
}

impl Question {
    /// The one `user` hasn't answered yet, and the organization it is about.
    pub async fn open(user: &User) -> laravel::Result<Option<(Question, Organization)>> {
        let Some(question) = unfinished::find::<Question>(QUESTION, user).await? else {
            return Ok(None);
        };
        let organization = Organization::find(question.attempt.organization_id()).await?;
        Ok(organization
            .filter(|organization| question.attempt.is_from(user, organization))
            .map(|organization| (question, organization)))
    }

    /// Closes the one `user` was asked last.
    pub async fn forget(user: &User) -> laravel::Result<()> {
        unfinished::forget(QUESTION, user).await
    }

    /// What the page shows of it.
    pub fn shown(&self) -> Value {
        json!({
            "organization_id": self.attempt.organization_id(),
            "provider": self.attempt.provider(),
            "choices": self.choices,
            "missing": self.missing,
            "in_use": self.in_use,
        })
    }

    /// Connects the place that `user` chose.
    pub async fn answer(
        &self,
        user: &User,
        organization: &Organization,
        choice: &str,
    ) -> laravel::Result<Result<String, String>> {
        let Some(place) = meant_among(&self.choices, Meant::This(choice)) else {
            return Ok(Err("Choose one of those you see here.".to_string()));
        };
        self.attempt
            .connect(user, organization, &self.tokens, Some(place))
            .await
    }
}

/// The one of `choices` a sign-in is used for, as the trust core decides.
fn meant_among<'a>(choices: &'a [Choice], meant: Meant) -> Option<&'a str> {
    let reached: Vec<&str> = choices.iter().map(|choice| choice.id.as_str()).collect();
    connect::place(&reached, meant)
}

/// The name of the server at `address`, or anything else as it is.
fn host(address: &str) -> &str {
    address.trim_start_matches("https://")
}

/// What to tell someone whom `provider` signed in and then didn't let Tollgate work for.
fn kept_out(provider: Provider) -> String {
    let check = match provider {
        Provider::Jira => {
            "Allow everything Atlassian's page asks for. If that doesn't help, someone switched off its server for AI \
             tools (Rovo MCP) in your company's Atlassian settings. Then use a token, under Another way."
        }
        Provider::Datadog => "Check that your account may see monitors.",
        _ => "Check that your account may, and that the app was given the permissions.",
    };
    format!(
        "{} signed you in, but doesn't let Tollgate do what it needs. {check}",
        provider.label()
    )
}
