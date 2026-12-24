//! The model routes of an organization. Where one sends code, on whose key, and how
//! sensitive that code may be takes two people unless the organization is one person's own
//! (`tollgate_core::people::need_for_route`). Until the second one agrees, a new route
//! carries nothing and one that was there keeps working as it did.

use laravel::cache;
use laravel::db::{self, Builder, Json};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tollgate_core::hash::sha256;
use tollgate_core::people::{self, Need, Reach, Refusal};
use tollgate_core::rules::DataClass;

use crate::actions::journal;
use crate::actions::people::named;
use crate::models::{ModelProvider, ModelRoute, Organization, User};

/// Everything about a route but its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteValues {
    pub provider: ModelProvider,
    pub model: String,
    pub base_url: String,
    pub input_price: i64,
    pub output_price: i64,
    pub max_data_class: String,
    pub credential: String,
    pub run_token_limit: Option<i64>,
}

impl RouteValues {
    pub fn of(route: &ModelRoute) -> RouteValues {
        RouteValues {
            provider: route.provider,
            model: route.model.clone(),
            base_url: route.base_url.clone(),
            input_price: route.input_price,
            output_price: route.output_price,
            max_data_class: route.max_data_class.clone(),
            credential: route.credential.clone(),
            run_token_limit: route.run_token_limit,
        }
    }

    /// Tells these values apart from any others, so an approval names what was read.
    pub fn stamp(&self) -> laravel::Result<String> {
        Ok(sha256(&serde_json::to_vec(self)?).to_hex())
    }

    fn reach(&self) -> Reach<'_> {
        Reach {
            provider: self.provider.as_str(),
            address: self.base_url.trim_end_matches('/'),
            credential: &self.credential,
            // One that can't be read counts as the most sensitive.
            most: DataClass::parse(&self.max_data_class).unwrap_or(DataClass::Restricted),
        }
    }
}

/// The routes of `organization_id` that carry calls.
pub fn in_force(organization_id: u64) -> Builder<ModelRoute> {
    ModelRoute::query().filter(ModelRoute::organization_id.eq(organization_id) & ModelRoute::in_force.eq(true))
}

/// Saves a route, or asks for it where someone else has to agree. Returns whether it waits.
/// Callers check the values and `by`'s role.
pub async fn save(organization: &Organization, name: &str, values: RouteValues, by: &User) -> laravel::Result<bool> {
    one_at_a_time(organization.id, async || {
        let mine = ModelRoute::organization_id.eq(organization.id) & ModelRoute::name.eq(name);
        let existing = ModelRoute::first_where(mine).await?;
        let before = existing.as_ref().filter(|route| route.in_force).map(RouteValues::of);
        let need = people::need_for_route(
            before.as_ref().map(RouteValues::reach),
            values.reach(),
            organization.people().await?,
        );
        let waits = need == Need::SecondPerson;
        let route = match existing {
            Some(mut route) if waits => {
                update!(route {
                    asked: Some(Json(values.clone())),
                    asked_by_id: Some(by.id),
                })
                .await?;
                route
            }
            Some(route) => apply(route, values.clone()).await?,
            None => {
                create!(ModelRoute {
                    organization_id: organization.id,
                    name,
                    provider: values.provider,
                    model: values.model.clone(),
                    base_url: values.base_url.clone(),
                    input_price: values.input_price,
                    output_price: values.output_price,
                    max_data_class: values.max_data_class.clone(),
                    credential: values.credential.clone(),
                    run_token_limit: values.run_token_limit,
                    in_force: !waits,
                    asked: waits.then(|| Json(values.clone())),
                    asked_by_id: waits.then_some(by.id),
                })
                .await?
            }
        };
        let kind = if waits {
            "model_route.asked"
        } else {
            "model_route.saved"
        };
        if before.as_ref() != Some(&values) {
            record(&route, kind, before.as_ref(), Some(&values), by, None).await?;
        }
        Ok(waits)
    })
    .await
}

