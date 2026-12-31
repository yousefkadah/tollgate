//! A tracker that an organization built itself, such as the tickets in its own CRM, asked through
//! the server that system keeps for AI tools ([`mcp`]) or through its API ([`open_api`]).
//!
//! No two such systems call things the same. Which tools may be called, or what may be asked of
//! the API, the trust core decides by names and inputs ([`tracker::lists`]): some that only read,
//! and nothing else. Their answers are looked through for what a task has anywhere: an ID, a
//! title, a text, and whether it is done. What isn't there is said, and never taken for an empty
//! task: what a task hides, or that it is another one, must not get lost.

use std::borrow::Cow;
use std::path::Path;

use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tollgate_core::connect;
use tollgate_core::ticket;
use tollgate_core::tracker::{self, Input, Tool};

use super::mcp::{self, NoSignIn, Refusal, Server};
use super::tickets::Ticket;
use super::{Connection, accounts, open_api, server_address, sign_in};
use crate::config::tollgate::Tollgate;
use crate::models::Provider;
use crate::support::heap;

/// The most tasks asked for at once.
const PAGE: u64 = 100;

/// The most statuses a long list is asked for.
const STATUSES: usize = 8;

/// How many pages of one list are read.
const PAGES: u64 = 5;

/// How far back whatever changed is still looked for in a list that is longer than that.
const NEW_DAYS: i64 = 30;

/// How deep in an answer the tasks may be packed.
const DEPTH: usize = 3;

/// A list of tasks the system has, and how Tollgate reads it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    /// What is on it, such as `desk-tickets`.
    pub name: String,
    all: Call,
    /// How many it gives at most.
    most: u64,
    /// The input that says which page, if it comes in pages.
    page: Option<String>,
    /// The input that leaves out what hasn't changed since a moment.
    since: Option<String>,
    /// The input that narrows it to one status, and those of tasks that aren't done.
    open: Option<(String, Vec<String>)>,
    one: Call,
    /// The input that says which one, and whether that is a number.
    id: String,
    numbered: bool,
}

/// A tool and what it is always given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Call {
    /// Its name, or where it is in an API.
    tool: String,
    given: Map<String, Value>,
}

/// Something a system offers: a tool of its server for AI tools, or a request its API takes.
pub struct Offer {
    /// What it is called, which says what it is about.
    pub name: String,
    pub only_reads: bool,
    /// What it takes, and what the system says about each.
    pub takes: Map<String, Value>,
    /// What of that it does nothing without.
    pub needs: Vec<String>,
    /// What it is asked by: a tool's name, or an address.
    pub at: String,
    /// What a person has to allow for it, where that is known.
    pub permissions: Vec<String>,
}

impl Offer {
    fn of(tool: &Value) -> Option<Offer> {
        let name = tool["name"].as_str()?.to_string();
        let (says, inputs) = (&tool["annotations"], &tool["inputSchema"]);
        Some(Offer {
            only_reads: says["readOnlyHint"] == true && says["destructiveHint"] != true,
            takes: inputs["properties"].as_object().cloned().unwrap_or_default(),
            needs: texts(&inputs["required"]).into_iter().map(String::from).collect(),
            at: name.clone(),
            permissions: Vec::new(),
            name,
        })
    }
}

/// How a system is asked by someone who signed in there.
enum Door<'a> {
    Tools(Server<'a>),
    Api { own: &'a str, token: &'a str },
}

impl<'a> Door<'a> {
    async fn open(connection: &'a Connection, api: bool) -> Result<Door<'a>, Refusal> {
        let (own, token) = (connection.web_url.as_str(), connection.secret());
        Ok(match api {
            true => Door::Api { own, token },
            false => Door::Tools(Server::open(own, token).await?),
        })
    }

    async fn ask(&self, call: &Call, more: &Map<String, Value>) -> Result<Value, Refusal> {
        let mut given = call.given.clone();
        given.extend(more.clone());
        match self {
            Door::Tools(server) => server.run(&call.tool, Value::Object(given)).await,
            Door::Api { own, token } => open_api::read(own, token, &call.tool, given).await,
        }
    }
}

/// A task as a list shows it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Task {
    /// Such as `desk-tickets#12`.
    pub reference: String,
    pub title: String,
    pub status: Option<String>,
    pub priority: Option<String>,
    pub assignee: Option<String>,
    /// Whether anybody has it, if the system says so. It may give no name.
    pub taken: Option<bool>,
    pub project: Option<String>,
    pub due: Option<String>,
    /// When it was last changed, for putting them in order.
    #[serde(skip)]
    changed: Option<String>,
}

