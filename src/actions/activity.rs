//! Who did what, newest first: an organization's own journal beside what people decided
//! about its runs. It only reads. The journals are what counts, and each is a chain that
//! can be checked (`actions::journal`).

use std::collections::{BTreeMap, BTreeSet};

use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::actions::waiting;
use crate::models::{AgentRun, OrganizationEvent, Project, RunEvent, User};

/// How many entries one page has.
pub const PAGE: usize = 40;

/// What someone may narrow the page to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum About {
    Runs,
    Rules,
    People,
    Projects,
    Connections,
}

impl About {
    /// The journal's own words for it, by how they start.
    fn starts(self) -> &'static [&'static str] {
        match self {
            About::Runs => &["marked_tickets.", "lesson.", "wish."],
            About::Rules => &["rule_version.", "policy_repository."],
            About::People => &["person.", "token.", "organization."],
            About::Projects => &["project."],
            About::Connections => &[
                "integration.",
                "model_route.",
                "budget.",
                "export.",
                "retention.",
                "backup.",
            ],
        }
    }

    fn of(kind: &str) -> Option<About> {
        [
            About::Runs,
            About::Rules,
            About::People,
            About::Projects,
            About::Connections,
        ]
        .into_iter()
        .find(|about| about.starts().iter().any(|start| kind.starts_with(start)))
    }
}

/// What people do about a run. The rest of its journal is on its own page.
const DECISIONS: [&str; 8] = [
    "run.submitted",
    "team.started",
    "approval.recorded",
    "approved",
    "declined",
    "sent_back",
    "stopped",
    "delivered",
];

#[derive(Debug, Serialize)]
pub struct Entry {
    pub key: String,
    pub at: Timestamp,
    pub about: Option<About>,
    pub kind: String,
    /// Who did it. None for whoever runs Tollgate, or for Tollgate itself.
    pub by: Option<Named>,
    /// The second person, where one agreed.
    pub approved_by: Option<Named>,
    pub project: Option<Named>,
    pub run: Option<u64>,
    /// What the run is called.
    pub title: Option<String>,
    /// What else the journal holds about it.
    pub detail: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct Named {
    pub id: u64,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct Activity {
    pub entries: Vec<Entry>,
    /// Where the next page starts, if there is more.
    pub before: Option<Timestamp>,
}

/// What happened in `organization_id` before `before`, or up to now. `projects` are its
/// projects, narrowed to `chosen` if someone chose one.
pub async fn of(
    organization_id: u64,
    projects: &[Project],
    chosen: Option<u64>,
    about: Option<About>,
    before: Option<Timestamp>,
) -> laravel::Result<Activity> {
    let mut entries = journaled(organization_id, projects, chosen, about, before).await?;
    if about.is_none_or(|about| about == About::Runs) {
        entries.extend(decided(projects, chosen, before).await?);
    }
    entries.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.key.cmp(&a.key)));
    let more = entries.len() > PAGE;
    if more {
        // The next page starts before a moment, so what happened in the same one stays together.
        let last = entries[PAGE - 1].at;
        entries.truncate(entries.partition_point(|entry| entry.at >= last));
    }
    Ok(Activity {
        before: more.then(|| entries.last().map(|entry| entry.at)).flatten(),
        entries,
    })
}

