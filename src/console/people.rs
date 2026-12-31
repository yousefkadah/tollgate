use laravel::console::{Console, command};
use laravel::prelude::*;
use laravel::url;
use serde_json::Value;
use tollgate_core::people::INVITATION_DAYS;

use crate::actions::people::{self, Asked, Who};
use crate::actions::{doors, second_step};
use crate::console::projects::named_or_only;
use crate::http::handlers::password_resets::{self, stamp};
use crate::models::{Door, Membership, Role, User};

/// How long a link for a new password works.
const RESET_MINUTES: i64 = 60;

/// Ask someone into an organization: prints a link with which they make their account. Who
/// runs Tollgate needs nobody's approval for it.
#[command("tollgate:invite")]
pub async fn invite(
    /// The person's email address.
    email: String,
    /// chief_engineer, rule_approver, engineer, viewer or auditor.
    #[arg(long, default_value = "engineer")]
    role: String,
    /// The organization's slug, if there is more than one.
    #[arg(long)]
    organization: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let email = email.trim().to_lowercase();
    let Ok(role) = serde_json::from_value::<Role>(Value::String(role.clone())) else {
        console.error(format!(
            "Unknown role `{role}`: use chief_engineer, rule_approver, engineer, viewer or auditor."
        ));
        return Ok(2);
    };
    if !email.contains('@') || email.contains(char::is_whitespace) {
        console.error(format!("`{email}` isn't an email address."));
        return Ok(2);
    }
    let Some(organization) = named_or_only(organization.as_deref()).await? else {
        console.error("Name the organization with --organization and its slug.");
        return Ok(2);
    };
    if let Some(user) = User::first_where(User::email.eq(&email)).await?
        && Membership::role_of(organization.id, user.id).await?.is_some()
    {
        console.error(format!("{email} belongs to {} already.", organization.name));
        return Ok(1);
    }
    let Some(beside) = in_charge(organization.id).await? else {
        console.error(format!(
            "{} has nobody in charge yet. Run tollgate:setup first.",
            organization.name
        ));
        return Ok(1);
    };
    match people::invite(&organization, &email, role, Who::RunsTollgate { beside: &beside }).await? {
        Err(refusal) => {
            console.error(refusal.to_string());
            Ok(1)
        }
        Ok(Asked::Link(_, link)) => {
            console.success(format!(
                "Send this link to {email}. It works for {INVITATION_DAYS} days, once:"
            ));
            console.line(link);
            Ok(0)
        }
        Ok(_) => {
            console.error("It waits for someone's approval on the People page.");
            Ok(1)
        }
    }
}

/// The first chief engineer, who answers for what is asked at the terminal.
async fn in_charge(organization_id: u64) -> laravel::Result<Option<User>> {
    let first = Membership::query()
        .filter(Membership::organization_id.eq(organization_id) & Membership::role.eq(Role::ChiefEngineer))
        .order_by(Membership::id.asc())
        .first()
        .await?;
    match first {
        Some(membership) => User::find(membership.user_id).await,
        None => Ok(None),
    }
}

/// Let someone who can't log in choose a new password: prints a link that works for an hour,
/// once.
#[command("tollgate:reset-password")]
pub async fn reset_password(
    /// The person's email address.
    email: String,
    /// Forget their authenticator app too, for when the phone is gone.
    #[arg(long)]
    forget_second_step: bool,
    /// Let them in with a password instead of Microsoft, for when Microsoft can't be reached or
    /// is turned off here.
    #[arg(long)]
    without_microsoft: bool,
    /// The same for someone who signs in with GitHub.
    #[arg(long)]
    without_github: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(mut user) = User::first_where(User::email.eq(email.trim().to_lowercase())).await? else {
        console.error(format!("No user has the email address `{email}`."));
        return Ok(2);
    };
    if let Some(door) = user.door() {
        let (name, without) = match door {
            Door::Microsoft => (door.label(), without_microsoft),
            Door::Github => (door.label(), without_github),
        };
        if !without {
            console.error(format!(
                "This person signs in with {name}. Add --without-{} to let them in with a password instead.",
                door.key()
            ));
            return Ok(1);
        }
        doors::unlink(door, &[user.id]).await?;
        user = User::find_or_fail(user.id).await?;
        console.line(format!("They don't sign in with {name} anymore."));
    }
    if user.vouched_for() {
        console.error("This person comes in through your identity provider. Reset their password there.");
        return Ok(1);
    }
    if forget_second_step && second_step::on(&user) {
        second_step::turn_off(&mut user).await?;
        console.line("Their authenticator app isn't asked for anymore.");
    }
    let link = url::temporary_signed_route(
        password_resets::create,
        RESET_MINUTES.minutes(),
        (user.id, stamp(&user)),
    )?;
    console.success(format!(
        "Send this link to {}. It works for {RESET_MINUTES} minutes, once:",
        user.email
    ));
    console.line(link);
    Ok(0)
}

/// Say that an organization is one person's own again, after everybody else left. Then that
/// person approves their own rules again. Without this, two people are needed for good.
#[command("tollgate:work-alone")]
pub async fn work_alone(
    /// The organization's slug, if there is more than one.
    #[arg(long)]
    organization: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let Some(mut organization) = named_or_only(organization.as_deref()).await? else {
        console.error("Name the organization with --organization and its slug.");
        return Ok(2);
    };
    if !people::work_alone(&mut organization).await? {
        console.error(format!(
            "More than one person belongs to {}. Remove the others on the People page first.",
            organization.name
        ));
        return Ok(1);
    }
    console.success(format!("{} is one person's own again.", organization.name));
    Ok(0)
}
