//! What a person's own Claude Code gets to help them with at every step: Tollgate's skills,
//! and word of what it is reading, for the page. They start it themselves, in their own
//! terminal, so nothing here signs in for them or runs on their plan by itself.

use std::io::ErrorKind;
use std::path::PathBuf;

use laravel::cache;
use laravel::time::ToSpan;
use serde::Serialize;
use tollgate_core::solo::Source;

use crate::actions::own_computer::{program_line, word};
use crate::actions::{guide, runs};
use crate::models::{Organization, User};

/// The skill that prepares projects.
pub const ADD: &str = "add-to-tollgate";

/// Every skill, as Claude Code reads it but for this Tollgate's own command.
const SKILLS: [(&str, &str); 2] = [
    (ADD, include_str!("../../skills/add-to-tollgate/SKILL.md")),
    ("tollgate", include_str!("../../skills/tollgate/SKILL.md")),
];

/// What the skill named `name` says, but for this Tollgate's own command.
pub fn text_of(name: &str) -> &'static str {
    let skill = SKILLS.iter().find(|(skill, _)| *skill == name);
    skill.map_or("", |(_, text)| text)
}

/// Whoever runs Tollgate alone on this computer, and what they run it for. In a team, a
/// command here could be anyone's, so nobody's Claude Code helps this way.
pub async fn owner() -> laravel::Result<Option<(Organization, User)>> {
    let mut accounts = User::query().limit(2).get().await?;
    let (Some(user), true) = (accounts.pop(), accounts.is_empty()) else {
        return Ok(None);
    };
    match guide::set_up_by(&user).await? {
        Some(organization) if helps(&organization).await? => Ok(Some((organization, user))),
        _ => Ok(None),
    }
}

/// Whether the Claude Code of whoever sets `organization` up can help them here.
pub async fn helps(organization: &Organization) -> laravel::Result<bool> {
    Ok(organization.may_add_project(Source::Folder).await?.is_ok())
}

/// Whether the person's Claude Code has the skills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Skill {
    Missing,
    /// One isn't there, is from another version of Tollgate or another folder, or was
    /// changed by hand.
    Different,
    Ready,
}

pub fn skills() -> laravel::Result<Skill> {
    let mut there = 0;
    let mut current = 0;
    for (name, text) in SKILLS {
        match std::fs::read_to_string(folder()?.join(name).join("SKILL.md")) {
            Ok(kept) => {
                there += 1;
                current += usize::from(kept == written(text)?);
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(match (there, current) {
        (0, _) => Skill::Missing,
        (_, current) if current == SKILLS.len() => Skill::Ready,
        _ => Skill::Different,
    })
}

/// Gives the person's Claude Code the skills, or this version of them. Returns where they are.
pub fn give_skills() -> laravel::Result<String> {
    let folder = folder()?;
    for (name, text) in SKILLS {
        let own = folder.join(name);
        std::fs::create_dir_all(&own)?;
        std::fs::write(own.join("SKILL.md"), written(text)?)?;
    }
    Ok(word(&folder))
}

fn written(text: &str) -> laravel::Result<String> {
    Ok(text.replace("{{tollgate}}", &program_line()?))
}

/// Where Claude Code keeps the person's own skills on this computer.
fn folder() -> laravel::Result<PathBuf> {
    let own = runs::settings().claude_config_dir.filter(|dir| !dir.trim().is_empty());
    let dir = match own {
        Some(dir) => PathBuf::from(dir),
        None => std::env::home_dir()
            .ok_or_else(|| laravel::Error::msg("this computer has no home directory: set CLAUDE_CONFIG_DIR"))?
            .join(".claude"),
    };
    Ok(dir.join("skills"))
}

fn reading_key(user: &User) -> String {
    format!("claude-code-reading:{}", user.id)
}

/// Says on the page that the person's Claude Code is reading `what`, until it answers. One
/// that never does is forgotten.
pub async fn starts_reading(user: &User, what: &str) -> laravel::Result<()> {
    cache::put(&reading_key(user), &what.to_string(), 5.minutes()).await
}

pub async fn reading(user: &User) -> laravel::Result<Option<String>> {
    cache::get(&reading_key(user)).await
}

pub async fn answered(user: &User) -> laravel::Result<()> {
    cache::forget(&reading_key(user)).await?;
    Ok(())
}