/// The system as whoever runs this Tollgate introduced it, so that people connect it like any
/// service and nobody types an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Known {
    /// What people call it.
    pub name: String,
    pub address: String,
    /// The file with its logo.
    pub logo: Option<String>,
}

/// The kinds of pictures a logo may be. Another file isn't sent to anyone.
const PICTURES: [&str; 5] = ["svg", "png", "jpg", "jpeg", "webp"];

/// The system this Tollgate's settings name, if they say what it is called and where it is.
pub fn known() -> Option<Known> {
    let config = laravel::config();
    let settings = config.section::<Tollgate>();
    let is_picture = |path: &&String| {
        let kind = Path::new(path).extension().and_then(|kind| kind.to_str());
        kind.is_some_and(|kind| PICTURES.contains(&kind.to_ascii_lowercase().as_str()))
    };
    Some(Known {
        name: ticket::headline(settings.system_name.as_deref()?, 40)?,
        address: address(settings.system_url.as_deref()?)?,
        logo: settings.system_logo.as_ref().filter(is_picture).cloned(),
    })
}

/// Where the system is that someone wants to connect: the one that is known, or else what they
/// `typed`.
pub fn meant(typed: Option<&str>) -> Option<String> {
    known().map(|known| known.address).or_else(|| address(typed?))
}

/// The address `typed` names, in one spelling: a server, and perhaps a path on it.
pub fn address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let rest = match typed.split_once("://") {
        Some(("https", rest)) => rest,
        Some(_) => return None,
        None => typed,
    };
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let server = server_address(&format!("https://{host}")).filter(|_| host.contains('.'))?;
    let path = path.trim_end_matches('/');
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-._~/".contains(&b);
    path.bytes().all(plain).then(|| match path {
        "" => server,
        path => format!("{server}/{path}"),
    })
}

/// The name people know the system at `address` by: the one it was given, or its server's.
pub fn name(address: &str) -> String {
    match known().filter(|known| known.address == address) {
        Some(known) => known.name,
        None => host(address).to_string(),
    }
}

fn host(address: &str) -> &str {
    let rest = address.trim_start_matches("https://");
    rest.split('/').next().unwrap_or(rest)
}

/// Asks the system at `address` where people sign in. `Err` says why nobody can.
pub async fn sign_in(address: &str) -> Result<mcp::SignIn, String> {
    let found = match open_api::at(address).await {
        Ok(Some(api)) => match api.sign_in() {
            Ok(there) => {
                let offers = api.offers();
                let lists = offered(&offers);
                if lists.is_empty() {
                    return Err(no_tasks(&name(address)));
                }
                Ok(mcp::SignIn {
                    scope: permissions(&offers, &lists),
                    ..there
                })
            }
            Err(why) => Err(why),
        },
        _ => mcp::sign_in(address, |there: &str| connect::is_on(there, address)).await,
    };
    found.map_err(|why| match why {
        NoSignIn::Unsaid => "Nothing at that address says how to sign in. Check it with whoever runs the system, or \
                             use a key instead."
            .to_string(),
        NoSignIn::Elsewhere => format!(
            "{} wants people to sign in on another server, which Tollgate doesn't follow. Use a key instead.",
            name(address)
        ),
        NoSignIn::Closed => format!(
            "{} takes in only programs it knows already. Use a key instead.",
            name(address)
        ),
    })
}

/// What a person has to allow so that `lists` can be read, and nothing beyond that.
fn permissions(offers: &[Offer], lists: &[List]) -> String {
    let used = |offer: &&Offer| {
        lists
            .iter()
            .any(|list| [&list.all, &list.one].iter().any(|call| call.tool == offer.at))
    };
    let mut names: Vec<&str> = Vec::new();
    for name in offers.iter().filter(used).flat_map(|offer| &offer.permissions) {
        if !names.contains(&name.as_str()) {
            names.push(name);
        }
    }
    names.join(" ")
}