async fn journaled(
    organization_id: u64,
    projects: &[Project],
    chosen: Option<u64>,
    about: Option<About>,
    before: Option<Timestamp>,
) -> laravel::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    let mut end: Option<i64> = None;
    // The journal keeps what an entry is about in its text, so entries are read a batch at
    // a time until there are enough of the ones someone asked for.
    loop {
        let mut events = OrganizationEvent::query().filter(OrganizationEvent::organization_id.eq(organization_id));
        if let Some(before) = before {
            events = events.filter(OrganizationEvent::created_at.lt(before));
        }
        if let Some(end) = end {
            events = events.filter(OrganizationEvent::seq.lt(end));
        }
        let batch = events.latest(OrganizationEvent::seq).limit(BATCH).get().await?;
        let whole = batch.len() as u64 == BATCH;
        end = batch.last().map(|event| event.seq);
        for event in batch {
            let Some(at) = event.created_at else { continue };
            let kind = About::of(&event.kind);
            if about.is_some() && kind != about {
                continue;
            }
            let detail: Value = serde_json::from_str(&event.payload)?;
            let project = project_of(&detail, projects);
            if chosen.is_some() && project.as_ref().map(|project| project.id) != chosen {
                continue;
            }
            entries.push(Entry {
                key: format!("o{:012}", event.id),
                at,
                about: kind,
                kind: event.kind,
                by: named(&detail["by"]),
                approved_by: named(&detail["approved_by"]),
                project,
                run: detail["run"].as_u64(),
                title: None,
                detail,
            });
        }
        if !whole || entries.len() > PAGE || end.is_none() {
            return Ok(entries);
        }
    }
}

/// How many entries of a journal are read at a time.
const BATCH: u64 = 200;

async fn decided(projects: &[Project], chosen: Option<u64>, before: Option<Timestamp>) -> laravel::Result<Vec<Entry>> {
    let ids: Vec<u64> = projects
        .iter()
        .map(|project| project.id)
        .filter(|id| chosen.is_none_or(|chosen| chosen == *id))
        .collect();
    // A team's change is decided as one, so its parts aren't listed.
    let runs = AgentRun::whole()
        .filter(AgentRun::project_id.is_in(ids))
        .select_column(AgentRun::id);
    let mut events =
        RunEvent::query().filter(RunEvent::agent_run_id.is_in(runs) & RunEvent::kind.is_in(DECISIONS.to_vec()));
    if let Some(before) = before {
        events = events.filter(RunEvent::created_at.lt(before));
    }
    let events = events
        .order_by(RunEvent::created_at.desc())
        .limit(PAGE as u64 + 1)
        .get()
        .await?;
    let runs: BTreeMap<u64, AgentRun> = AgentRun::query()
        .filter(AgentRun::id.is_in(events.iter().map(|event| event.agent_run_id).collect::<BTreeSet<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|run| (run.id, run))
        .collect();
    let mut entries = Vec::new();
    let mut people: BTreeMap<u64, Named> = BTreeMap::new();
    for event in events {
        let (Some(at), Some(run)) = (event.created_at, runs.get(&event.agent_run_id)) else {
            continue;
        };
        let detail: Value = serde_json::from_str(&event.payload)?;
        let by = ["by", "approver", "requested_by"]
            .iter()
            .find_map(|who| detail[*who].as_str()?.strip_prefix("user:")?.parse::<u64>().ok());
        let by = match by {
            Some(id) if people.contains_key(&id) => people.get(&id).cloned(),
            Some(id) => User::find(id).await?.map(|user| {
                let named = Named { id, name: user.name };
                people.insert(id, named.clone());
                named
            }),
            None => None,
        };
        entries.push(Entry {
            key: format!("r{:012}", event.id),
            at,
            about: Some(About::Runs),
            kind: event.kind,
            by,
            approved_by: None,
            project: projects
                .iter()
                .find(|project| project.id == run.project_id)
                .map(|project| Named {
                    id: project.id,
                    name: project.name.clone(),
                }),
            run: Some(run.id),
            title: Some(waiting::title(run)),
            detail,
        });
    }
    Ok(entries)
}

fn named(value: &Value) -> Option<Named> {
    Some(Named {
        id: value["id"].as_u64()?,
        name: value["name"].as_str()?.to_string(),
    })
}

/// The project an entry is about, by what it is called now.
fn project_of(detail: &Value, projects: &[Project]) -> Option<Named> {
    let id = detail["project"]["id"]
        .as_u64()
        .or_else(|| detail["project"].as_u64())
        .or_else(|| detail["rule_set"]["project_id"].as_u64())?;
    let now = projects
        .iter()
        .find(|project| project.id == id)
        .map(|project| project.name.clone());
    let name = now.or_else(|| detail["project"]["name"].as_str().map(String::from))?;
    Some(Named { id, name })
}
