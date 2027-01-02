//! Where a run or a wish can get its words from: the trackers an organization has connected or
//! could, and the tickets that are open there.

use std::collections::{BTreeMap, BTreeSet};

use laravel::auth::Authorizable;
use laravel::db::{self, Json, col};
use serde::Serialize;

use crate::integrations::open_tickets::{self, OpenTicket};
use crate::integrations::sign_in::{self, Way};
use crate::integrations::tickets::not_a_tracker;
use crate::integrations::{Connection, TicketSource, accounts, own_system};
use crate::models::{
    Integration, IntegrationPolicy, Organization, Project, Provider, RunStatus, TicketWatch, User, Wish,
};

/// The trackers Tollgate reads, as the pages offer them.
const READ: [Provider; 5] = [
    Provider::OwnSystem,
    Provider::Github,
    Provider::Gitlab,
    Provider::Jira,
    Provider::Linear,
];

/// How many of the last runs are looked through for the tickets they started from.
const LOOKED_THROUGH: u64 = 500;

/// Where an organization's tickets can come from.
#[derive(Serialize)]
pub struct Trackers {
    pub all: Vec<Tracker>,
    /// Whether this person may connect one that isn't.
    pub may_connect: bool,
}

#[derive(Serialize)]
pub struct Tracker {
    pub provider: Provider,
    /// What people know it by.
    pub name: String,
    pub connected: bool,
    /// What an organization's own system keeps its tasks in.
    pub lists: Vec<String>,
    /// How one press connects it, if that is enough.
    pub one_press: Option<Way>,
}

/// The tickets that are open somewhere.
#[derive(Serialize)]
pub struct Open {
    pub tickets: Vec<Listed>,
    /// Whether there are more than it gives at once.
    pub more: bool,
    /// The only Jira projects or Linear teams this person sees tickets of, if it isn't all.
    pub only: Option<Vec<String>>,
}

#[derive(Serialize)]
pub struct Listed {
    #[serde(flatten)]
    ticket: OpenTicket,
    /// The last run that started from it, if one did.
    run: Option<StartedRun>,
}

#[derive(Clone, Serialize)]
struct StartedRun {
    id: u64,
    status: RunStatus,
}

/// The trackers of each organization that has one of `projects`, for `user` at the page on `origin`.
pub async fn of(user: &User, projects: &[Project], origin: &str) -> laravel::Result<BTreeMap<u64, Trackers>> {
    let organizations: BTreeSet<u64> = projects.iter().map(|project| project.organization_id).collect();
    let mut one_press = sign_in::one_press(origin);
    one_press.retain(|_, way| !matches!(way, Way::Code));
    let mut offered = BTreeMap::new();
    for id in organizations {
        let organization = Organization::find_or_fail(id).await?;
        let connected = accounts::of_organization(id).await?;
        let all = READ.into_iter().filter_map(|provider| {
            let one = connected.iter().find(|one| one.provider == provider);
            let (name, lists) = match (provider, one) {
                (Provider::OwnSystem, Some(own)) => in_own(own),
                (Provider::OwnSystem, None) => (own_system::known()?.name, Vec::new()),
                _ => (provider.label().into_owned(), Vec::new()),
            };
            Some(Tracker {
                provider,
                name,
                connected: one.is_some(),
                lists,
                one_press: one_press.get(&sign_in::name(provider)).copied(),
            })
        });
        let trackers = Trackers {
            all: all.collect(),
            may_connect: user.can(IntegrationPolicy::manage, &organization).await?,
        };
        offered.insert(id, trackers);
    }
    Ok(offered)
}

fn in_own(own: &Integration) -> (String, Vec<String>) {
    let connection = Connection::new(own.provider, &own.settings, None);
    let lists = connection.lists.iter().map(|list| list.name.clone()).collect();
    (own_system::name(&connection.web_url), lists)
}

