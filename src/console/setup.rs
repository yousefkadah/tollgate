use laravel::console::{Console, command};
use laravel::prelude::*;
use laravel::url;

use crate::actions::setup::{LINK_MINUTES, fresh};
use crate::http::handlers::setups;

/// Set Tollgate up for its first person: prints a link to the form that makes your account,
/// your organization and the rules to start from. It works for an hour, and only until
/// someone has an account.
#[command("tollgate:setup")]
pub async fn setup(console: &mut Console) -> laravel::Result<u8> {
    if !fresh().await? {
        console.warn(format!(
            "Tollgate already has an account. Log in at {}",
            url::to("/login")
        ));
        console.line("To start over, for example after the quickstart, use an empty database.");
        return Ok(0);
    }
    let link = url::temporary_signed_route(setups::create, LINK_MINUTES.minutes(), ())?;
    console.line("With `serve` running, open this link in your browser to make your account:");
    console.line("");
    console.line(link);
    console.line("");
    console.line(format!(
        "It works for {LINK_MINUTES} minutes. Whoever opens it first owns this Tollgate, so keep it to yourself."
    ));
    Ok(0)
}