/// Why the system `called` that isn't connected, although it answers.
pub fn no_tasks(called: &str) -> String {
    format!(
        "{called} answers, but shows Tollgate no tasks. It has to offer a list of them and a way to read a single \
         one, and both have to say that they only read."
    )
}

/// Whether the connection with these `settings` asks an API, and no server for AI tools.
pub fn has_an_api(settings: &Value) -> bool {
    let lists: Vec<List> = serde_json::from_value(settings["lists"].clone()).unwrap_or_default();
    lists.first().is_some_and(List::is_in_an_api)
}

/// The lists of tasks the person who connected the system can read there. Each is asked for once:
/// a tool that is offered may still refuse this person, or answer what nobody can read.
pub async fn lists(connection: &Connection) -> Result<Vec<List>, Refusal> {
    let api = open_api::at(&connection.web_url).await?;
    let door = Door::open(connection, api.is_some()).await?;
    let offers = match (&api, &door) {
        (Some(api), _) => api.offers(),
        (None, Door::Tools(server)) => server.tools().await?.iter().filter_map(Offer::of).collect(),
        (None, Door::Api { .. }) => Vec::new(),
    };
    let (mut works, mut said_no) = (Vec::new(), None);
    for list in offered(&offers) {
        match door.ask(&list.all, &Map::new()).await {
            Ok(said) if list.read(&said).is_some() => works.push(list),
            Err(no @ (Refusal::NotAllowed | Refusal::Refused(Some(403)))) => said_no = Some(no),
            Ok(_) | Err(Refusal::Refused(_)) => {}
            Err(Refusal::Unanswered) => return Err(Refusal::Unanswered),
        }
    }
    match said_no {
        Some(no) if works.is_empty() => Err(no),
        _ => Ok(works),
    }
}

/// What `lists` hold, for people: `desk tickets and desk tasks`.
pub fn named(lists: &[List]) -> String {
    let names: Vec<String> = lists.iter().map(|list| list.name.replace('-', " ")).collect();
    accounts::together(&names)
}

/// The lists the trust core finds among what a system `offers`.
fn offered(offers: &[Offer]) -> Vec<List> {
    let described: Vec<Tool> = offers
        .iter()
        .map(|offer| Tool {
            name: &offer.name,
            only_reads: offer.only_reads,
            inputs: offer
                .takes
                .iter()
                .map(|(name, takes)| Input {
                    name,
                    required: offer.needs.contains(name),
                    choices: texts(&takes["enum"]),
                })
                .collect(),
        })
        .collect();
    let named = |name: &str| offers.iter().find(|offer| offer.only_reads && offer.name == name);
    let takes = |tool: &str, input: &str| {
        let offer = named(tool);
        offer
            .and_then(|offer| offer.takes.get(input))
            .cloned()
            .unwrap_or_default()
    };
    let call = |call: &tracker::Call| Call {
        tool: named(call.tool).map_or(call.tool, |offer| &offer.at).to_string(),
        given: call
            .action
            .map(|(input, does)| (input.to_string(), json!(does)))
            .into_iter()
            .collect(),
    };
    tracker::lists(&described)
        .into_iter()
        .map(|list| {
            let mut all = call(&list.all);
            let mut most = PAGE;
            if let Some(input) = list.at_most {
                most = takes(list.all.tool, input)["maximum"]
                    .as_u64()
                    .map_or(PAGE, |most| most.min(PAGE));
                all.given.insert(input.to_string(), json!(most));
            }
            let open = list.status.map(|(input, statuses)| {
                let open = statuses
                    .into_iter()
                    .filter(|status| !is_done(status) && !["all", "any"].contains(status));
                (input.to_string(), open.take(STATUSES).map(String::from).collect())
            });
            let kind = &takes(list.one.tool, list.id)["type"];
            List {
                name: list.name,
                all,
                most,
                page: list.page.map(String::from),
                since: list.since.map(String::from),
                open,
                one: call(&list.one),
                id: list.id.to_string(),
                numbered: kind == "integer" || kind == "number" || texts(kind).contains(&"integer"),
            }
        })
        .collect()
}

