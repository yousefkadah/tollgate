//! Improvements Tollgate proposes from production signals: a regression test for an
//! error that reached production and was fixed, an alert for an incident a person
//! reported before any monitoring did, and a runbook for an incident monitoring raised
//! or a monitor that fired.
//!
//! A signal comes from a service anyone's traffic can reach, so its text is treated as
//! hostile. [`Signal::kind`] decides what it proposes, and [`draft`] writes the agent's
//! task from fixed instructions and a few of the signal's fields, each put on one line,
//! stripped of hidden text and capped, so a field can't fake the task's structure or
//! smuggle in what the person starting the run wouldn't see. [`scope_levels`] narrows a
//! run's writable paths to the ones the rules give that kind of proposal; added to the
//! rules' own levels, they can only tighten.

use crate::hash::{Digest, FieldHasher};
use crate::rules::ScopeRules;
use crate::ticket::{self, Hidden};
use crate::{Error, Result};

/// What a proposal adds to the repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// A test that would have caught an error seen in production.
    Test,
    /// An alert that would have caught a problem people noticed first.
    Alert,
    /// A runbook for whoever is paged next for the same thing.
    Doc,
}

impl Kind {
    /// Its name in rules, stored proposals and runs.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Test => "test",
            Kind::Alert => "alert",
            Kind::Doc => "doc",
        }
    }

    /// The kind named `name`, exactly as [`Kind::as_str`] spells it.
    pub fn parse(name: &str) -> Option<Kind> {
        match name {
            "test" => Some(Kind::Test),
            "alert" => Some(Kind::Alert),
            "doc" => Some(Kind::Doc),
            _ => None,
        }
    }
}

/// One stack frame of an error.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// The file, as the error tracker reports it.
    pub file: String,
    /// The function, if known.
    pub function: String,
    /// The line, if known.
    pub line: Option<u32>,
    /// Whether the frame is in the application's own code rather than a library's.
    pub in_app: bool,
}

/// An error seen in production, with only the fields a proposal may use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProductionError {
    /// The service it came from, such as `Sentry`.
    pub source: String,
    /// Its reference there, such as `API-3F`.
    pub reference: String,
    /// The error's type, such as `TypeError`.
    pub error: String,
    /// The error's message.
    pub message: String,
    /// Where it happened, as the service sums it up.
    pub culprit: String,
    /// How many times it was seen.
    pub events: u64,
    /// When it was first seen, as the service reports it.
    pub first_seen: String,
    /// When it was last seen.
    pub last_seen: String,
    /// The stack, outermost frame first.
    pub frames: Vec<Frame>,
}

/// Who opened an incident.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opener {
    /// A person, so no monitoring caught the problem first.
    Person,
    /// An integration, such as a monitoring service, by the name the incident service
    /// gives it. Anything not known to be a person counts as one.
    Integration(String),
}

/// A resolved incident, with only the fields a proposal may use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incident {
    /// The service it came from, such as `PagerDuty`.
    pub source: String,
    /// Its reference there, such as `#1234`.
    pub reference: String,
    /// Its title.
    pub title: String,
    /// The affected service, as the incident service names it.
    pub service: String,
    /// How urgent it was, such as `high`.
    pub urgency: String,
    /// When it was opened, as the service reports it.
    pub opened: String,
    /// When it was resolved.
    pub resolved: String,
    /// Who opened it.
    pub opener: Opener,
}

/// A monitor that fired and has recovered, with only the fields a proposal may use.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Monitor {
    /// The service it came from, such as `Datadog`.
    pub source: String,
    /// Its reference there, such as its ID.
    pub reference: String,
    /// Its name.
    pub name: String,
    /// Its type, such as `query alert`.
    pub monitor_type: String,
    /// What it measures.
    pub query: String,
    /// When it last fired.
    pub triggered: String,
}

/// Something seen in production that a proposal can come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Signal {
    /// An error that was resolved.
    Error(ProductionError),
    /// An incident that was resolved.
    Incident(Incident),
    /// A monitor that fired and recovered.
    Monitor(Monitor),
}

impl Signal {
    /// What the signal proposes: a test for an error, an alert for an incident a person
    /// opened, and a runbook for one an integration opened or for a monitor.
    pub fn kind(&self) -> Kind {
        match self {
            Signal::Error(_) => Kind::Test,
            Signal::Incident(Incident {
                opener: Opener::Person, ..
            }) => Kind::Alert,
            Signal::Incident(_) | Signal::Monitor(_) => Kind::Doc,
        }
    }
}

