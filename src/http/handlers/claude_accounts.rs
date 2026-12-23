use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::own_computer;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct SaveLimit {
    /// The percentage of their week at which Claude Code stops; empty for no limit.
    week_limit_percent: Option<i32>,
    /// The same for each five hours.
    five_hour_limit_percent: Option<i32>,
}

/// Sets how much of their Claude plan a person lets runs on their computer reach.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveLimit>,
) -> laravel::Result<Redirect> {
    let sound = |percent: Option<i32>| percent.is_none_or(|percent| (1..=100).contains(&percent));
    if !sound(form.week_limit_percent) {
        invalid!(week_limit_percent => "Use a percentage from 1 to 100. Leave it empty for no limit.");
    }
    if !sound(form.five_hour_limit_percent) {
        invalid!(five_hour_limit_percent => "Use a percentage from 1 to 100. Leave it empty for no limit.");
    }
    own_computer::save_shares(user.id, form.week_limit_percent, form.five_hour_limit_percent).await?;
    Ok(Redirect::back().with("status", "Limits saved."))
}
