//! What waits for a person, for their dashboard. It decides nothing: every entry is there
//! because the check behind its own page would let them act on it now.

use std::collections::{BTreeMap, BTreeSet};

use laravel::db::Builder;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::wishes::{self, Stands};
use crate::actions::{arrivals, backups, doors, lessons, own_computer, runs};
use crate::models::{
    AgentRun, AgentRunPolicy, Door, Improvement, ImprovementPolicy, ImprovementState, Invitation, InvitationPolicy,
    InvitationState, Lesson, LessonPolicy, MarkedTicket, MarkedTicketState, Membership, ModelRoute, ModelRoutePolicy,
    Project, ProjectPolicy, Role, RuleLevel, RuleSet, RuleStatus, RuleVersion, RuleVersionPolicy, RunStatus,
    SignInAppPolicy, User, Wish, WishPolicy,
};

/// About how many entries of each kind are looked at. What a person has to do is a short
/// list, and each entry costs a check.
const LOOKED_AT: usize = 50;

#[derive(Debug, Serialize)]
pub struct Waiting {
    /// What this person can act on now, the most pressing kind first.
    pub for_you: Vec<Item>,
    /// How many changes wait for someone else's approval.
    pub for_others: usize,
    /// The projects with more entries than were looked at, so their numbers are too small.
    pub more: BTreeSet<u64>,
}

#[derive(Debug, Serialize)]
pub struct Item {
    pub kind: Kind,
    /// The run, rule version, invitation, arrival, model route or proposal.
    pub id: u64,
    pub title: String,
    /// The project it is about, or the rules' organization.
    pub place: String,
    /// The project it is about. `None` for the rules of a whole organization or team.
    pub project: Option<u64>,
    /// How risky the change is, once that was scored.
    pub tier: Option<String>,
    pub since: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A change to read, and approve, decline or send back.
    Change,
    /// A team's plan to read and start.
    Plan,
    /// The tasks an agent planned for their wish, to correct and start.
    Wish,
    /// A run that starts once they open Claude Code on their computer.
    OwnComputer,
    /// A rule version another admin proposed.
    Rules,
    /// Someone who signed in at Microsoft or GitHub and has no role yet.
    Arrival,
    /// Someone who joins, or gets a role with more of a say, once a second person agrees.
    Person,
    /// Someone new a second person agreed to, whose link nobody made yet.
    Link,
    /// Their own new role, which holds once they enter the code of whoever agreed.
    Code,
    /// The app at Microsoft or GitHub that lets people in, once a second person agrees.
    SignIn,
    /// Where a model route sends code, once a second person agrees.
    Route,
    /// An improvement to start or dismiss.
    Proposal,
    /// A marked ticket that waits for a person to read it before it starts.
    Ticket,
    /// Tollgate's own backups, which are no longer being made.
    Backup,
    /// What a run whose change was delivered left for the next ones, to keep or dismiss.
    Lessons,
}