fn texts(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .map(|values| values.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

/// The tasks on the list called `name` that aren't done, and whether there may be more.
pub async fn open(connection: &Connection, name: &str) -> laravel::Result<(Vec<Task>, bool)> {
    let list = connection
        .lists
        .iter()
        .find(|list| list.name == name)
        .ok_or_else(|| laravel::abort_with(404, format!("{} has no such list.", called())))?;
    let (listed, more) = heap(async || list.everything_open(connection).await)
        .await
        .map_err(|refusal| said_no(refusal, &format!("{} doesn't show that list.", called())))?
        .ok_or_else(unreadable)?;
    let open = listed.into_iter().filter(|(_, done)| !done);
    let mut open: Vec<Task> = open.map(|(task, _)| task).collect();
    // An API lists for programs, often the oldest change first. People look for what is new.
    if list.is_in_an_api() {
        open.sort_by(|a, b| b.changed.cmp(&a.changed));
    }
    Ok((open, more))
}

/// The task `reference` names, such as `desk-tickets#12`.
pub async fn task(connection: &Connection, reference: &str) -> laravel::Result<Ticket> {
    let asked = reference.split_once('#').and_then(|(name, id)| {
        let list = connection.lists.iter().find(|list| list.name == name)?;
        let id_given = match list.numbered {
            true => json!(id.parse::<u64>().ok()?),
            false => json!(id),
        };
        is_id(id).then_some((list, id, id_given))
    });
    let Some((list, id, id_given)) = asked else {
        let example = connection.lists.first().map_or("tickets", |list| &list.name);
        return Err(laravel::abort_with(
            422,
            format!(
                "`{reference}` isn't a task in {}. Pick one from the list, or write it like {example}#12.",
                Provider::OwnSystem.within()
            ),
        ));
    };
    let which = Map::from_iter([(list.id.clone(), id_given)]);
    let asked = async || {
        let door = Door::open(connection, list.is_in_an_api()).await?;
        door.ask(&list.one, &which).await
    };
    let said = heap(asked).await.map_err(|refusal| {
        said_no(
            refusal,
            &format!("{} has no {reference}, or doesn't show it.", called()),
        )
    })?;
    let task = list.find(&said, DEPTH).ok_or_else(unreadable)?;
    // Another one than was asked for is no answer.
    if list.id_of(task).is_some_and(|there| there != id) {
        return Err(unreadable());
    }
    let title = text(task, &TITLE).ok_or_else(unreadable)?;
    let body = TEXT.iter().find_map(|key| task.get(key)).ok_or_else(|| {
        laravel::abort_with(
            422,
            format!(
                "{} left out the text of {reference}, so an agent would get only its title. Open it there, and \
                 describe the task yourself.",
                called()
            ),
        )
    })?;
    let body = match body {
        Value::String(body) => body.trim().to_string(),
        Value::Null => String::new(),
        _ => return Err(unreadable()),
    };
    let steps = checklist(task);
    let body = match (body.as_str(), steps.as_str()) {
        (body, "") => body.to_string(),
        ("", steps) => steps.to_string(),
        (body, steps) => format!("{body}\n\n{steps}"),
    };
    Ok(Ticket {
        provider: Provider::OwnSystem,
        reference: reference.to_string(),
        url: address_of(task).unwrap_or_else(|| format!("https://{}", host(&connection.web_url))),
        title: title.to_string(),
        body,
        author: AUTHOR.iter().find_map(|key| shown(&task[key])),
        internal_id: None,
    })
}

fn said_no(refusal: Refusal, refused: &str) -> laravel::Error {
    match refusal {
        Refusal::NotAllowed => laravel::abort_with(422, sign_in::ended(Provider::OwnSystem)),
        Refusal::Refused(_) => laravel::abort_with(422, refused.to_string()),
        Refusal::Unanswered => laravel::abort_with(503, format!("{} didn't answer. Try again in a moment.", called())),
    }
}

fn unreadable() -> laravel::Error {
    laravel::abort_with(
        422,
        format!(
            "Tollgate can't read what {} answers. Connect it again on the Integrations page.",
            Provider::OwnSystem.within()
        ),
    )
}

/// What the system is called at the start of a sentence.
fn called() -> Cow<'static, str> {
    Provider::OwnSystem.label()
}

const TITLE: [&str; 4] = ["title", "name", "summary", "subject"];
const TEXT: [&str; 5] = ["description", "body", "content", "text", "details"];
const ID: [&str; 4] = ["id", "key", "number", "uuid"];
const AUTHOR: [&str; 7] = [
    "created_by_name",
    "author_name",
    "created_by",
    "author",
    "reporter",
    "creator",
    "requester",
];
const ASSIGNEE: [&str; 6] = [
    "assignee_name",
    "assigned_to_name",
    "assignee",
    "assigned_to",
    "assign_to",
    "owner",
];
const ADDRESS: [&str; 5] = ["url", "web_url", "html_url", "link", "permalink"];
/// What says that a task is done, as a yes or a time.
const DONE: [&str; 9] = [
    "done",
    "completed",
    "closed",
    "is_done",
    "is_completed",
    "is_closed",
    "completed_at",
    "closed_at",
    "done_at",
];
/// The words for that, where a status says it.
const DONE_WORDS: [&str; 14] = [
    "done",
    "completed",
    "complete",
    "closed",
    "resolved",
    "finished",
    "cancelled",
    "canceled",
    "archived",
    "rejected",
    "declined",
    "deleted",
    "duplicate",
    "wont fix",
];

/// Tasks as a list has them, and whether each is done.
type Listed = Vec<(Task, bool)>;

impl List {
    fn is_in_an_api(&self) -> bool {
        self.all.tool.starts_with("https://")
    }

    /// The tasks on the list, whether each is done, and whether there may be more. Those that
    /// are done could fill a long list, so then it is asked for the others one status at a time.
    /// `None` if the answer holds something else.
    async fn everything_open(&self, connection: &Connection) -> Result<Option<(Listed, bool)>, Refusal> {
        let door = Door::open(connection, self.is_in_an_api()).await?;
        let Some((listed, more)) = self.read(&door.ask(&self.all, &Map::new()).await?) else {
            return Ok(None);
        };
        if !more || (self.open.is_none() && self.page.is_none()) {
            return Ok(Some((listed, more)));
        }
        let narrowed: Vec<Map<String, Value>> = match &self.open {
            Some((input, statuses)) => {
                let only = |status| Map::from_iter([(input.clone(), json!(status))]);
                statuses.iter().map(only).collect()
            }
            None => vec![Map::new()],
        };
        let (mut open, mut more) = (Vec::new(), false);
        for mut given in narrowed {
            let Some(left) = self.pages(&door, &given, &mut open).await? else {
                return Ok(None);
            };
            // It may begin with what nobody touched for years, so what is new is asked for too.
            if let Some(since) = self.since.as_ref().filter(|_| left) {
                let then = laravel::now() - (NEW_DAYS * 24).hours();
                given.insert(since.clone(), json!(then.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()));
                if self.pages(&door, &given, &mut open).await?.is_none() {
                    return Ok(None);
                }
            }
            more |= left;
        }
        Ok(Some((open, more)))
    }

    /// Adds the first pages of what the list has for `given` to `open`, and says whether there
    /// may be more.
    async fn pages(
        &self,
        door: &Door<'_>,
        given: &Map<String, Value>,
        open: &mut Listed,
    ) -> Result<Option<bool>, Refusal> {
        for page in 1..=PAGES {
            let mut given = given.clone();
            if let Some(input) = self.page.as_ref().filter(|_| page > 1) {
                given.insert(input.clone(), json!(page));
            }
            let Some((listed, more)) = self.read(&door.ask(&self.all, &given).await?) else {
                return Ok(None);
            };
            // One could have moved on in between.
            let known = open.len();
            for (task, done) in listed {
                if !open.iter().any(|(other, _)| other.reference == task.reference) {
                    open.push((task, done));
                }
            }
            if !more {
                return Ok(Some(false));
            }
            // There are no pages, or it gives the same one again.
            if self.page.is_none() || open.len() == known {
                break;
            }
        }
        Ok(Some(true))
    }

    /// The tasks in an answer, and whether it is so long that there may be more. `None` if it
    /// holds something else.
    fn read(&self, said: &Value) -> Option<(Listed, bool)> {
        let listed = self.listed(said, DEPTH)?;
        let tasks: Listed = listed.iter().filter_map(|task| self.task(task)).collect();
        (listed.is_empty() || !tasks.is_empty()).then_some((tasks, listed.len() as u64 >= self.most))
    }

    fn task(&self, task: &Value) -> Option<(Task, bool)> {
        let status = status(task);
        let done = DONE.iter().any(|key| match &task[key] {
            Value::Bool(done) => *done,
            Value::String(at) => key.ends_with("_at") && !at.is_empty(),
            _ => false,
        }) || status.as_deref().is_some_and(is_done);
        let project = shown(&task["project"]).or_else(|| shown(&task["project_name"]));
        let due = ["due_date", "due_at", "due", "deadline"]
            .iter()
            .find_map(|key| shown(&task[key]));
        let task = Task {
            reference: format!("{}#{}", self.name, self.id_of(task)?),
            title: ticket::headline(text(task, &TITLE)?, 200)?,
            status,
            priority: shown(&task["priority"]),
            assignee: ASSIGNEE.iter().find_map(|key| shown(&task[key])),
            taken: taken(task),
            project,
            // The day is enough.
            due: due.map(|due| due.chars().take(10).collect()),
            changed: ["updated_at", "updatedAt", "modified_at", "changed_at"]
                .iter()
                .find_map(|key| shown(&task[key])),
        };
        Some((task, done))
    }

    /// The word for many of them, such as `tickets`.
    fn many(&self) -> &str {
        self.name.rsplit('-').next().unwrap_or(&self.name)
    }

    /// The list in an answer, which may be packed into something.
    fn listed<'a>(&self, said: &'a Value, depth: usize) -> Option<&'a Vec<Value>> {
        if let Some(listed) = said.as_array() {
            return Some(listed);
        }
        let packed = [
            self.many(),
            "data",
            "items",
            "results",
            "records",
            "rows",
            "nodes",
            "list",
        ];
        packed
            .iter()
            .filter(|_| depth > 0)
            .find_map(|key| self.listed(said.get(key)?, depth - 1))
    }

    /// The one task in an answer, which may be packed into something, or alone on a list.
    fn find<'a>(&self, said: &'a Value, depth: usize) -> Option<&'a Value> {
        if let Some([only]) = said.as_array().map(Vec::as_slice) {
            return self.find(only, 0);
        }
        if text(said, &TITLE).is_some()
            && (self.id_of(said).is_some() || TEXT.iter().any(|key| said.get(key).is_some()))
        {
            return Some(said);
        }
        let one = self.many().trim_end_matches('s');
        let packed = [one, self.many(), "data", "item", "result", "record"];
        packed
            .iter()
            .filter(|_| depth > 0)
            .find_map(|key| self.find(said.get(key)?, depth - 1))
    }

    /// What the system knows a task by.
    fn id_of(&self, task: &Value) -> Option<String> {
        let input = self.id.as_str();
        // `issue_number` asks for what the issue itself calls its number.
        let short = input.rsplit('_').next().unwrap_or(input);
        let id = |key: &str| match &task[key] {
            Value::Number(id) => Some(id.to_string()),
            Value::String(id) => Some(id.clone()),
            _ => None,
        };
        [input, short].into_iter().chain(ID).find_map(id).filter(|id| is_id(id))
    }
}

