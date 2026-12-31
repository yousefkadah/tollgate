//! A tracker that an organization built itself, such as the tickets in its own CRM: which of the
//! tools that system offers to AI tools, or of the requests its API takes, Tollgate may use, and
//! with what. Here both are called tools.
//!
//! Tollgate signs in there as a person, so every tool could do what that person can. And no
//! model is asked, so nothing makes sense of a tool that isn't plain. [`lists`] picks what is
//! left:
//!
//! - a tool counts only if its server says that it only reads, as an API does with the kind of
//!   request it takes;
//! - its name has to say that it is about tasks. What it says about itself beyond that is
//!   written for a model to follow, and isn't looked at;
//! - a list has to come without anything Tollgate would have to guess, such as a project's ID,
//!   and with a way to read one task in full.
//!
//! An API has each task at an address of its own. [`place`] sees to it that a task's ID leads to
//! a task, and nowhere else.

/// A tool, as its server lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tool<'a> {
    /// What it is called by.
    pub name: &'a str,
    /// Whether the server says that it only reads.
    pub only_reads: bool,
    /// What it can be given.
    pub inputs: Vec<Input<'a>>,
}

/// Something a tool can be given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input<'a> {
    /// What it is called.
    pub name: &'a str,
    /// Whether the tool does nothing without it.
    pub required: bool,
    /// The values it takes, where those are fixed.
    pub choices: Vec<&'a str>,
}

/// Which tool to call, and what to have it do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call<'a> {
    /// The tool's name.
    pub tool: &'a str,
    /// For a tool that does several things: the input that says which, and what it is given.
    pub action: Option<(&'a str, &'a str)>,
}

/// A list of tasks that Tollgate can read, and the tasks on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List<'a> {
    /// What is on it, such as `desk-tickets`. No other list of the same system is called so.
    pub name: String,
    /// Lists them.
    pub all: Call<'a>,
    /// The input that says how many at most, if there is one.
    pub at_most: Option<&'a str>,
    /// The input that says which page, counted from one, where a list comes in pages.
    pub page: Option<&'a str>,
    /// The input that leaves out what hasn't changed since a moment.
    pub since: Option<&'a str>,
    /// The input that narrows the list to one status, and the statuses it takes.
    pub status: Option<(&'a str, Vec<&'a str>)>,
    /// Reads one of them.
    pub one: Call<'a>,
    /// The input that says which one.
    pub id: &'a str,
}

/// What people call a task, one and many.
const TASKS: [(&str, &str); 6] = [
    ("ticket", "tickets"),
    ("task", "tasks"),
    ("issue", "issues"),
    ("bug", "bugs"),
    ("story", "stories"),
    ("todo", "todos"),
];

/// What a tool that lists says it does, and then one that shows a single thing.
const LISTING: [&str; 3] = ["list", "index", "all"];
const READING: [&str; 5] = ["read", "get", "show", "view", "fetch"];
/// A tool that says one of these does either.
const LOOKING: [&str; 3] = ["search", "find", "query"];

/// The input by which a tool that does several things is told which.
const ACTIONS: [&str; 4] = ["action", "operation", "method", "command"];

const AT_MOST: [&str; 6] = ["limit", "per_page", "page_size", "max_results", "first", "count"];

const SINCE: [&str; 6] = [
    "changed_since",
    "updated_since",
    "modified_since",
    "changed_after",
    "updated_after",
    "modified_after",
];

/// Words at the end of a tool's name that say nothing about what it reads.
const FILLING: [&str; 3] = ["tool", "by", "id"];

/// The lists of tasks among `tools`, in their order.
pub fn lists<'a>(tools: &[Tool<'a>]) -> Vec<List<'a>> {
    let about: Vec<(About, &Tool<'a>)> = tools
        .iter()
        .filter(|tool| tool.only_reads)
        .filter_map(|tool| Some((About::of(tool.name)?, tool)))
        .collect();
    let mut found: Vec<List<'a>> = Vec::new();
    for (what, tool) in &about {
        if found.iter().any(|list| list.name == what.name) {
            continue;
        }
        let Some(all) = listing(what, tool) else { continue };
        // The same tool first: it knows best what it listed.
        let mut readers = about
            .iter()
            .filter(|(other, _)| other.name == what.name)
            .collect::<Vec<_>>();
        readers.sort_by_key(|(_, other)| other.name != tool.name);
        if let Some((one, id)) = readers.into_iter().find_map(|(other, tool)| reading(other, tool)) {
            found.push(List {
                name: what.name.clone(),
                all,
                at_most: first(tool, &AT_MOST),
                page: first(tool, &["page"]),
                since: first(tool, &SINCE),
                status: status(tool),
                one,
                id,
            });
        }
    }
    found
}

/// What a tool's name says.
struct About {
    /// The word for what it does, if it has one.
    does: Option<String>,
    /// What it is about, such as `desk-tickets`.
    name: String,
    /// The word for one of them.
    one: &'static str,
    /// Whether it speaks of many.
    many: bool,
}