/// `by` agrees to what someone else asked for a route: from now on it holds. `stamp` says
/// which values they read, since whoever asked may have asked for others meanwhile.
pub async fn approve(route: &ModelRoute, stamp: &str, by: &User) -> laravel::Result<Result<(), String>> {
    one_at_a_time(route.organization_id, async || {
        let Some((route, values, asker)) = asked(route.id).await? else {
            return Ok(Err(GONE.to_string()));
        };
        if let Err(refusal) = may_approve(&route, by).await? {
            return Ok(Err(refusal.to_string()));
        }
        if values.stamp()? != stamp {
            return Ok(Err(CHANGED.to_string()));
        }
        let before = route.in_force.then(|| RouteValues::of(&route));
        let route = apply(route, values.clone()).await?;
        record(
            &route,
            "model_route.saved",
            before.as_ref(),
            Some(&values),
            &asker,
            Some(by),
        )
        .await?;
        Ok(Ok(()))
    })
    .await
}

const CHANGED: &str = "This was asked for again with other values. Read them here before you agree.";
const GONE: &str = "Nothing waits here anymore. Someone decided about it already.";

/// Turns down what was asked for a route, or takes it back. One that never held is gone.
pub async fn decline(route: &ModelRoute, by: &User) -> laravel::Result<()> {
    one_at_a_time(route.organization_id, async || {
        let Some((mut route, values, _)) = asked(route.id).await? else {
            return Ok(());
        };
        record(&route, "model_route.declined", None, Some(&values), by, None).await?;
        if route.in_force {
            update!(route {
                asked: None::<Json<RouteValues>>,
                asked_by_id: None::<u64>,
            })
            .await?;
        } else {
            route.delete().await?;
        }
        Ok(())
    })
    .await
}

/// Removes a route. It takes no second person: it only takes away.
pub async fn remove(route: ModelRoute, by: &User) -> laravel::Result<()> {
    let before = RouteValues::of(&route);
    record(&route, "model_route.removed", Some(&before), None, by, None).await?;
    route.delete().await
}

/// Whose approval `user`'s would be for what waits on `route`, or why they can't give it.
/// Callers check their role.
pub async fn may_approve(route: &ModelRoute, user: &User) -> laravel::Result<Result<(), Refusal>> {
    let Some(asker) = route.asked_by_id else {
        // Whoever asked has no account anymore, so nobody can tell whether this is a second
        // person. It has to be asked for again.
        return Ok(Err(Refusal::Nameless));
    };
    let people = Organization::people_of(route.organization_id).await?;
    Ok(people::approve(&format!("user:{asker}"), &format!("user:{}", user.id), people).map(|_| ()))
}

async fn asked(id: u64) -> laravel::Result<Option<(ModelRoute, RouteValues, User)>> {
    let Some(route) = ModelRoute::find(id).await? else {
        return Ok(None);
    };
    let (Some(values), Some(asker)) = (route.asked.clone(), route.asked_by_id) else {
        return Ok(None);
    };
    Ok(User::find(asker).await?.map(|asker| (route, values.0, asker)))
}

async fn apply(mut route: ModelRoute, values: RouteValues) -> laravel::Result<ModelRoute> {
    update!(route {
        provider: values.provider,
        model: values.model,
        base_url: values.base_url,
        input_price: values.input_price,
        output_price: values.output_price,
        max_data_class: values.max_data_class,
        credential: values.credential,
        run_token_limit: values.run_token_limit,
        in_force: true,
        asked: None::<Json<RouteValues>>,
        asked_by_id: None::<u64>,
    })
    .await?;
    Ok(route)
}

/// Writes it in the journal, with the name of the key's variable and never a key.
async fn record(
    route: &ModelRoute,
    kind: &str,
    before: Option<&RouteValues>,
    after: Option<&RouteValues>,
    by: &User,
    approved_by: Option<&User>,
) -> laravel::Result<()> {
    journal::record_organization(
        route.organization_id,
        kind,
        json!({
            "route": { "id": route.id, "name": route.name },
            "before": before,
            "after": after,
            "by": named(by),
            "approved_by": approved_by.map(named),
        }),
    )
    .await?;
    Ok(())
}

async fn one_at_a_time<T: Send>(
    organization_id: u64,
    work: impl AsyncFnOnce() -> laravel::Result<T> + Send,
) -> laravel::Result<T> {
    cache::lock(&format!("model-routes:{organization_id}"), 1.minutes())?
        .block(10.seconds())
        .get(async || db::transaction(async |_tx| work().await).await)
        .await
}