/// Whether `text` could be a task's ID. A reference with anything else could be read two ways.
fn is_id(text: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.:".contains(&b);
    (1..=100).contains(&text.len()) && text.bytes().all(plain) && text.bytes().any(|b| b != b'.')
}

fn text<'a>(task: &'a Value, keys: &[&str]) -> Option<&'a str> {
    let mut found = keys.iter().filter_map(|key| task[key].as_str());
    found.find(|text| !text.trim().is_empty())
}

/// A short text for people, or the name of what is there. Others wrote it, so what it hides goes.
fn shown(value: &Value) -> Option<String> {
    let names = [
        "name",
        "display_name",
        "displayName",
        "title",
        "label",
        "username",
        "login",
    ];
    let said = value.as_str().or_else(|| text(value, &names))?;
    ticket::headline(said, 80)
}

/// Whether anybody has the task, if it says anything about that. An ID says it without a name.
fn taken(task: &Value) -> Option<bool> {
    let mut said = task.as_object()?.iter().filter(|(key, _)| {
        let key = key.replace('_', "").to_ascii_lowercase();
        ["assignee", "assignedto", "assignto"]
            .iter()
            .any(|about| key.starts_with(about))
    });
    let nobody = |value: &Value| match value {
        Value::Null | Value::Bool(false) => true,
        Value::Number(count) => count.as_u64() == Some(0),
        Value::String(who) => who.trim().is_empty(),
        Value::Array(all) => all.is_empty(),
        _ => false,
    };
    let (_, first) = said.next()?;
    Some(!nobody(first) || said.any(|(_, value)| !nobody(value)))
}