/// What the agent will read for a proposal, and what was taken out of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    /// The kind of proposal.
    pub kind: Kind,
    /// The task, exactly as the agent receives it.
    pub text: String,
    /// Hidden text removed from the signal's fields, in order. Never sent to the agent.
    pub hidden: Vec<Hidden>,
    /// Covers the kind, the text (which names the signal) and every hidden part, so a
    /// person starting the run can show they read this exact draft.
    pub digest: Digest,
}

/// The most stack frames a draft lists: the innermost ones.
pub const FRAMES: usize = 20;
/// No field is read past this many characters, before hidden text is looked for.
const READ: usize = 4000;

const RUNBOOK: &str = "Write or update the runbook whoever is paged next for this will read: what it means, how to \
                       confirm it, what to check first and how to mitigate it, from what this repository shows. \
                       Change only runbook files: this proposal may not change anything else. If a runbook already \
                       covers it, improve that one rather than adding another, and if there is nothing to add, change \
                       nothing and say why.\n";

/// Writes the task for the proposal `signal` makes, of the kind [`Signal::kind`] gives.
pub fn draft(signal: &Signal) -> Draft {
    let kind = signal.kind();
    let mut hidden = Vec::new();
    let text = match signal {
        Signal::Error(error) => error_task(error, &mut hidden),
        Signal::Incident(incident) => incident_task(kind, incident, &mut hidden),
        Signal::Monitor(monitor) => monitor_task(monitor, &mut hidden),
    };

    let mut hasher = FieldHasher::new("tollgate.improvement.v1");
    hasher.text(kind.as_str()).text(&text);
    for part in &hidden {
        hasher.text(&part.describe());
    }
    Draft {
        kind,
        text,
        hidden,
        digest: hasher.finish(),
    }
}

fn error_task(signal: &ProductionError, hidden: &mut Vec<Hidden>) -> String {
    let mut field = |text: &str, limit: usize| line(text, limit, hidden);

    let source = field(&signal.source, 32);
    let reference = field(&signal.reference, 64);
    let error = field(&signal.error, 200);
    let message = field(&signal.message, 1000);
    let culprit = field(&signal.culprit, 300);
    let first_seen = field(&signal.first_seen, 40);
    let last_seen = field(&signal.last_seen, 40);
    let in_app: Vec<&Frame> = signal.frames.iter().filter(|frame| frame.in_app).collect();
    let frames: Vec<String> = in_app[in_app.len().saturating_sub(FRAMES)..]
        .iter()
        .map(|frame| {
            let mut text = field(&frame.file, 300);
            if let Some(number) = frame.line {
                text.push_str(&format!(":{number}"));
            }
            let function = field(&frame.function, 200);
            if !function.is_empty() {
                text.push_str(&format!(" in {function}"));
            }
            text
        })
        .collect();

    let headline = match (error.is_empty(), message.is_empty()) {
        (false, false) => format!("{error}: {message}"),
        (true, _) => message,
        (false, true) => error,
    };
    let mut text =
        String::from("Add a regression test for an error that reached production and has since been resolved.\n\n");
    text.push_str(&format!("Error: {headline}\n"));
    if !culprit.is_empty() {
        text.push_str(&format!("Where: {culprit}\n"));
    }
    text.push_str(&format!(
        "Seen {} times, first at {first_seen} and last at {last_seen} ({source} issue {reference}).\n\n",
        signal.events
    ));
    if frames.is_empty() {
        text.push_str("The error's stack has no frames from the application.\n\n");
    } else {
        text.push_str("Stack frames from the application, innermost last:\n");
        for frame in &frames {
            text.push_str(&format!("- {frame}\n"));
        }
        text.push('\n');
    }
    text.push_str(
        "Write a test that runs this code path and would have caught the error, and make sure it passes on the \
         code as it is now. Change only test files: this proposal may not change anything else. If the error \
         can't be reproduced in a test, change nothing and say why.\n",
    );
    text
}

