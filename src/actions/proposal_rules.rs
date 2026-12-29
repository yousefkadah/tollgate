//! What rules say about proposals: whether they ask for a kind of them, and whether anybody
//! could write one. Where they don't, this says what is in the way, and which version that
//! waits for approval would change that.

use serde::Serialize;
use tollgate_core::rules::Denial;
use tollgate_core::{glob, test_writer};

use crate::actions::{improvements, rules};
use crate::models::{ImprovementKind, Project, Provider, RuleSet, RuleVersion};

/// Why nobody could write a proposal of one kind, although the rules ask for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Blocked {
    kind: ImprovementKind,
    /// What is in the way, for a person.
    pub says: String,
    /// The rules someone would change.
    pub rule_set: Option<u64>,
    /// Whether they only keep everybody off the tests, so that letting a test writer in there
    /// is enough.
    tests_only: bool,
}

/// What keeps every run from writing a proposal of `kind` under `levels`, which ask for it.
/// `None` unless the trust core is certain, so whatever is refused for it had nowhere to go.
pub fn in_the_way(levels: &[(RuleSet, RuleVersion)], kind: ImprovementKind) -> laravel::Result<Option<Blocked>> {
    let rules = rules::combine_by_set(levels, Some(kind))?;
    let Some((giving, paths)) = rules.improvement_paths(kind).last() else {
        return Ok(None);
    };
    let Some(reason) = rules.scope.closed_to(&glob::patterns(paths)?).into_iter().next() else {
        return Ok(None);
    };
    let level = match &reason {
        Denial::Protected { level, .. } | Denial::NotWritable { level } => level.as_str(),
        Denial::NothingWritable => "",
    };
    // A level goes by its set's ID, alone or before what it says about tests or proposals.
    let id = level.split(' ').next().unwrap_or_default();
    let by = levels.iter().find(|(set, _)| set.id.to_string() == id);
    let for_tests = level == test_writer::label(id);
    let why = match (&reason, by.map(|(set, _)| &set.name)) {
        // Tollgate's own files and Git's. All that rules can change is where a proposal goes.
        (_, None) => "which no agent may ever change".to_string(),
        (Denial::Protected { pattern, .. }, Some(name)) => match (paths.contains(pattern), for_tests) {
            (true, false) => format!("which “{name}” protects"),
            (false, false) => format!("but “{name}” protects {pattern}"),
            (true, true) => format!("which “{name}” keeps for tests"),
            (false, true) => format!("but “{name}” keeps {pattern} for tests"),
        },
        (_, Some(name)) if for_tests => format!("which “{name}” doesn't name as a place for tests"),
        (_, Some(name)) if level == id => format!("which “{name}” doesn't let agents change"),
        (_, Some(name)) => format!("but “{name}” gives such proposals other paths"),
    };
    let tests_only = match (&reason, by) {
        (Denial::Protected { pattern, .. }, Some((_, version))) if kind == ImprovementKind::Test => {
            rules::closes_tests(&version.document).contains(pattern)
        }
        _ => false,
    };
    let what = match kind {
        ImprovementKind::Test => "A regression test",
        ImprovementKind::Alert => "An alert",
        ImprovementKind::Doc => "A runbook",
    };
    Ok(Some(Blocked {
        kind,
        says: format!("{what} would go to {}, {why}.", one_of(paths)),
        rule_set: by.map_or_else(|| giving.parse().ok(), |(set, _)| Some(set.id)),
        tests_only,
    }))
}

fn one_of(paths: &[String]) -> String {
    match paths.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, others)) => format!("{} or {last}", others.join(", ")),
        None => String::new(),
    }
}

/// What some rules say about one kind of proposal.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Standing {
    /// They ask for none.
    Silent,
    /// They ask for it, and nobody could write it.
    Closed(Blocked),
    Open,
}

/// What some rules say about each kind of proposal.
struct Said(Vec<(ImprovementKind, Standing)>);

