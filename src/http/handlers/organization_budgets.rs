use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::budgets::current_month;
use crate::actions::{journal, people};
use crate::models::{Budget, ModelRoutePolicy, Organization, User};

#[laravel::input]
#[validate(authenticated)]
pub struct SaveBudget {
    /// Dollars a month; empty for no limit.
    monthly_dollars: Option<f64>,
}

/// Sets an organization's monthly model budget, for this month too.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut organization: Organization,
    Valid(form): Valid<SaveBudget>,
) -> laravel::Result<Redirect> {
    user.authorize(ModelRoutePolicy::manage, &organization).await?;
    let cents = match form.monthly_dollars {
        None => None,
        Some(dollars) if dollars.is_finite() && dollars >= 0.0 => Some((dollars * 100.0).round() as i64),
        Some(_) => laravel::validation::invalid!(monthly_dollars => "Use a number of dollars, zero or more."),
    };
    let before = organization.monthly_budget_cents;
    update!(organization {
        monthly_budget_cents: cents
    })
    .await?;
    update!(Budget::query().filter(Budget::organization_id.eq(organization.id) & Budget::month.eq(current_month())) {
        limit_cents: cents,
    })
    .await?;
    if before != cents {
        journal::record_organization(
            organization.id,
            "budget.changed",
            json!({ "from": before, "to": cents, "by": people::named(&user) }),
        )
        .await?;
    }
    Ok(Redirect::back().with("status", "Monthly budget saved."))
}