/// What waits for `user` in `projects`, and in the organizations named in `organizations`.
pub async fn of(user: &User, projects: &[Project], organizations: &BTreeMap<u64, String>) -> laravel::Result<Waiting> {
    let ids: Vec<u64> = projects.iter().map(|project| project.id).collect();
    let place = |id: u64| {
        projects
            .iter()
            .find(|project| project.id == id)
            .map(|project| project.name.clone())
            .unwrap_or_default()
    };
    let of_run = |kind: Kind, run: AgentRun| Item {
        kind,
        id: run.id,
        title: title(&run),
        place: place(run.project_id),
        project: Some(run.project_id),
        tier: run
            .review
            .as_ref()
            .and_then(|review| review.risk.as_ref())
            .map(|risk| risk.tier.clone()),
        since: run.updated_at,
    };

    let mut for_you = Vec::new();
    let mut for_others = 0;
    let mut more = BTreeSet::new();
    let changes = |of: Vec<u64>| {
        AgentRun::query()
            .filter(AgentRun::project_id.is_in(of) & AgentRun::status.eq(RunStatus::AwaitingApproval))
            .latest(AgentRun::id)
    };
    let places = changes(ids.clone()).pluck(AgentRun::project_id).await?;
    for run in newest(places, changes, |run| run.id, &mut more).await? {
        // A run whose rules no longer read can't be approved by anyone. Its own page says
        // why, so the first page still opens.
        if user.can(AgentRunPolicy::approve, &run).await? && runs::may_approve(&run, user).await.unwrap_or(false) {
            for_you.push(of_run(Kind::Change, run));
        } else {
            for_others += 1;
        }
    }

    let plans = AgentRun::query()
        .filter(
            AgentRun::project_id.is_in(ids.clone())
                & AgentRun::requested_by_id.eq(user.id)
                & AgentRun::status.eq(RunStatus::AwaitingPlan),
        )
        .latest(AgentRun::id)
        .limit(LOOKED_AT as u64)
        .get()
        .await?;
    for run in plans {
        if user.can(AgentRunPolicy::plan, &run).await? {
            for_you.push(of_run(Kind::Plan, run));
        }
    }

    let wishes = Wish::query()
        .filter(
            Wish::organization_id.is_in(organizations.keys().copied().collect::<Vec<_>>())
                & Wish::asked_by_id.eq(user.id)
                & Wish::answer.is_not_null()
                & Wish::started_at.is_null(),
        )
        .latest(Wish::id)
        .limit(LOOKED_AT as u64)
        .get()
        .await?;
    for wish in wishes {
        if wish.projects.iter().any(|one| ids.contains(&one.id))
            && user.can(WishPolicy::decide, &wish).await?
            && !matches!(wishes::stands(&wish).await?, Stands::Reads(..))
        {
            for_you.push(Item {
                kind: Kind::Wish,
                id: wish.id,
                title: wishes::title(&wish),
                place: organizations.get(&wish.organization_id).cloned().unwrap_or_default(),
                project: None,
                tier: None,
                since: wish.ended_at.unwrap_or(wish.updated_at),
            });
        }
    }

    for run in own_computer::waiting_for(user).await? {
        if ids.contains(&run.project_id) {
            for_you.push(of_run(Kind::OwnComputer, run));
        }
    }

    let sets = RuleSet::query()
        .filter(RuleSet::organization_id.is_in(organizations.keys().copied().collect::<Vec<_>>()))
        .get()
        .await?;
    let versions = RuleVersion::query()
        .filter(
            RuleVersion::rule_set_id.is_in(sets.iter().map(|set| set.id).collect::<Vec<_>>())
                & RuleVersion::status.eq(RuleStatus::Pending),
        )
        .latest(RuleVersion::id)
        .get()
        .await?;
    for version in versions {
        if !user.can(RuleVersionPolicy::approve, &version).await? {
            continue;
        }
        let Some(set) = sets.iter().find(|set| set.id == version.rule_set_id) else {
            continue;
        };
        let project = set.project_id.filter(|_| set.level == RuleLevel::Repo);
        if project.is_some_and(|id| !ids.contains(&id)) {
            continue;
        }
        for_you.push(Item {
            kind: Kind::Rules,
            id: version.id,
            title: format!("{}, version {}", set.name, version.number),
            place: match project {
                Some(project) => place(project),
                None => organizations.get(&set.organization_id).cloned().unwrap_or_default(),
            },
            project,
            tier: None,
            since: version.created_at,
        });
    }

    let invited = Invitation::query()
        .filter(
            Invitation::organization_id.is_in(organizations.keys().copied().collect::<Vec<_>>())
                & Invitation::state.is_in([InvitationState::Asked, InvitationState::Open])
                & Invitation::expires_at.gt(laravel::now().timestamp()),
        )
        .latest(Invitation::id)
        .get()
        .await?;
    for invitation in invited {
        let kind = if invitation.state == InvitationState::Asked {
            user.can(InvitationPolicy::approve, &invitation)
                .await?
                .then_some(Kind::Person)
        } else if invitation.wants_code_of(user) {
            Some(Kind::Code)
        } else {
            (invitation.wants_link() && user.can(InvitationPolicy::share, &invitation).await?).then_some(Kind::Link)
        };
        if let Some(kind) = kind {
            for_you.push(Item {
                kind,
                id: invitation.id,
                title: invitation.email,
                place: organizations
                    .get(&invitation.organization_id)
                    .cloned()
                    .unwrap_or_default(),
                project: None,
                tier: None,
                since: invitation.updated_at,
            });
        }
    }

    for (id, name) in organizations {
        if !Membership::role_of(*id, user.id)
            .await?
            .is_some_and(Role::manages_people)
        {
            continue;
        }
        for arrival in arrivals::of(*id).await? {
            if arrival.turned_away_at.is_none() {
                for_you.push(Item {
                    kind: Kind::Arrival,
                    id: arrival.id,
                    title: arrival.name,
                    place: name.clone(),
                    project: None,
                    tier: None,
                    since: arrival.created_at,
                });
            }
        }
    }

    for door in Door::ALL {
        if let Some(app) = doors::setup(door).await?.asked.filter(|app| app.tried_at.is_some())
            && let Some(name) = organizations.get(&app.organization_id)
            && user.can(SignInAppPolicy::approve, &app).await?
        {
            for_you.push(Item {
                kind: Kind::SignIn,
                id: app.id,
                title: format!("Sign in with {}", door.label()),
                place: name.clone(),
                project: None,
                tier: None,
                since: app.updated_at,
            });
        }
    }

    let routes = ModelRoute::query()
        .filter(
            ModelRoute::organization_id.is_in(organizations.keys().copied().collect::<Vec<_>>())
                & ModelRoute::asked.is_not_null(),
        )
        .latest(ModelRoute::id)
        .get()
        .await?;
    for route in routes {
        if user.can(ModelRoutePolicy::approve, &route).await? {
            for_you.push(Item {
                kind: Kind::Route,
                id: route.id,
                title: route.name,
                place: organizations.get(&route.organization_id).cloned().unwrap_or_default(),
                project: None,
                tier: None,
                since: route.updated_at,
            });
        }
    }

    if let Some(since) = backups::late_since().await? {
        for (id, name) in organizations {
            if Membership::role_of(*id, user.id).await? == Some(Role::ChiefEngineer) {
                for_you.push(Item {
                    kind: Kind::Backup,
                    id: *id,
                    title: "No backup in two days".to_string(),
                    place: name.clone(),
                    project: None,
                    tier: None,
                    since,
                });
                // There is one Tollgate, however many organizations are in it.
                break;
            }
        }
    }

    let proposals = |of: Vec<u64>| {
        Improvement::query()
            .filter(Improvement::project_id.is_in(of) & Improvement::state.eq(ImprovementState::Proposed))
            .latest(Improvement::id)
    };
    let places = proposals(ids.clone()).pluck(Improvement::project_id).await?;
    for improvement in newest(places, proposals, |improvement| improvement.id, &mut more).await? {
        if user.can(ImprovementPolicy::decide, &improvement).await? {
            for_you.push(Item {
                kind: Kind::Proposal,
                id: improvement.id,
                place: place(improvement.project_id),
                project: Some(improvement.project_id),
                title: improvement.title,
                tier: None,
                since: improvement.created_at,
            });
        }
    }
    let held = |of: Vec<u64>| {
        MarkedTicket::query()
            .filter(MarkedTicket::project_id.is_in(of) & MarkedTicket::state.eq(MarkedTicketState::Held))
            .latest(MarkedTicket::id)
    };
    let places = held(ids.clone()).pluck(MarkedTicket::project_id).await?;
    for ticket in newest(places, held, |ticket| ticket.id, &mut more).await? {
        let Some(project) = projects.iter().find(|project| project.id == ticket.project_id) else {
            continue;
        };
        if user.can(ProjectPolicy::start_run, project).await? {
            for_you.push(Item {
                kind: Kind::Ticket,
                id: ticket.id,
                place: project.name.clone(),
                project: Some(project.id),
                title: ticket.title,
                tier: None,
                since: ticket.updated_at,
            });
        }
    }
    // One entry for each run, however many lessons it left.
    let places = lessons::open(ids.clone()).pluck(Lesson::project_id).await?;
    let open = lessons::countable(newest(places, lessons::open, |lesson| lesson.id, &mut more).await?).await?;
    let sources = lessons::sources(&open).await?;
    for run in sources.values().rev() {
        let left: Vec<&Lesson> = open
            .iter()
            .filter(|lesson| lesson.agent_run_id == Some(run.id))
            .collect();
        let Some(first) = left.first() else { continue };
        if user.can(LessonPolicy::decide, *first).await? {
            for_you.push(Item {
                kind: Kind::Lessons,
                id: run.id,
                title: match left.len() {
                    1 => first.text.clone(),
                    several => format!("{several} lessons from \u{201c}{}\u{201d}", title(run)),
                },
                place: place(run.project_id),
                project: Some(run.project_id),
                tier: None,
                since: run.updated_at,
            });
        }
    }
    Ok(Waiting {
        for_you,
        for_others,
        more,
    })
}

