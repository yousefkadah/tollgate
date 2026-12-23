use laravel::prelude::*;

use crate::actions::{claude_code, guide};
use crate::models::User;

/// Gives the Claude Code of whoever runs Tollgate alone, on their own computer, the skills
/// that prepare their projects and help them on every page.
pub async fn store(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    let may = match guide::set_up_by(&user).await? {
        Some(organization) => claude_code::helps(&organization).await?,
        None => false,
    };
    if !may {
        return Err(laravel::abort_with(
            403,
            "Only someone who runs Tollgate alone can add the skills.",
        ));
    }
    let folder = claude_code::give_skills()?;
    Ok(Redirect::back().with("status", format!("Your Claude Code has the skills now, in {folder}.")))
}
