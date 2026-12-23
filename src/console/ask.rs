use laravel::console::{Console, command};

use crate::actions::claude_code;
use crate::actions::helper::look::{self, Look};
use crate::actions::helper::{self, Answer};
use crate::actions::notifications::app_url;
use crate::models::{Organization, User};

/// Show your own Claude Code how things stand here, for its tollgate skill. It reads and
/// changes nothing, and never code your rules keep from it.
#[command("tollgate:see")]
pub async fn see(
    /// Nothing for how everything stands, or `run`, `rules`, `proposals`, `lessons` or `numbers`.
    what: Option<String>,
    /// The ID of the run, or of the version of the rules.
    id: Option<u64>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some((organization, user)) = owner(console).await? else {
        return Ok(1);
    };
    let Some(what) = Look::parse(what.as_deref(), id) else {
        console.error(
            "Look at nothing in particular, or at `run <id>`, `rules <version id>`, `proposals`, `lessons` or `numbers`.",
        );
        return Ok(2);
    };
    claude_code::starts_reading(&user, &what.says()).await?;
    match look::at(what, &organization, &user).await? {
        Ok(seen) => {
            console.line(seen);
            Ok(0)
        }
        Err(why) => {
            console.error(why);
            Ok(1)
        }
    }
}

/// Put what your own Claude Code answered on the page, with a form it filled in if it did.
/// Nothing is sent until you read that form and send it.
#[command("tollgate:fill")]
pub async fn fill(
    /// The file its tollgate skill wrote.
    file: String,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some((organization, user)) = owner(console).await? else {
        return Ok(1);
    };
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) => {
            console.error(format!("{file} can't be read: {error}"));
            return Ok(2);
        }
    };
    let answer: Answer = match serde_json::from_str(&text) {
        Ok(answer) => answer,
        Err(error) => {
            console.error(format!("{file} isn't the JSON asked for: {error}."));
            return Ok(1);
        }
    };
    match helper::hand_in(&organization, &user, answer).await? {
        Ok(form) => {
            claude_code::answered(&user).await?;
            match form {
                Some(href) => console.line(format!(
                    "The form is filled in, under Ask AI and here: {}. Nothing is sent until they read it and send it.",
                    opened(&href)
                )),
                None => console.line(format!(
                    "They can read it under Ask AI on any page, such as {}",
                    opened("/dashboard")
                )),
            }
            Ok(0)
        }
        Err(why) => {
            console.error(format!("It isn't on the page: {why}"));
            Ok(1)
        }
    }
}

/// `href` with the answers open beside it.
fn opened(href: &str) -> String {
    let mark = if href.contains('?') { '&' } else { '?' };
    format!("{}{href}{mark}ask=open", app_url())
}

async fn owner(console: &mut Console) -> laravel::Result<Option<(Organization, User)>> {
    let owner = claude_code::owner().await?;
    if owner.is_none() {
        console.error("Only someone who runs Tollgate alone, on this computer, can ask their Claude Code about it.");
    }
    Ok(owner)
}