impl About {
    fn of(name: &str) -> Option<About> {
        let mut words = words(name);
        while words.last().is_some_and(|word| FILLING.contains(&word.as_str())) {
            words.pop();
        }
        let does = |word: &String| {
            [&LISTING[..], &READING, &LOOKING]
                .iter()
                .any(|verbs| verbs.contains(&word.as_str()))
        };
        let does = if words.first().is_some_and(does) {
            Some(words.remove(0))
        } else if words.last().is_some_and(does) {
            words.pop()
        } else {
            None
        };
        let last = words.pop()?;
        let (one, many) = TASKS.into_iter().find(|(one, many)| last == *one || last == *many)?;
        words.push(many.to_string());
        Some(About {
            does,
            name: words.join("-"),
            one,
            many: last == many,
        })
    }

    fn does(&self, verbs: &[&str]) -> bool {
        self.does.as_deref().is_some_and(|does| verbs.contains(&does))
    }
}

/// The words of a name such as `read-desk-tickets`, `get_task` or `listIssues`, in lower case.
fn words(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut in_word = false;
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() || (c.is_ascii_uppercase() && in_word) {
            words.push(String::new());
        }
        if c.is_ascii_alphanumeric()
            && let Some(word) = words.last_mut()
        {
            word.push(c.to_ascii_lowercase());
        }
        in_word = c.is_ascii_lowercase() || c.is_ascii_digit();
    }
    words.retain(|word| !word.is_empty());
    words
}

/// The input of `tool` that is called `name`, however that is spelled.
fn input<'t, 'a>(tool: &'t Tool<'a>, name: &str) -> Option<&'t Input<'a>> {
    tool.inputs.iter().find(|input| words(input.name).join("_") == name)
}

/// What `tool` calls the first of `names` that it takes.
fn first<'a>(tool: &Tool<'a>, names: &[&str]) -> Option<&'a str> {
    names.iter().find_map(|name| input(tool, name)).map(|input| input.name)
}

/// The input that says what a tool does, for one that does several things.
fn action<'t, 'a>(tool: &'t Tool<'a>) -> Option<&'t Input<'a>> {
    ACTIONS.iter().find_map(|name| input(tool, name))
}

/// The input that narrows what `tool` lists to one status, where the statuses are fixed.
fn status<'a>(tool: &Tool<'a>) -> Option<(&'a str, Vec<&'a str>)> {
    let says = |input: &&Input| {
        let name = words(input.name);
        !input.choices.is_empty() && name.last().is_some_and(|last| last == "status" || last == "state")
    };
    let input = tool.inputs.iter().find(says)?;
    Some((input.name, input.choices.clone()))
}

/// How `tool` lists what it is about, if it does so without being told more.
fn listing<'a>(about: &About, tool: &Tool<'a>) -> Option<Call<'a>> {
    let call = match action(tool) {
        Some(action) => {
            let lists = |choice: &&&str| LISTING.contains(*choice);
            Call {
                tool: tool.name,
                action: Some((action.name, action.choices.iter().find(lists)?)),
            }
        }
        None => {
            let lists = about.does(&LISTING) || (about.many && about.does.is_some());
            lists.then_some(Call {
                tool: tool.name,
                action: None,
            })?
        }
    };
    needs_only(tool, &call, None).then_some(call)
}

/// How `tool` reads one of what it is about, and the input that says which one.
fn reading<'a>(about: &About, tool: &Tool<'a>) -> Option<(Call<'a>, &'a str)> {
    let one = about.one;
    let named = [
        format!("{one}_id"),
        "id".to_string(),
        format!("{one}_key"),
        "key".to_string(),
        format!("{one}_number"),
        "number".to_string(),
        one.to_string(),
        "uuid".to_string(),
    ];
    let id = named.iter().find_map(|name| input(tool, name))?.name;
    let call = match action(tool) {
        Some(action) => {
            let reads = |choice: &&&str| READING.contains(*choice);
            Call {
                tool: tool.name,
                action: Some((action.name, action.choices.iter().find(reads)?)),
            }
        }
        None => (about.does(&READING) || about.does(&LOOKING)).then_some(Call {
            tool: tool.name,
            action: None,
        })?,
    };
    needs_only(tool, &call, Some(id)).then_some((call, id))
}

/// Whether `tool` does `call` with nothing but that, and the `id` if one is given.
fn needs_only(tool: &Tool<'_>, call: &Call<'_>, id: Option<&str>) -> bool {
    let known = |name: &str| call.action.is_some_and(|(action, _)| action == name) || id == Some(name);
    tool.inputs.iter().all(|input| !input.required || known(input.name))
}

/// Where an API has the task `id`: `place`, such as `https://crm.example.com/tasks/{id}`, with
/// that in it for the `input` named there. `None` if it takes something else too, or if the ID
/// could be read as a way to another place, such as `..`.
pub fn place(place: &str, input: &str, id: &str) -> Option<String> {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_.:~".contains(&b);
    let is_one_step = id.bytes().all(plain) && id.bytes().any(|b| b != b'.');
    let there = place.replace(&format!("{{{input}}}"), id);
    (is_one_step && there != place && !there.contains(['{', '}'])).then_some(there)
}