/// The entries `of` finds in the projects named in `places`, once for each entry, newest
/// first. When there are too many to look at, each project gives its newest ones, so a busy
/// project never hides a quiet one, and those with entries left over are added to `more`.
async fn newest<M: laravel::model::Model>(
    places: Vec<u64>,
    of: impl Fn(Vec<u64>) -> Builder<M>,
    id: impl Fn(&M) -> u64,
    more: &mut BTreeSet<u64>,
) -> laravel::Result<Vec<M>> {
    let mut counts: BTreeMap<u64, usize> = BTreeMap::new();
    for project in places {
        *counts.entry(project).or_default() += 1;
    }
    if counts.is_empty() {
        return Ok(Vec::new());
    }
    let each = share(&counts.values().copied().collect::<Vec<_>>(), LOOKED_AT);
    if counts.values().all(|count| *count <= each) {
        return of(counts.into_keys().collect()).get().await;
    }
    let mut found = Vec::new();
    for (project, count) in counts {
        found.extend(of(vec![project]).limit(each as u64).get().await?);
        if count > each {
            more.insert(project);
        }
    }
    found.sort_by_key(|entry| std::cmp::Reverse(id(entry)));
    Ok(found)
}

/// How many entries each project may give so that together they are at most `most`. It is
/// never none, however many projects there are.
fn share(counts: &[usize], most: usize) -> usize {
    let taken = |each: usize| counts.iter().map(|count| each.min(*count)).sum::<usize>();
    (1..=most).rev().find(|each| taken(*each) <= most).unwrap_or(1)
}

/// What a run is called in a list: its ticket's title, or the first line of its task.
pub fn title(run: &AgentRun) -> String {
    match &run.ticket_source {
        Some(source) => source.title.clone(),
        None => run.ticket.lines().next().unwrap_or_default().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn a_busy_project_leaves_room_for_the_quiet_ones() {
        // Nothing to share out while everything fits.
        assert_eq!(share(&[3, 2, 1], 50), 50);
        assert_eq!(share(&[50], 50), 50);
        // The busy one gives way: 47 of its own beside 3.
        assert_eq!(share(&[900, 2, 1], 50), 47);
        assert_eq!(share(&[900, 900, 1], 50), 24);
        // Even with more projects than entries to look at, each shows its newest.
        assert_eq!(share(&[4; 80], 50), 1);
    }
}
