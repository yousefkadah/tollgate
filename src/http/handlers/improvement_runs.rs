use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::improvements;
use crate::http::handlers::runs;
use crate::models::{Improvement, ImprovementPolicy, User};

#[laravel::input]
#[validate(authorize(ImprovementPolicy::decide, route))]
pub struct StartImprovement {
    #[validate(required, max_length(64))]
    agent: String,
    /// The digest of the proposal the person read.
    #[validate(required, max_length(64))]
    digest: String,
    #[serde(default)]
    acknowledge_hidden: bool,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    improvement: Improvement,
    Valid(form): Valid<StartImprovement>,
) -> laravel::Result<Redirect> {
    if form.digest != improvement.digest {
        invalid!(digest => "This proposal isn't the one you read. Read it again before starting.");
    }
    if !improvement.hidden.is_empty() && !form.acknowledge_hidden {
        invalid!(acknowledge_hidden => "Confirm you have read the hidden text this proposal's signal contains.");
    }
    let run = match improvements::start(&improvement, &user, form.agent).await {
        // Said beside the button, not on a page of its own.
        Err(error) if error.status().as_u16() == 422 => invalid!(agent => error.to_string()),
        started => started?,
    };
    Ok(redirect!(runs::show, &run).with("status", "Run started from the proposal."))
}