impl Said {
    fn by(levels: &[(RuleSet, RuleVersion)]) -> laravel::Result<Said> {
        let rules = rules::combine(levels)?;
        let mut said = Vec::new();
        for kind in ImprovementKind::ALL {
            let standing = if rules.improvement_paths(kind).is_empty() {
                Standing::Silent
            } else {
                in_the_way(levels, kind)?.map_or(Standing::Open, Standing::Closed)
            };
            said.push((kind, standing));
        }
        Ok(Said(said))
    }

    fn about(&self, kind: ImprovementKind) -> &Standing {
        self.0
            .iter()
            .find(|(named, _)| *named == kind)
            .map_or(&Standing::Silent, |(_, standing)| standing)
    }
}

/// What the rules of a project say about proposals, and what those that wait for approval
/// would say.
pub struct Outlook {
    /// `None` where the rules in force can't be read.
    now: Option<Said>,
    /// The newest first.
    waiting: Vec<(RuleVersion, Said)>,
}

/// What stands between the signals of one source and a proposal someone can start.
#[derive(Debug, Serialize)]
pub struct Shown {
    state: State,
    /// The version that would change that.
    version: Option<Waiting>,
    /// The kinds that no rules ask for, not even that version.
    missing: Vec<ImprovementKind>,
    /// Those they ask for although nobody could write them.
    blocked: Vec<Blocked>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum State {
    /// At least one kind can be proposed and written.
    Open,
    /// One can as soon as somebody approves a version.
    Waits,
    /// What the rules ask for has nowhere to go.
    Closed,
    /// Nobody can say what the rules in force ask for.
    Unread,
    /// No rules ask for any.
    Silent,
}

#[derive(Debug, Serialize)]
struct Waiting {
    id: u64,
    number: i32,
}

impl Outlook {
    pub async fn of(project: &Project) -> laravel::Result<Outlook> {
        let levels = rules::in_force(project).await?;
        let mut waiting = Vec::new();
        for (version, levels) in rules::proposed(project, &levels).await? {
            // One that doesn't go together with the other levels promises nothing.
            if let Ok(said) = Said::by(&levels) {
                waiting.push((version, said));
            }
        }
        Ok(Outlook {
            now: Said::by(&levels).ok(),
            waiting,
        })
    }

    pub fn about(&self, source: Provider) -> Shown {
        let kinds = improvements::leads_to(source);
        let now = |kind| self.now.as_ref().map_or(&Standing::Silent, |said| said.about(kind));
        let opens = |said: &Said| {
            let opened = |kind: &ImprovementKind| *said.about(*kind) == Standing::Open && *now(*kind) != Standing::Open;
            kinds.iter().any(opened)
        };
        let asks = |said: &Said| kinds.iter().any(|kind| *said.about(*kind) != Standing::Silent);
        let asked = self.now.as_ref().is_some_and(asks);
        let opening = self.waiting.iter().find(|(_, said)| opens(said));
        let version = opening.or_else(|| self.waiting.iter().find(|(_, said)| !asked && asks(said)));

        let mut missing = Vec::new();
        let mut blocked = Vec::new();
        for kind in kinds {
            let then = version.map_or(&Standing::Silent, |(_, said)| said.about(*kind));
            match (now(*kind), then) {
                (Standing::Open, _) | (_, Standing::Open) => {}
                // What is still in the way with that version in force.
                (_, Standing::Closed(why)) | (Standing::Closed(why), _) => blocked.push(why.clone()),
                (Standing::Silent, Standing::Silent) => missing.push(*kind),
            }
        }
        let state = if kinds.iter().any(|kind| *now(*kind) == Standing::Open) {
            State::Open
        } else if opening.is_some() {
            State::Waits
        } else if !blocked.is_empty() {
            State::Closed
        } else if self.now.is_none() {
            missing.clear();
            State::Unread
        } else {
            State::Silent
        };
        Shown {
            state,
            version: version.map(|(version, _)| Waiting {
                id: version.id,
                number: version.number,
            }),
            missing,
            blocked,
        }
    }
}
