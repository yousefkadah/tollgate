use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Integration, IntegrationPolicy, Membership, Organization, Provider, User};

#[laravel::input]
#[validate(authenticated)]
pub struct SaveIntegration {
    #[validate(required)]
    organization_id: u64,
    #[validate(required)]
    provider: Provider,
    #[validate(max_length(2048))]
    url: Option<String>,
    /// Left empty to keep the stored token.
    #[validate(max_length(4096))]
    token: Option<String>,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let mut managed = Vec::new();
    for membership in Membership::of(&user).await? {
        let organization = Organization::find_or_fail(membership.organization_id).await?;
        if user.can(IntegrationPolicy::manage, &organization).await? {
            managed.push(organization);
        }
    }

    let mut integrations = Vec::new();
    for organization in &managed {
        let rows = Integration::query()
            .filter(Integration::organization_id.eq(organization.id))
            .get()
            .await?;
        integrations.extend(rows.iter().map(|row| {
            json!({
                "id": row.id,
                "organization_id": row.organization_id,
                "provider": row.provider,
                "settings": row.settings,
                "has_token": row.token.is_some(),
            })
        }));
    }

    Ok(inertia::render(
        "Integrations/Index",
        props! { organizations => managed, integrations },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveIntegration>,
) -> laravel::Result<Redirect> {
    let organization = Organization::find_or_fail(form.organization_id).await?;
    user.authorize(IntegrationPolicy::manage, &organization).await?;

    let settings = json!({ "url": form.url });
    let existing = Integration::query()
        .filter(Integration::organization_id.eq(organization.id))
        .filter(Integration::provider.eq(form.provider))
        .first()
        .await?;

    match existing {
        Some(mut integration) => {
            update!(integration { settings }).await?;
            if let Some(token) = &form.token {
                update!(integration { token: token }).await?;
            }
        }
        None => {
            create!(Integration {
                organization_id: organization.id,
                provider: form.provider,
                settings,
                token: form.token.clone(),
            })
            .await?;
        }
    }

    Ok(Redirect::back().with("status", "Integration saved."))
}
