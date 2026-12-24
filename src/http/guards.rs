use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::prelude::*;
use tollgate_core::hash::sha256;

use crate::actions::tokens;
use crate::models::{ApiToken, TokenScopes, User};

/// Authenticates API requests by bearer token, while the token holds. Only its hash is stored.
#[singleton]
pub struct ApiTokens;

impl RequestGuard for ApiTokens {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let Some(token) = request.bearer_token() else {
            return Ok(None);
        };
        let hash = sha256(token.as_bytes()).to_hex();

        let Some(token) = ApiToken::first_where(ApiToken::token_hash.eq(hash)).await? else {
            return Ok(None);
        };
        let Some(user) = User::find(token.user_id).await? else {
            return Ok(None);
        };

        if !tokens::holds(&token, &user) {
            return Ok(None);
        }

        let scopes = token.scopes.0.clone();
        tokens::used(token).await?;
        request.extensions_mut().insert(TokenScopes(scopes));

        Ok(Some(user))
    }
}
