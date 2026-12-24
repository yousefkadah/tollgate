use std::collections::BTreeMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::{Value, json};
use tollgate_core::security::{State, lists};

use super::studies::{failed, waiting};
use crate::actions::project_choice::Choice;
use crate::actions::security::drawn;
use crate::actions::studies::{self, CheckedList, Checkup};
use crate::models::{Membership, Organization, OrganizationPolicy, Project, StudyKind, User};
use crate::support::artifacts::StoredTopic;

/// The security lists, and how each project stands against them.
pub async fn index(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let choice = Choice::of(&request, &user).await?;
    let kind = StudyKind::Security;
    let all = Project::kept_of(&user).await?;
    let mut organizations = Vec::new();
    let mut seen = Vec::new();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        let other = |project: &Project| project.organization_id != organization.id;
        if choice.project.as_ref().is_some_and(other) {
            continue;
        }
        let mut projects = all.clone();
        projects.retain(|project| project.organization_id == organization.id);
        let among = |of: Vec<Project>| -> Vec<u64> {
            of.iter()
                .map(|project| project.id)
                .filter(|id| projects.iter().any(|project| project.id == *id))
                .collect()
        };
        let readable = among(studies::readable(&organization).await?);
        let sandboxed = among(studies::sandboxed(&organization).await?);
        let shown = choice.among(projects.clone());
        let checkups = studies::checkups(organization.id, &shown).await?;
        organizations.push(json!({
            "id": organization.id,
            "name": organization.name,
            "readable": readable,
            "sandboxed": sandboxed,
            "checkups": summed(&checkups).await?,
            "suggestions": studies::suggestions(&shown, kind).await?,
            "waiting": waiting(organization.id, &user, kind).await?,
            "failed": failed(organization.id, &user, kind).await?,
            "may_check": user.can(OrganizationPolicy::study, &organization).await?,
            "projects": projects,
        }));
        seen.extend(checkups);
    }
    // Every point of one project: the chosen one, or the only one there is.
    let one = match (choice.id(), &all[..], &seen[..]) {
        (Some(id), _, _) => Some(id),
        (None, [only], _) => Some(only.id),
        (None, _, [only]) => Some(only.project_id),
        _ => None,
    };
    let checkup = seen.iter().find(|checkup| Some(checkup.project_id) == one).map(whole);
    let topics: Vec<StoredTopic> = lists().iter().map(StoredTopic::from).collect();
    Ok(inertia::render(
        "Security/Index",
        props! { topics, organizations, checkup },
    ))
}

/// How many points of a list stand how.
fn counted(lists: &[CheckedList]) -> BTreeMap<&'static str, usize> {
    let mut counts = BTreeMap::new();
    for state in [State::Met, State::Open, State::NotRelevant, State::Unanswered] {
        let points = lists.iter().flat_map(|list| &list.points);
        counts.insert(state.as_str(), points.filter(|said| said.state == state).count());
    }
    counts
}

async fn summed(checkups: &[Checkup]) -> laravel::Result<Vec<Value>> {
    let mut summed = Vec::new();
    for checkup in checkups {
        let mut one = json!({
            "project_id": checkup.project_id,
            "study": checkup.study,
            "by": User::find(checkup.by).await?.map(|user| user.name),
            "at": checkup.lists.iter().filter_map(|list| list.at.as_ref()).max(),
            "commit": checkup.commit,
            "summary": checkup.summary,
        });
        for (state, count) in counted(&checkup.lists) {
            one[state] = json!(count);
        }
        summed.push(one);
    }
    Ok(summed)
}

fn whole(checkup: &Checkup) -> Value {
    let topics: Vec<Value> = checkup
        .lists
        .iter()
        .map(|list| {
            let said = |key: &str| list.points.iter().find(|said| said.point.key == key);
            json!({
                "key": list.topic.key,
                "name": list.topic.name,
                "about": list.topic.about,
                "at": list.at,
                "points": list
                    .topic
                    .points
                    .iter()
                    .map(|point| drawn(point, said(&point.key)))
                    .collect::<Vec<_>>(),
            })
        })
        .collect();
    json!({ "project_id": checkup.project_id, "topics": topics })
}
