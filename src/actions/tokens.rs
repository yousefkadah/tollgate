use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str;
use serde_json::json;
use tollgate_core::hash::sha256;
use tollgate_core::people::{self, LONGEST_TOKEN_DAYS};

use crate::actions::journal;
use crate::actions::people::named;
use crate::models::{ApiToken, Membership, Scope, User};

/// How long a token works unless someone says otherwise.
pub const USUAL_DAYS: u64 = 90;

/// Issues an API token `user` asked for, which works for `days`, at most a year, and returns
/// it with the plain token, which is shown once and never stored.
pub async fn issue(user: &User, name: &str, scopes: Vec<Scope>, days: u64) -> laravel::Result<(ApiToken, String)> {
    issue_by(Some(user), user, name, scopes, days).await
}

/// The same, asked for by someone else: `by` is None for whoever runs Tollgate.
pub async fn issue_by(
    by: Option<&User>,
    user: &User,
    name: &str,
    scopes: Vec<Scope>,
    days: u64,
) -> laravel::Result<(ApiToken, String)> {
    let plain = format!("tg_{}", str::random(40));
    let token_hash = sha256(plain.as_bytes()).to_hex();
    let days = i64::try_from(days.clamp(1, LONGEST_TOKEN_DAYS))?;

    let token = create!(ApiToken {
        user_id: user.id,
        name,
        token_hash,
        scopes,
        expires_at: Some((laravel::now() + (days * 24).hours()).timestamp()),
    })
    .await?;
    tell(user, "token.created", &token, by).await?;

    Ok((token, plain))
}

/// Cancels a token: it stops working at once.
pub async fn cancel(token: ApiToken, by: &User) -> laravel::Result<()> {
    let owner = User::find_or_fail(token.user_id).await?;
    token.clone().delete().await?;
    tell(&owner, "token.cancelled", &token, Some(by)).await
}

/// Ends every token of `user_id`, who belongs nowhere anymore.
pub async fn end_all(user_id: u64) -> laravel::Result<()> {
    ApiToken::query().filter(ApiToken::user_id.eq(user_id)).delete().await?;
    Ok(())
}

/// Whether `token`, which acts for `user`, still works, as the trust core decides.
pub fn holds(token: &ApiToken, user: &User) -> bool {
    let seconds = |at: laravel::time::Timestamp| u64::try_from(at.as_second()).unwrap_or(0);
    people::token_holds(
        people::Token {
            expires: token.expires_at.map(seconds),
            vouched_for: user.vouched_for(),
            signed_in: user.signed_in_at.map(seconds),
        },
        seconds(laravel::now().timestamp()),
    )
}

/// Notes that a token was used, about once a minute.
pub async fn used(mut token: ApiToken) -> laravel::Result<()> {
    let lately = (laravel::now() - 1.minutes()).timestamp();
    if token.last_used_at.is_none_or(|at| at <= lately) {
        update!(token {
            last_used_at: laravel::now()
        })
        .await?;
    }
    Ok(())
}

/// Writes it in the journal of each organization the token reaches, by name and never with
/// the token itself.
async fn tell(owner: &User, kind: &str, token: &ApiToken, by: Option<&User>) -> laravel::Result<()> {
    for membership in Membership::of(owner).await? {
        journal::record_organization(
            membership.organization_id,
            kind,
            json!({
                "token": { "id": token.id, "name": token.name, "scopes": token.scopes, "until": token.expires_at },
                "person": named(owner),
                "by": by.map(named),
            }),
        )
        .await?;
    }
    Ok(())
}
