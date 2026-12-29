//! The services that know what goes wrong in production, and what a project can hear from in
//! each: a project of Sentry's, a service of PagerDuty's, or the monitors with one of Datadog's
//! tags.

use serde::Serialize;
use tollgate_core::ticket;

use super::mcp::Refusal;
use super::{Connection, datadog, pagerduty, sentry};
use crate::models::Provider;

/// In the order a page shows them.
pub const SOURCES: [Provider; 3] = [Provider::Sentry, Provider::Pagerduty, Provider::Datadog];

/// Something a project can hear from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Place {
    /// What the service knows it by, such as a project's slug at Sentry.
    pub id: String,
    pub name: String,
}

impl Place {
    /// The one others call `name`. One that hides something could be read as another one's, so
    /// then only its ID is shown.
    pub(super) fn called(id: String, name: &str) -> Place {
        let name = name.trim();
        let hides = name.chars().any(char::is_control) || ticket::inspect(name).has_hidden();
        Place {
            name: if name.is_empty() || hides { &id } else { name }.to_string(),
            id,
        }
    }
}

/// What `source` lists for the organization, and the connection it was asked with. `Err` says
/// what is in the way, for a person.
pub async fn offered(organization_id: u64, source: Provider) -> Result<(Connection, Vec<Place>), String> {
    let name = source.label();
    let unanswered = || format!("{name} didn't answer. Try again in a moment.");
    let connection = match Connection::for_organization(organization_id, source).await {
        Ok(connection) => connection,
        Err(error) if error.status().is_client_error() => return Err(error.to_string()),
        Err(error) => {
            tracing::warn!(%error, "a service production signals come from could not be reached");
            return Err(unanswered());
        }
    };
    let places = match source {
        Provider::Sentry => sentry::projects(&connection).await,
        Provider::Pagerduty => pagerduty::services(&connection).await,
        Provider::Datadog => datadog::tags(&connection).await,
        _ => Ok(Vec::new()),
    };
    match places {
        Ok(places) => Ok((connection, places)),
        Err(Refusal::Unanswered) => Err(unanswered()),
        Err(Refusal::NotAllowed | Refusal::Refused(_)) => Err(format!(
            "{name} doesn't let Tollgate list what it has. Connect it again on the Integrations page."
        )),
    }
}

/// What there was to hear from `place` in the last two weeks, for a person.
pub async fn lately(connection: &Connection, place: &str) -> laravel::Result<String> {
    // One request asks for no more than a page.
    let (found, more_there, what) = match connection.provider {
        Provider::Sentry => {
            let found = sentry::resolved_errors(connection, place).await?.len();
            let what = ["resolved error", "resolved errors"].map(|errors| format!("{errors} from the last 14 days"));
            (found, found.to_string() == sentry::PAGE, what)
        }
        Provider::Pagerduty => {
            let found = pagerduty::resolved_incidents(connection, place).await?.len();
            let what = ["resolved incident", "resolved incidents"]
                .map(|incidents| format!("{incidents} from the last 14 days"));
            (found, found.to_string() == pagerduty::PAGE, what)
        }
        _ => {
            let recovered = datadog::recovered_monitors(connection, place).await?;
            let what = ["monitor", "monitors"]
                .map(|monitors| format!("{monitors} that fired in the last 14 days and recovered"));
            (recovered.found.len(), recovered.more, what)
        }
    };
    let [one, more] = what;
    Ok(match found {
        _ if more_there => format!("It has at least {found} {more}."),
        0 => format!("It has no {more}."),
        1 => format!("It has 1 {one}."),
        _ => format!("It has {found} {more}."),
    })
}
