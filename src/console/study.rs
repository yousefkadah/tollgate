use laravel::console::{Console, command};

use crate::actions::notifications::app_url;
use crate::actions::{own_computer, studies};
use crate::models::{Study, StudyKind};

/// Have your own Claude Code study how your projects are built and suggest what to improve, or
/// check how one keeps its users safe. It can only read, and nothing starts until you start it.
#[command("tollgate:study")]
pub async fn study(
    /// The study's ID, from the Structure page or the Security page.
    study: u64,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(study) = Study::find(study).await? else {
        console.error(format!(
            "There is no study {study}. Ask for one on the Structure page, or for a check-up on the Security page."
        ));
        return Ok(1);
    };
    if own_computer::version().is_none() {
        console.error("Claude Code doesn't start here. Install it from https://claude.com/claude-code and sign in.");
        return Ok(1);
    }
    if let Some(why) = studies::refusal(&study).await? {
        console.error(why);
        return Ok(1);
    }
    let projects = study.projects.len();
    let checkup = study.kind == StudyKind::Security;
    let (page, path) = studies::page(study.kind);
    console.info(match checkup {
        true => {
            "Claude Code goes through the security lists of the project now. This can take several minutes.".to_string()
        }
        false => format!(
            "Claude Code reads {projects} {} now. This can take several minutes.",
            if projects == 1 { "project" } else { "projects" }
        ),
    });
    match studies::run_here(study).await? {
        Ok(suggested) => {
            let what = if checkup { "open point" } else { "suggestion" };
            console.success(format!(
                "Done, with {suggested} {what}{}. See {}{path}",
                if suggested == 1 { "" } else { "s" },
                app_url()
            ));
            Ok(0)
        }
        Err(why) => {
            console.error(format!(
                "There is no study: {why}. Ask for a new one on the {page} page."
            ));
            Ok(1)
        }
    }
}
