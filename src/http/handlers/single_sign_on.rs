use laravel::auth::Auth;
use laravel::auth::social;
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::config::sso::Sso;
use crate::http::handlers::dashboard;
use crate::models::{Membership, Organization, User};
use crate::sso::{PROVIDER, role_for};

pub async fn redirect() -> laravel::Result<Redirect> {
    if !laravel::config().section::<Sso>().enabled() {
        return Err(laravel::abort(404));
    }
    social::redirect(PROVIDER)
}

/// Signs the person in and sets their role from their groups, every time: someone
/// removed from a group loses the role at their next sign-in, and someone with no mapped
/// group loses access to the organization.
pub async fn callback(auth: Auth<User>) -> laravel::Result<Redirect> {
    let config = laravel::config().section::<Sso>().clone();
    if !config.enabled() {
        return Err(laravel::abort(404));
    }
    let profile = match social::user(PROVIDER).await {
        Ok(profile) => profile,
        Err(_) => return Ok(Redirect::to("/login").with("status", "Single sign-on did not complete.")),
    };
    let slug = config.organization.clone().unwrap_or_default();
    let organization = Organization::first_where(Organization::slug.eq(&slug))
        .await?
        .ok_or_else(|| {
            laravel::Error::msg(format!(
                "TOLLGATE_SSO_ORGANIZATION names `{slug}`, which does not exist"
            ))
        })?;

    let user = match find_or_link(&profile, &organization).await? {
        Ok(user) => user,
        Err(refusal) => return Ok(Redirect::to("/login").with("status", refusal)),
    };

    let existing =
        Membership::first_where(Membership::organization_id.eq(organization.id) & Membership::user_id.eq(user.id))
            .await?;
    match (role_for(&config, &profile.raw), existing) {
        (None, existing) => {
            if let Some(membership) = existing {
                membership.delete().await?;
            }
            return Ok(Redirect::to("/login").with(
                "status",
                "Your account is not in a group that has a Tollgate role. Ask an administrator.",
            ));
        }
        (Some(role), Some(mut membership)) => {
            if membership.role != role {
                update!(membership { role }).await?;
            }
        }
        (Some(role), None) => {
            create!(Membership {
                organization_id: organization.id,
                user_id: user.id,
                role,
            })
            .await?;
        }
    }

    auth.login(&user).await?;
    Ok(Redirect::intended(dashboard::index, ()))
}

/// The account this identity signs in to. An existing password account is linked by
/// email only if its address is verified and the account belongs to no other
/// organization: the identity provider decides which addresses count as verified, and it
/// must not be able to sign in to accounts outside the organization it speaks for.
async fn find_or_link(
    profile: &social::User,
    organization: &Organization,
) -> laravel::Result<Result<User, &'static str>> {
    if let Some(user) = User::first_where(User::provider.eq(PROVIDER) & User::provider_id.eq(&profile.id)).await? {
        return Ok(Ok(user));
    }
    let Some(email) = profile.verified_email().map(str::to_lowercase) else {
        return Ok(Err("Your identity provider did not confirm your email address."));
    };
    let Some(mut user) = User::first_where(User::email.eq(&email)).await? else {
        let user = create!(User {
            name: profile.name.as_deref().unwrap_or(&email),
            email: &email,
            email_verified_at: laravel::now(),
            provider: PROVIDER,
            provider_id: &profile.id,
        })
        .await?;
        return Ok(Ok(user));
    };
    let elsewhere = Membership::query()
        .filter(Membership::user_id.eq(user.id))
        .filter(Membership::organization_id.ne(organization.id))
        .count()
        .await?;
    if user.provider.is_some() || elsewhere > 0 {
        return Ok(Err(
            "An account with this email already exists and cannot be linked to single sign-on. Ask an administrator.",
        ));
    }
    update!(user {
        provider: PROVIDER,
        provider_id: &profile.id
    })
    .await?;
    Ok(Ok(user))
}