fn incident_task(kind: Kind, incident: &Incident, hidden: &mut Vec<Hidden>) -> String {
    let mut field = |text: &str, limit: usize| line(text, limit, hidden);
    let source = field(&incident.source, 32);
    let reference = field(&incident.reference, 64);
    let title = field(&incident.title, 300);
    let service = field(&incident.service, 200);
    let urgency = field(&incident.urgency, 16);
    let opened = field(&incident.opened, 40);
    let resolved = field(&incident.resolved, 40);
    let raised_by = match &incident.opener {
        Opener::Person => String::new(),
        Opener::Integration(name) => field(name, 200),
    };

    let mut text = String::from(if kind == Kind::Alert {
        "Add an alert for a production incident that a person reported before any monitoring caught it. It has \
         since been resolved.\n\n"
    } else {
        "Write a runbook for a production incident that monitoring raised and that has since been resolved.\n\n"
    });
    text.push_str(&format!("Incident: {title}\n"));
    if !service.is_empty() {
        text.push_str(&format!("Service: {service}\n"));
    }
    if !urgency.is_empty() {
        text.push_str(&format!("Urgency: {urgency}\n"));
    }
    if !raised_by.is_empty() {
        text.push_str(&format!("Raised by: {raised_by}\n"));
    }
    text.push_str(&format!(
        "Opened at {opened} and resolved at {resolved} ({source} incident {reference}).\n\n"
    ));
    text.push_str(if kind == Kind::Alert {
        "Add an alert, where this repository defines its alerts and monitors, that would have caught this problem \
         before a person did, with a short note on what to check when it fires. Change only alert files: this \
         proposal may not change anything else. If nothing this repository can measure would have caught it, \
         change nothing and say why.\n"
    } else {
        RUNBOOK
    });
    text
}

fn monitor_task(monitor: &Monitor, hidden: &mut Vec<Hidden>) -> String {
    let mut field = |text: &str, limit: usize| line(text, limit, hidden);
    let source = field(&monitor.source, 32);
    let reference = field(&monitor.reference, 64);
    let name = field(&monitor.name, 300);
    let monitor_type = field(&monitor.monitor_type, 64);
    let query = field(&monitor.query, 1000);
    let triggered = field(&monitor.triggered, 40);

    let mut text = String::from("Write a runbook for a monitor that fired in production and has since recovered.\n\n");
    text.push_str(&format!("Monitor: {name}\n"));
    if !monitor_type.is_empty() {
        text.push_str(&format!("Type: {monitor_type}\n"));
    }
    if !query.is_empty() {
        text.push_str(&format!("Query: {query}\n"));
    }
    text.push_str(&format!(
        "Last triggered at {triggered} ({source} monitor {reference}).\n\n"
    ));
    text.push_str(RUNBOOK);
    text
}

/// What a refusal calls the paths that `level` gives proposals of `kind`.
pub fn label(level: &str, kind: Kind) -> String {
    format!("{level} for {} proposals", kind.as_str())
}

/// One writable level for each level of the rules that gives `kind` paths, by its [`label`].
/// Added to the rules' own levels, a run may change only paths every one of them allows.
/// Fails if no level names any path, if a level names none, or if a pattern is invalid.
pub fn scope_levels(kind: Kind, levels: &[(&str, Vec<&str>)]) -> Result<Vec<ScopeRules>> {
    if levels.is_empty() {
        return Err(no_paths());
    }
    levels
        .iter()
        .map(|(level, paths)| {
            if level.trim().is_empty() || paths.is_empty() {
                return Err(no_paths());
            }
            ScopeRules::new(&label(level, kind), Some(paths), &[], None)
        })
        .collect()
}

fn no_paths() -> Error {
    Error::InvalidPattern {
        pattern: String::new(),
        reason: "every level that names proposals must give them paths",
    }
}

/// `text` on one line: whitespace and control characters become single spaces, hidden
/// parts go to `hidden`, and anything past `limit` characters is cut, with `…` to say so.
fn line(text: &str, limit: usize, hidden: &mut Vec<Hidden>) -> String {
    let mut flat = String::new();
    for c in text.chars().take(READ) {
        if c.is_whitespace() || c.is_control() {
            if !flat.ends_with(' ') && !flat.is_empty() {
                flat.push(' ');
            }
        } else {
            flat.push(c);
        }
    }
    let inspected = ticket::inspect(flat.trim_end());
    hidden.extend(inspected.hidden);
    let visible = inspected.visible.trim();
    if visible.chars().count() > limit {
        let mut cut: String = visible.chars().take(limit).collect();
        cut.push('…');
        cut
    } else {
        visible.to_string()
    }
}
