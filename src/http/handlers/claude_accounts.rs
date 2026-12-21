use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::own_computer;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct SaveLimit {
    /// The percentage of their week at which Claude Code stops; empty for no limit.
    week_limit_percent: Option<i32>,
}

/// Sets how much of their Claude week a person lets runs on their computer reach.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveLimit>,
) -> laravel::Result<Redirect> {
    if form
        .week_limit_percent
        .is_some_and(|percent| !(1..=100).contains(&percent))
    {
        invalid!(week_limit_percent => "Use a percentage from 1 to 100. Leave it empty for no limit.");
    }
    let mut account = own_computer::account_of(user.id).await?;
    update!(account {
        week_limit_percent: form.week_limit_percent
    })
    .await?;
    Ok(Redirect::back().with("status", "Weekly limit saved."))
}