/// What is open at `provider` for `user` to pick from for `project`: in the project's repository on
/// a code host, on the `list` of the organization's own system, or in its whole Jira or Linear.
pub async fn open(user: &User, project: &Project, provider: Provider, list: Option<&str>) -> laravel::Result<Open> {
    let mut only = None;
    let sources = sources(user, project, provider).await?;
    let within = match provider {
        Provider::OwnSystem => vec![list.unwrap_or_default().to_string()],
        Provider::Github | Provider::Gitlab if project.code_host.provider() == Some(provider) => {
            vec![project.repo.clone()]
        }
        Provider::Github | Provider::Gitlab => {
            return Err(laravel::abort_with(
                422,
                format!(
                    "{} isn't on {}. Type the number of its issue there.",
                    project.name,
                    provider.label()
                ),
            ));
        }
        Provider::Jira | Provider::Linear => {
            let organization = Organization::find_or_fail(project.organization_id).await?;
            if !user.can(IntegrationPolicy::manage, &organization).await? {
                only = Some(in_use(user, project, provider, &sources).await?);
            }
            only.clone().unwrap_or_default()
        }
        other => return Err(not_a_tracker(other)),
    };
    let place = within.first().map(String::as_str).unwrap_or_default();
    let connection = Connection::for_ticket(project, provider, place).await?;
    if only.as_ref().is_some_and(Vec::is_empty) {
        return Ok(Open {
            tickets: Vec::new(),
            more: false,
            only,
        });
    }
    let (tickets, more) = open_tickets::open(&connection, &within).await?;
    let mut started = BTreeMap::new();
    for (run, reference) in sources {
        started.entry(reference).or_insert(run);
    }
    let tickets = tickets
        .into_iter()
        .map(|ticket| Listed {
            run: started.get(&ticket.reference).cloned(),
            ticket,
        })
        .collect();
    Ok(Open { tickets, more, only })
}

/// The last runs that started from a ticket at `provider`, newest first, among those of the
/// project's organization that `user` may see.
async fn sources(user: &User, project: &Project, provider: Provider) -> laravel::Result<Vec<(StartedRun, String)>> {
    let seen: Vec<u64> = Project::kept_in(project.organization_id, user)
        .await?
        .into_iter()
        .map(|one| one.id)
        .collect();
    let runs: Vec<(u64, RunStatus, Json<TicketSource>)> = db::table("agent_runs")
        .filter(col("project_id").is_in(seen) & col("team_run_id").is_null() & col("ticket_source").is_not_null())
        .order_by(col("id").desc())
        .limit(LOOKED_THROUGH)
        .select(["id", "status", "ticket_source"])
        .get()
        .await?;
    Ok(runs
        .into_iter()
        .filter(|(_, _, source)| source.0.provider == provider)
        .map(|(id, status, source)| (StartedRun { id, status }, source.0.reference))
        .collect())
}

/// The projects of Jira or teams of Linear that work already comes from, as far as `user` may see
/// that work. Whoever connected the tracker may see more there than everyone here should: a list of
/// it all would show the titles of a management's or a personnel department's tickets.
async fn in_use(
    user: &User,
    project: &Project,
    provider: Provider,
    sources: &[(StartedRun, String)],
) -> laravel::Result<Vec<String>> {
    let seen: Vec<u64> = Project::kept_in(project.organization_id, user)
        .await?
        .into_iter()
        .map(|one| one.id)
        .collect();
    let watched = TicketWatch::query()
        .filter(TicketWatch::provider.eq(provider) & TicketWatch::project_id.is_in(seen.clone()))
        .get()
        .await?;
    let wishes = Wish::query()
        .filter(Wish::organization_id.eq(project.organization_id) & Wish::ticket_source.is_not_null())
        .latest(Wish::id)
        .limit(LOOKED_THROUGH)
        .get()
        .await?;
    let wished = wishes
        .iter()
        .filter(|wish| wish.projects.iter().all(|one| seen.contains(&one.id)))
        .filter_map(|wish| wish.ticket_source.as_ref())
        .filter(|source| source.provider == provider)
        .map(|source| source.reference.as_str());
    let places = sources
        .iter()
        .map(|(_, reference)| reference.as_str())
        .chain(wished)
        .filter_map(|reference| reference.rsplit_once('-').map(|(key, _)| key))
        .chain(watched.iter().map(|watch| watch.place.as_str()));
    let keys: BTreeSet<String> = places.map(str::to_ascii_uppercase).collect();
    Ok(keys.into_iter().collect())
}