/// How far a task is, in words.
fn status(task: &Value) -> Option<String> {
    let named = |key: &str| ["status", "state"].contains(&key) || key.ends_with("_status") || key.ends_with("_state");
    let own = ["status", "state"].iter().find_map(|key| shown(&task[key]));
    let said = own.or_else(|| {
        let fields = task.as_object()?;
        fields
            .iter()
            .filter(|(key, _)| named(key))
            .find_map(|(_, value)| shown(value))
    })?;
    Some(said.replace('_', " "))
}

/// Whether a status such as `Won't fix` or `completed` says that nothing is left to do.
fn is_done(status: &str) -> bool {
    let said = status.to_lowercase().replace('\'', "").replace(['_', '-'], " ");
    DONE_WORDS.contains(&said.trim())
}

/// Where people see the task, if the system says so.
fn address_of(task: &Value) -> Option<String> {
    let plain = |url: &&str| url.starts_with("https://") && url.bytes().all(|b| b.is_ascii_graphic());
    let address = ADDRESS.iter().filter_map(|key| task[key].as_str()).find(plain)?;
    Some(address.to_string())
}

/// The steps someone wrote down for a task, as a checklist in Markdown.
fn checklist(task: &Value) -> String {
    let steps = ["checklist", "checklist_items", "acceptance_criteria", "steps"]
        .iter()
        .find_map(|key| task[key].as_array().or_else(|| task[key]["items"].as_array()));
    let steps: Vec<String> = steps
        .into_iter()
        .flatten()
        .filter_map(|step| {
            let says = step
                .as_str()
                .or_else(|| text(step, &["title", "name", "text", "label"]))?;
            let done = ["done", "completed", "is_completed", "is_done", "checked"]
                .iter()
                .any(|key| step[key] == true);
            // One line each, or a step could look like several.
            let line = says.split_whitespace().collect::<Vec<_>>().join(" ");
            Some(format!("- [{}] {line}", if done { "x" } else { " " }))
        })
        .collect();
    match steps.is_empty() {
        true => String::new(),
        false => format!("Checklist\n\n{}", steps.join("\n")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(id: &str) -> List {
        let call = |tool: &str| Call {
            tool: tool.to_string(),
            given: Map::new(),
        };
        List {
            name: "stories".to_string(),
            all: call("list_stories"),
            most: PAGE,
            page: None,
            since: None,
            open: None,
            one: call("get_story"),
            id: id.to_string(),
            numbered: false,
        }
    }

    #[test]
    fn an_address_is_kept_in_one_spelling() {
        for (typed, kept) in [
            ("crm.example.com/mcp", "https://crm.example.com/mcp"),
            (
                " https://CRM.example.com/mcp/Desk/ ",
                "https://crm.example.com/mcp/Desk",
            ),
            ("https://crm.example.com:8443", "https://crm.example.com:8443"),
        ] {
            assert_eq!(address(typed).as_deref(), Some(kept));
        }
        for wrong in [
            "",
            "crm",
            "http://crm.example.com",
            "https://user@crm.example.com/mcp",
            "https://crm.example.com/mcp?key=1",
            "https://crm.example.com/mcp#top",
            "https://crm.example.com/%2e%2e",
            "https://crm.example.com\\@evil.test",
        ] {
            assert_eq!(address(wrong), None, "{wrong}");
        }
        assert_eq!(host("https://crm.example.com:8443/mcp"), "crm.example.com:8443");
    }

    #[test]
    fn tasks_are_found_however_they_are_packed() {
        let story = json!({ "id": "a-1", "title": "Pay by card" });
        for said in [
            json!([story]),
            json!({ "stories": [story] }),
            json!({ "data": { "data": [story], "total": 1 } }),
            json!({ "result": 1, "items": [story, { "note": "no task" }] }),
        ] {
            let (read, more) = list("story_id").read(&said).unwrap();
            assert_eq!(read.len(), 1, "{said}");
            assert_eq!(read[0].0.reference, "stories#a-1");
            assert!(!more);
        }
        for other in [json!({ "message": "no" }), json!("none"), json!([{ "id": 1 }])] {
            assert_eq!(list("id").read(&other), None, "{other}");
        }
        assert_eq!(list("id").read(&json!({ "data": [] })), Some((Vec::new(), false)));
    }

    /// What was kept of a connection before there were pages still leads to its tasks.
    #[test]
    fn a_list_kept_by_an_earlier_tollgate_is_still_one() {
        let kept = json!({ "lists": [{
            "name": "stories",
            "all": { "tool": "list_stories", "given": {} },
            "most": PAGE,
            "open": null,
            "one": { "tool": "get_story", "given": {} },
            "id": "id",
            "numbered": false,
        }] });
        assert_eq!(
            serde_json::from_value::<Vec<List>>(kept["lists"].clone()).unwrap(),
            [list("id")]
        );
        assert!(!has_an_api(&kept));
    }

    #[test]
    fn a_task_is_known_by_what_its_system_asks_for() {
        let issue = json!({ "id": 9001, "number": 12, "key": "ENG-12", "title": "Pay by card" });
        for (input, id) in [
            ("issue_number", "12"),
            ("key", "ENG-12"),
            ("story_id", "9001"),
            ("story", "9001"),
        ] {
            assert_eq!(list(input).id_of(&issue).as_deref(), Some(id), "{input}");
        }
        for unclear in ["a#1", "a b", "", "..", "\u{202e}1"] {
            assert_eq!(list("id").id_of(&json!({ "id": unclear })), None, "{unclear}");
        }
    }

    #[test]
    fn what_is_done_is_known_by_its_status_or_by_a_mark() {
        let done = |more: Value| {
            let mut story = json!({ "id": 1, "title": "Pay by card" });
            story.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            list("id").task(&story).unwrap().1
        };
        for ended in [
            json!({ "status": "Done" }),
            json!({ "state": { "name": "Won't fix" } }),
            json!({ "story_status": "wont_fix" }),
            json!({ "completed": true }),
            json!({ "status": "open", "closed_at": "2026-12-01" }),
        ] {
            assert!(done(ended.clone()), "{ended}");
        }
        for open in [
            json!({}),
            json!({ "status": "in_progress" }),
            json!({ "completed": false, "closed_at": null }),
            json!({ "status": 3 }),
        ] {
            assert!(!done(open.clone()), "{open}");
        }
    }

    #[test]
    fn a_task_somebody_has_is_not_free_just_because_no_name_is_given() {
        for (said, expected) in [
            (json!({}), None),
            (json!({ "assigned_by": "Ada", "owner_id": 3 }), None),
            (json!({ "assignee": null }), Some(false)),
            (json!({ "assignee_user_ids": [] }), Some(false)),
            (json!({ "assignee_user_ids": ["12"] }), Some(true)),
            (json!({ "assignedTo": { "id": 12 } }), Some(true)),
            (json!({ "assignee_id": 12, "assignee_name": null }), Some(true)),
        ] {
            assert_eq!(taken(&said), expected, "{said}");
        }
    }

    #[test]
    fn steps_come_along_as_a_checklist() {
        let steps = json!({ "steps": ["One", { "title": "Two\nlines", "completed": true }, { "id": 3 }] });
        assert_eq!(checklist(&steps), "Checklist\n\n- [ ] One\n- [x] Two lines");
        assert_eq!(checklist(&json!({ "checklist": [] })), "");
    }
}
